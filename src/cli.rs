// SPDX-License-Identifier: GPL-3.0-only

//! Headless CLI mode (`lumalink ctl ...`). Runs before Slint/Winit is
//! initialized, keeping memory usage minimal (~6–10 MiB RSS) for desktop
//! shortcuts, lock-screen hooks, and automation scripts.

use crate::config::{self, Config, Store};
use crate::control::{Backend, Bluetooth};
use lumalink::{
    app::session::Session,
    model::{
        Binding, DeviceId, Look, Mode, OperationId, Outcome, Output, Percent, Rgb, SessionState,
    },
    protocol,
};
use std::{path::PathBuf, process::ExitCode};
use tokio::time::{Duration, Instant, timeout};

#[derive(Debug, PartialEq, Eq)]
pub enum TargetSelector {
    Device(String),
    Group(String),
    All,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Help,
    Version,
    List {
        json: bool,
    },
    Scene {
        name: String,
    },
    Power {
        on: bool,
        target: TargetSelector,
    },
    Rgb {
        rgb: Rgb,
        brightness: Option<Percent>,
        target: TargetSelector,
    },
    Brightness {
        level: Percent,
        target: TargetSelector,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Invocation {
    pub config: Option<PathBuf>,
    pub action: Action,
}

pub const USAGE: &str = "\
LumaLink headless CLI

Usage:
  lumalink ctl [--config PATH] list [--json]
  lumalink ctl [--config PATH] scene <SCENE_NAME>
  lumalink ctl [--config PATH] power <on|off> (--device NAME | --group NAME | --all)
  lumalink ctl [--config PATH] rgb <#RRGGBB> [--brightness 0-100] (--device NAME | --group NAME | --all)
  lumalink ctl [--config PATH] brightness <0-100> (--device NAME | --group NAME | --all)
  lumalink ctl --version
  lumalink ctl --help";

fn parse_hex(input: &str) -> Result<Rgb, String> {
    let s = input.trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("Invalid hex colour '{input}'. Expected #RRGGBB."));
    }
    let val = u32::from_str_radix(s, 16).map_err(|_| format!("Invalid hex colour '{input}'."))?;
    Ok(Rgb {
        red: ((val >> 16) & 0xff) as u8,
        green: ((val >> 8) & 0xff) as u8,
        blue: (val & 0xff) as u8,
    })
}

fn parse_pct(input: &str) -> Result<Percent, String> {
    let v = input
        .trim()
        .parse::<i32>()
        .map_err(|_| format!("Invalid percentage '{input}'. Expected 0..100."))?;
    Percent::try_from(v).map_err(|_| format!("Percentage '{input}' outside 0..100."))
}

fn parse_target_flags(args: &[String]) -> Result<(TargetSelector, Option<Percent>), String> {
    let mut selector = None;
    let mut brightness = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--device" | "-d" => {
                let name = args.get(i + 1).ok_or("Missing value for --device")?;
                if selector.is_some() {
                    return Err("Specify only one of --device, --group, or --all.".into());
                }
                selector = Some(TargetSelector::Device(name.clone()));
                i += 2;
            }
            "--group" | "-g" => {
                let name = args.get(i + 1).ok_or("Missing value for --group")?;
                if selector.is_some() {
                    return Err("Specify only one of --device, --group, or --all.".into());
                }
                selector = Some(TargetSelector::Group(name.clone()));
                i += 2;
            }
            "--all" | "-a" => {
                if selector.is_some() {
                    return Err("Specify only one of --device, --group, or --all.".into());
                }
                selector = Some(TargetSelector::All);
                i += 1;
            }
            "--brightness" | "-b" => {
                let val = args.get(i + 1).ok_or("Missing value for --brightness")?;
                brightness = Some(parse_pct(val)?);
                i += 2;
            }
            other => return Err(format!("Unknown argument '{other}'.\n\n{USAGE}")),
        }
    }
    let target =
        selector.ok_or_else(|| format!("Specify --device, --group, or --all.\n\n{USAGE}"))?;
    Ok((target, brightness))
}

pub fn parse_args(raw: &[String]) -> Result<Invocation, String> {
    let mut config = None;
    let mut rest = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == "--config" {
            let path = raw.get(i + 1).ok_or("Missing path for --config")?;
            config = Some(PathBuf::from(path));
            i += 2;
        } else {
            rest.push(raw[i].clone());
            i += 1;
        }
    }
    if rest.is_empty() || matches!(rest[0].as_str(), "--help" | "-h" | "help") {
        return Ok(Invocation {
            config,
            action: Action::Help,
        });
    }
    if matches!(rest[0].as_str(), "--version" | "-V" | "version") {
        return Ok(Invocation {
            config,
            action: Action::Version,
        });
    }
    let action = match rest[0].as_str() {
        "list" => {
            let json = match rest.get(1).map(String::as_str) {
                None => false,
                Some("--json") if rest.len() == 2 => true,
                _ => return Err(format!("Unexpected arguments for 'list'.\n\n{USAGE}")),
            };
            Action::List { json }
        }
        "scene" => {
            let name = rest
                .get(1)
                .filter(|_| rest.len() == 2)
                .ok_or_else(|| format!("Expected scene name.\n\n{USAGE}"))?;
            Action::Scene { name: name.clone() }
        }
        "power" => {
            let state = rest
                .get(1)
                .ok_or_else(|| format!("Expected 'on' or 'off'.\n\n{USAGE}"))?;
            let on = match state.to_ascii_lowercase().as_str() {
                "on" | "1" | "true" => true,
                "off" | "0" | "false" => false,
                _ => return Err(format!("Expected 'on' or 'off', got '{state}'.")),
            };
            let (target, extra_b) = parse_target_flags(&rest[2..])?;
            if extra_b.is_some() {
                return Err("--brightness is only valid with 'rgb'.".into());
            }
            Action::Power { on, target }
        }
        "rgb" => {
            let hex = rest
                .get(1)
                .ok_or_else(|| format!("Expected #RRGGBB colour.\n\n{USAGE}"))?;
            let rgb = parse_hex(hex)?;
            let (target, brightness) = parse_target_flags(&rest[2..])?;
            Action::Rgb {
                rgb,
                brightness,
                target,
            }
        }
        "brightness" => {
            let pct_arg = rest
                .get(1)
                .ok_or_else(|| format!("Expected brightness 0..100.\n\n{USAGE}"))?;
            let level = parse_pct(pct_arg)?;
            let (target, extra_b) = parse_target_flags(&rest[2..])?;
            if extra_b.is_some() {
                return Err("Unexpected --brightness flag.".into());
            }
            Action::Brightness { level, target }
        }
        other => return Err(format!("Unknown subcommand '{other}'.\n\n{USAGE}")),
    };
    Ok(Invocation { config, action })
}

#[derive(Debug, Clone)]
pub struct ResolvedTarget {
    pub id: DeviceId,
    pub alias: String,
    pub binding: Binding,
    pub look: Look,
}

pub fn resolve_targets(
    cfg: &Config,
    selector: &TargetSelector,
    look: Look,
) -> Result<Vec<ResolvedTarget>, String> {
    let ids: Vec<DeviceId> = match selector {
        TargetSelector::Device(name) => {
            let want = name.trim().to_lowercase();
            let dev = cfg
                .devices
                .iter()
                .find(|d| d.alias.trim().to_lowercase() == want)
                .ok_or_else(|| format!("Saved device '{name}' not found."))?;
            vec![dev.id()]
        }
        TargetSelector::Group(name) => {
            let want = name.trim().to_lowercase();
            let group = cfg
                .groups
                .iter()
                .find(|g| g.name.trim().to_lowercase() == want)
                .ok_or_else(|| format!("Saved group '{name}' not found."))?;
            group.members().iter().map(|e| e.device).collect()
        }
        TargetSelector::All => {
            if cfg.devices.is_empty() {
                return Err("No saved devices in configuration.".into());
            }
            cfg.devices.iter().map(|d| d.id()).collect()
        }
    };
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let dev = cfg
            .devices
            .iter()
            .find(|d| d.id() == id)
            .ok_or_else(|| "Referenced device missing from configuration.".to_string())?;
        let binding = dev
            .binding
            .clone()
            .ok_or_else(|| format!("Saved device '{}' has no Bluetooth binding.", dev.alias))?;
        if let (Some(hint), Some(ble_name)) = (&dev.profile_hint, dev.last_ble_name.as_deref())
            && let Some(profile) = protocol::profile_for(hint.driver, ble_name)
            && let Err(err) = profile.validate(Output::Main, &look)
        {
            return Err(format!(
                "Command incompatible with '{}' ({}): {err:?}.",
                dev.alias,
                protocol::driver_name(hint.driver)
            ));
        }
        out.push(ResolvedTarget {
            id,
            alias: dev.alias.clone(),
            binding,
            look,
        });
    }
    Ok(out)
}

pub fn resolve_scene(cfg: &Config, name: &str) -> Result<Vec<ResolvedTarget>, String> {
    let want = name.trim().to_lowercase();
    let scene = cfg
        .scenes
        .iter()
        .find(|s| s.name.trim().to_lowercase() == want)
        .ok_or_else(|| format!("Saved scene '{name}' not found."))?;
    let mut out = Vec::with_capacity(scene.entries().len());
    for &(endpoint, look) in scene.entries() {
        let dev = cfg
            .devices
            .iter()
            .find(|d| d.id() == endpoint.device)
            .ok_or_else(|| "Scene references a missing device.".to_string())?;
        let binding = dev
            .binding
            .clone()
            .ok_or_else(|| format!("Device '{}' in scene has no Bluetooth binding.", dev.alias))?;
        out.push(ResolvedTarget {
            id: dev.id(),
            alias: dev.alias.clone(),
            binding,
            look,
        });
    }
    Ok(out)
}

pub fn format_list(cfg: &Config, json: bool) -> String {
    if json {
        return serde_json::to_string_pretty(&serde_json::json!({
            "devices": cfg.devices.iter().map(|d| serde_json::json!({
                "alias": d.alias,
                "driver": d.profile_hint.as_ref().map(|k| protocol::driver_name(k.driver)),
                "bound": d.binding.is_some(),
            })).collect::<Vec<_>>(),
            "groups": cfg.groups.iter().map(|g| serde_json::json!({
                "name": g.name,
                "members": g.members().len(),
            })).collect::<Vec<_>>(),
            "scenes": cfg.scenes.iter().map(|s| serde_json::json!({
                "name": s.name,
                "targets": s.entries().len(),
            })).collect::<Vec<_>>(),
        }))
        .unwrap_or_default();
    }
    let mut out = String::new();
    out.push_str("Devices:\n");
    if cfg.devices.is_empty() {
        out.push_str("  (none)\n");
    } else {
        for d in &cfg.devices {
            let state = if d.binding.is_some() {
                "bound"
            } else {
                "unbound"
            };
            match d.profile_hint.as_ref() {
                Some(hint) => out.push_str(&format!(
                    "  - {} ({}, {state})\n",
                    d.alias,
                    protocol::driver_name(hint.driver)
                )),
                None => out.push_str(&format!("  - {} ({state})\n", d.alias)),
            }
        }
    }
    out.push_str("Groups:\n");
    if cfg.groups.is_empty() {
        out.push_str("  (none)\n");
    } else {
        for g in &cfg.groups {
            out.push_str(&format!("  - {} ({} targets)\n", g.name, g.members().len()));
        }
    }
    out.push_str("Scenes:\n");
    if cfg.scenes.is_empty() {
        out.push_str("  (none)\n");
    } else {
        for s in &cfg.scenes {
            out.push_str(&format!("  - {} ({} targets)\n", s.name, s.entries().len()));
        }
    }
    out
}

async fn execute_targets(
    backend: &mut impl Backend,
    preferred_adapter: Option<String>,
    targets: Vec<ResolvedTarget>,
) -> Result<Vec<(String, Result<(), String>)>, String> {
    backend.set_adapter(preferred_adapter);
    let bindings: Vec<Binding> = targets.iter().map(|t| t.binding.clone()).collect();
    let found = backend
        .locate_targets(&bindings)
        .await
        .map_err(|e| format!("BLE scan failed: {e:?}"))?;

    let mut results = Vec::with_capacity(targets.len());
    for (idx, target) in targets.into_iter().enumerate() {
        let Some(candidate) = found
            .iter()
            .find(|c| c.binding == target.binding && protocol::identify(c).is_ok())
            .cloned()
        else {
            results.push((target.alias, Err("device not found in scan".into())));
            continue;
        };
        let (link, _lost) =
            match timeout(Duration::from_secs(10), backend.prepare(&candidate)).await {
                Ok(Ok(pair)) => pair,
                Ok(Err(e)) => {
                    results.push((target.alias, Err(format!("prepare failed: {e:?}"))));
                    continue;
                }
                Err(_) => {
                    results.push((target.alias, Err("prepare timed out".into())));
                    continue;
                }
            };
        let (session, worker) = match Session::spawn(target.id, candidate.clone(), link) {
            Ok(pair) => pair,
            Err(e) => {
                results.push((target.alias, Err(format!("session error: {e:?}"))));
                continue;
            }
        };
        let mut updates = session.observe();
        if let Err(e) = session.connect() {
            session.close();
            let _ = worker.await;
            results.push((target.alias, Err(format!("connect failed: {e:?}"))));
            continue;
        }
        let ready = timeout(Duration::from_secs(20), async {
            loop {
                let st = updates.latest();
                match st.state {
                    SessionState::Ready => return Ok(()),
                    SessionState::Offline => {
                        return Err(format!(
                            "connection failed: {:?}",
                            st.error
                                .unwrap_or(lumalink::model::OperationError::Disconnected)
                        ));
                    }
                    _ => {
                        if updates.changed().await.is_none() {
                            return Err("session closed".into());
                        }
                    }
                }
            }
        })
        .await;
        let outcome = match ready {
            Ok(Ok(())) => {
                let cmds = target.look.commands();
                let deadline = Instant::now() + Duration::from_secs(10);
                let receipt = if cmds.len() == 1 {
                    session.try_send(OperationId(idx as u64 + 1), cmds[0], deadline)
                } else {
                    session.try_scene(OperationId(idx as u64 + 1), target.look, deadline)
                };
                match receipt {
                    Ok(rx) => match rx.await {
                        Ok(res) if res.outcome == Outcome::Sent => Ok(()),
                        Ok(res) => Err(format!("{:?}", res.outcome)),
                        Err(_) => Err("operation dropped".into()),
                    },
                    Err(e) => Err(format!("enqueue failed: {e:?}")),
                }
            }
            Ok(Err(e)) => Err(e),
            Err(_) => Err("connect timed out".into()),
        };
        session.disconnect();
        session.close();
        let _ = timeout(Duration::from_secs(5), worker).await;
        results.push((target.alias, outcome));
    }
    Ok(results)
}

pub fn run(args: &[String]) -> ExitCode {
    let invocation = match parse_args(args) {
        Ok(inv) => inv,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    if matches!(invocation.action, Action::Help) {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if matches!(invocation.action, Action::Version) {
        println!("LumaLink {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let path = match invocation.config {
        Some(p) => p,
        None => match config::path() {
            Ok(p) => p,
            Err(e) => {
                eprintln!("Config path error: {e}");
                return ExitCode::FAILURE;
            }
        },
    };
    let (_, cfg) = match Store::open(path) {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("Failed to open configuration: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Action::List { json } = invocation.action {
        print!("{}", format_list(&cfg, json));
        return ExitCode::SUCCESS;
    }
    let targets = match invocation.action {
        Action::Scene { name } => resolve_scene(&cfg, &name),
        Action::Power { on, target } => resolve_targets(
            &cfg,
            &target,
            Look {
                power: Some(on),
                ..Default::default()
            },
        ),
        Action::Rgb {
            rgb,
            brightness,
            target,
        } => resolve_targets(
            &cfg,
            &target,
            Look {
                power: None,
                brightness,
                mode: Some(Mode::Rgb(rgb)),
            },
        ),
        Action::Brightness { level, target } => resolve_targets(
            &cfg,
            &target,
            Look {
                brightness: Some(level),
                ..Default::default()
            },
        ),
        Action::Help | Action::Version | Action::List { .. } => unreachable!(),
    };
    let targets = match targets {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("Runtime error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut backend = Bluetooth::default();
    let results = match runtime.block_on(execute_targets(
        &mut backend,
        cfg.settings.adapter.clone(),
        targets,
    )) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let mut all_ok = true;
    for (alias, res) in results {
        match res {
            Ok(()) => println!("{alias}: sent"),
            Err(e) => {
                all_ok = false;
                eprintln!("{alias}: failed ({e})");
            }
        }
    }
    if all_ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups;
    use lumalink::model::{EndpointId, Group, GroupId, Output, Scene, SceneId};

    fn sv(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parses_cli_subcommands_and_flags() {
        assert_eq!(parse_args(&sv(&[])).unwrap().action, Action::Help);
        assert_eq!(
            parse_args(&sv(&["list", "--json"])).unwrap().action,
            Action::List { json: true }
        );
        assert_eq!(
            parse_args(&sv(&["--config", "/tmp/c.json", "scene", "Wieczór"])).unwrap(),
            Invocation {
                config: Some(PathBuf::from("/tmp/c.json")),
                action: Action::Scene {
                    name: "Wieczór".into()
                }
            }
        );
        assert_eq!(
            parse_args(&sv(&["power", "off", "--all"])).unwrap().action,
            Action::Power {
                on: false,
                target: TargetSelector::All,
            }
        );
        assert_eq!(
            parse_args(&sv(&[
                "rgb",
                "#FF7020",
                "--brightness",
                "40",
                "--group",
                "Pokój"
            ]))
            .unwrap()
            .action,
            Action::Rgb {
                rgb: Rgb {
                    red: 0xFF,
                    green: 0x70,
                    blue: 0x20
                },
                brightness: Some(Percent::try_from(40).unwrap()),
                target: TargetSelector::Group("Pokój".into()),
            }
        );
        assert!(parse_args(&sv(&["rgb", "badhex", "--all"])).is_err());
        assert!(parse_args(&sv(&["power", "on"])).is_err());
    }

    #[test]
    fn resolves_devices_groups_scenes_and_formats_list() {
        let mut cfg = Config::default();
        let c1 = groups::tests::lamp("dev-1", "MELK-OA21 A1");
        cfg.remember(&c1, "Biurko", None).unwrap();
        let id1 = cfg.devices[0].id();
        cfg.groups.push(Group::new(
            GroupId(std::num::NonZeroU128::new(1).unwrap()),
            "Pokój".into(),
            vec![EndpointId {
                device: id1,
                output: Output::Main,
            }],
        ));
        cfg.scenes.push(
            Scene::new(
                SceneId(std::num::NonZeroU128::new(2).unwrap()),
                "Wieczór".into(),
                vec![(
                    EndpointId {
                        device: id1,
                        output: Output::Main,
                    },
                    Look {
                        power: Some(true),
                        ..Default::default()
                    },
                )],
            )
            .unwrap(),
        );
        let t = resolve_targets(
            &cfg,
            &TargetSelector::Device("biurko".into()),
            Look::default(),
        )
        .unwrap();
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].binding.peripheral, "dev-1");
        let s = resolve_scene(&cfg, "wieczór").unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].look.power, Some(true));
        let txt = format_list(&cfg, false);
        assert!(txt.contains("Biurko (fff0, bound)"));
        assert!(txt.contains("Pokój (1 targets)"));
        assert!(txt.contains("Wieczór (1 targets)"));
        let js: serde_json::Value = serde_json::from_str(&format_list(&cfg, true)).unwrap();
        assert_eq!(js["devices"][0]["alias"], "Biurko");
        assert_eq!(js["devices"][0]["driver"], "fff0");
    }

    #[test]
    fn cli_validates_profile_capabilities_and_version_flag() {
        assert_eq!(
            parse_args(&sv(&["--version"])).unwrap().action,
            Action::Version
        );
        let mut cfg = Config::default();
        let triones = groups::tests::lamp("dev-tr", "Triones-1234");
        let magic = groups::tests::lamp("dev-mh", "LEDnet5678");
        cfg.remember(&triones, "Tasma", None).unwrap();
        cfg.remember(&magic, "Sufit", None).unwrap();

        // Triones/MagicHome do not have a separate brightness channel -> rejected before BLE scan.
        let err = resolve_targets(
            &cfg,
            &TargetSelector::Device("Tasma".into()),
            Look {
                brightness: Some(Percent::try_from(50).unwrap()),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(err.contains("triones"));
        assert!(err.contains("Brightness"));

        // RGB and Power are supported on both.
        assert!(
            resolve_targets(
                &cfg,
                &TargetSelector::All,
                Look {
                    mode: Some(Mode::Rgb(Rgb {
                        red: 10,
                        green: 20,
                        blue: 30,
                    })),
                    ..Default::default()
                },
            )
            .is_ok()
        );

        let txt = format_list(&cfg, false);
        assert!(txt.contains("Tasma (triones, bound)"));
        assert!(txt.contains("Sufit (magichome, bound)"));
        let js: serde_json::Value = serde_json::from_str(&format_list(&cfg, true)).unwrap();
        assert_eq!(js["devices"][0]["driver"], "triones");
        assert_eq!(js["devices"][1]["driver"], "magichome");
    }
}

// SPDX-License-Identifier: GPL-3.0-only

//! Headless CLI mode (`lumalink ctl ...`). Runs before Slint/Winit is
//! initialized, keeping memory usage minimal (~6–16 MiB RSS). When a local
//! LumaLink GUI/tray instance is running, commands route over local IPC to
//! reuse active BLE sessions without `Busy` conflicts; otherwise they fall
//! back to parallel standalone BLE execution.

use crate::config::{self, Config, Store};
use crate::control::{Backend, Bluetooth};
use crate::ipc::{self, IpcRequest, IpcResponse, IpcTarget};
use futures_util::{StreamExt, stream::FuturesUnordered};
use lumalink::{
    app::session::Session,
    model::{
        Binding, DeviceId, EffectKey, EffectKind, Look, Mode, OperationId, Outcome, Output,
        Percent, Profile, Rgb, SessionState, WhiteMix,
    },
    protocol,
};
use std::{path::PathBuf, process::ExitCode};
use tokio::time::{Duration, Instant, timeout};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetSelector {
    Device(String),
    Group(String),
    All,
}

impl TargetSelector {
    fn to_ipc(&self) -> IpcTarget {
        match self {
            Self::Device(n) => IpcTarget::Device(n.clone()),
            Self::Group(n) => IpcTarget::Group(n.clone()),
            Self::All => IpcTarget::All,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Help,
    Version,
    Status {
        json: bool,
    },
    Show,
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
    Toggle {
        default_on: bool,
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
    White {
        level: Percent,
        target: TargetSelector,
    },
    Ct {
        warm: Percent,
        target: TargetSelector,
    },
    Effect {
        id: u16,
        speed: Option<Percent>,
        brightness: Option<Percent>,
        scene: bool,
        target: TargetSelector,
    },
    Sleep {
        minutes: Option<u64>,
    },
    Query,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Invocation {
    pub config: Option<PathBuf>,
    pub standalone: bool,
    pub action: Action,
}

pub const USAGE: &str = "\
LumaLink headless CLI

Usage:
  lumalink ctl [--config PATH] list [--json]
  lumalink ctl status [--json]
  lumalink ctl show
  lumalink ctl [--standalone] [--config PATH] scene <SCENE_NAME>
  lumalink ctl [--standalone] [--config PATH] power <on|off> (--device NAME | --group NAME | --all)
  lumalink ctl [--standalone] [--config PATH] toggle [--default on|off] (--device NAME | --group NAME | --all)
  lumalink ctl [--standalone] [--config PATH] rgb <#RRGGBB> [--brightness 0-100] (--device NAME | --group NAME | --all)
  lumalink ctl [--standalone] [--config PATH] brightness <0-100> (--device NAME | --group NAME | --all)
  lumalink ctl [--standalone] [--config PATH] white <0-100> (--device NAME | --group NAME | --all)
  lumalink ctl [--standalone] [--config PATH] ct <0-100> (--device NAME | --group NAME | --all)
  lumalink ctl [--standalone] [--config PATH] effect <ID> [--speed 0-100] [--brightness 1-100] [--scene] (--device NAME | --group NAME | --all)
  lumalink ctl sleep <MINUTES|off>
  lumalink ctl query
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

fn parse_on_off(input: &str) -> Result<bool, String> {
    match input.trim().to_ascii_lowercase().as_str() {
        "on" | "1" | "true" => Ok(true),
        "off" | "0" | "false" => Ok(false),
        _ => Err(format!("Expected 'on' or 'off', got '{input}'.")),
    }
}

#[derive(Default)]
struct ExtraFlags {
    brightness: Option<Percent>,
    speed: Option<Percent>,
    scene: bool,
    default_on: Option<bool>,
}

fn parse_target_flags(args: &[String]) -> Result<(TargetSelector, ExtraFlags), String> {
    let mut selector = None;
    let mut extra = ExtraFlags::default();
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
                extra.brightness = Some(parse_pct(val)?);
                i += 2;
            }
            "--speed" | "-s" => {
                let val = args.get(i + 1).ok_or("Missing value for --speed")?;
                extra.speed = Some(parse_pct(val)?);
                i += 2;
            }
            "--scene" => {
                extra.scene = true;
                i += 1;
            }
            "--default" => {
                let val = args.get(i + 1).ok_or("Missing value for --default")?;
                extra.default_on = Some(parse_on_off(val)?);
                i += 2;
            }
            other => return Err(format!("Unknown argument '{other}'.\n\n{USAGE}")),
        }
    }
    let target =
        selector.ok_or_else(|| format!("Specify --device, --group, or --all.\n\n{USAGE}"))?;
    Ok((target, extra))
}

fn reject_extras(
    extra: &ExtraFlags,
    allow_b: bool,
    allow_eff: bool,
    allow_def: bool,
) -> Result<(), String> {
    if !allow_b && extra.brightness.is_some() {
        return Err("--brightness is only valid with 'rgb' or 'effect'.".into());
    }
    if !allow_eff && (extra.speed.is_some() || extra.scene) {
        return Err("--speed and --scene are only valid with 'effect'.".into());
    }
    if !allow_def && extra.default_on.is_some() {
        return Err("--default is only valid with 'toggle'.".into());
    }
    Ok(())
}

pub fn parse_args(raw: &[String]) -> Result<Invocation, String> {
    let mut config = None;
    let mut standalone = false;
    let mut rest = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "--config" => {
                let path = raw.get(i + 1).ok_or("Missing path for --config")?;
                config = Some(PathBuf::from(path));
                i += 2;
            }
            "--standalone" => {
                standalone = true;
                i += 1;
            }
            _ => {
                rest.push(raw[i].clone());
                i += 1;
            }
        }
    }
    if rest.is_empty() || matches!(rest[0].as_str(), "--help" | "-h" | "help") {
        return Ok(Invocation {
            config,
            standalone,
            action: Action::Help,
        });
    }
    if matches!(rest[0].as_str(), "--version" | "-V" | "version") {
        return Ok(Invocation {
            config,
            standalone,
            action: Action::Version,
        });
    }
    let action = match rest[0].as_str() {
        "status" => {
            let json = match rest.get(1).map(String::as_str) {
                None => false,
                Some("--json") if rest.len() == 2 => true,
                _ => return Err(format!("Unexpected arguments for 'status'.\n\n{USAGE}")),
            };
            Action::Status { json }
        }
        "show" => {
            if rest.len() != 1 {
                return Err(format!("Unexpected arguments for 'show'.\n\n{USAGE}"));
            }
            Action::Show
        }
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
            let on = parse_on_off(state)?;
            let (target, extra) = parse_target_flags(&rest[2..])?;
            reject_extras(&extra, false, false, false)?;
            Action::Power { on, target }
        }
        "toggle" => {
            let (target, extra) = parse_target_flags(&rest[1..])?;
            reject_extras(&extra, false, false, true)?;
            Action::Toggle {
                default_on: extra.default_on.unwrap_or(true),
                target,
            }
        }
        "rgb" => {
            let hex = rest
                .get(1)
                .ok_or_else(|| format!("Expected #RRGGBB colour.\n\n{USAGE}"))?;
            let rgb = parse_hex(hex)?;
            let (target, extra) = parse_target_flags(&rest[2..])?;
            reject_extras(&extra, true, false, false)?;
            Action::Rgb {
                rgb,
                brightness: extra.brightness,
                target,
            }
        }
        "brightness" => {
            let pct_arg = rest
                .get(1)
                .ok_or_else(|| format!("Expected brightness 0..100.\n\n{USAGE}"))?;
            let level = parse_pct(pct_arg)?;
            let (target, extra) = parse_target_flags(&rest[2..])?;
            reject_extras(&extra, false, false, false)?;
            Action::Brightness { level, target }
        }
        "white" => {
            let pct_arg = rest
                .get(1)
                .ok_or_else(|| format!("Expected white level 0..100.\n\n{USAGE}"))?;
            let level = parse_pct(pct_arg)?;
            let (target, extra) = parse_target_flags(&rest[2..])?;
            reject_extras(&extra, false, false, false)?;
            Action::White { level, target }
        }
        "ct" => {
            let pct_arg = rest
                .get(1)
                .ok_or_else(|| format!("Expected warm white percentage 0..100.\n\n{USAGE}"))?;
            let warm = parse_pct(pct_arg)?;
            let (target, extra) = parse_target_flags(&rest[2..])?;
            reject_extras(&extra, false, false, false)?;
            Action::Ct { warm, target }
        }
        "effect" => {
            let id_arg = rest
                .get(1)
                .ok_or_else(|| format!("Expected numeric effect ID.\n\n{USAGE}"))?;
            let id = id_arg
                .trim()
                .parse::<u16>()
                .map_err(|_| format!("Invalid effect ID '{id_arg}'."))?;
            let (target, extra) = parse_target_flags(&rest[2..])?;
            reject_extras(&extra, true, true, false)?;
            if extra.brightness == Some(Percent::ZERO)
                || (extra.scene && extra.brightness.is_some())
            {
                return Err(
                    "Effect brightness must be 1-100 and cannot be used with --scene.".into(),
                );
            }
            Action::Effect {
                id,
                speed: extra.speed,
                brightness: extra.brightness,
                scene: extra.scene,
                target,
            }
        }
        "sleep" => {
            let arg = rest
                .get(1)
                .filter(|_| rest.len() == 2)
                .ok_or_else(|| format!("Expected minutes or 'off'.\n\n{USAGE}"))?;
            let minutes = match arg.trim().to_ascii_lowercase().as_str() {
                "off" | "0" | "cancel" => None,
                other => {
                    let m = other
                        .parse::<u64>()
                        .map_err(|_| format!("Invalid sleep minutes '{arg}'."))?;
                    if m == 0 || m > 1440 {
                        return Err("Sleep timer minutes must be between 1 and 1440.".into());
                    }
                    Some(m)
                }
            };
            Action::Sleep { minutes }
        }
        "query" => {
            if rest.len() != 1 {
                return Err(format!("Unexpected arguments for 'query'.\n\n{USAGE}"));
            }
            Action::Query
        }
        other => return Err(format!("Unknown subcommand '{other}'.\n\n{USAGE}")),
    };
    Ok(Invocation {
        config,
        standalone,
        action,
    })
}

fn to_ipc_request(action: &Action) -> Option<IpcRequest> {
    match action {
        Action::Status { .. } => Some(IpcRequest::Status),
        Action::Show => Some(IpcRequest::ShowWindow),
        Action::Scene { name } => Some(IpcRequest::Scene { name: name.clone() }),
        Action::Power { on, target } => Some(IpcRequest::Power {
            on: *on,
            target: target.to_ipc(),
        }),
        Action::Toggle { default_on, target } => Some(IpcRequest::Toggle {
            default_on: *default_on,
            target: target.to_ipc(),
        }),
        Action::Rgb {
            rgb,
            brightness,
            target,
        } => Some(IpcRequest::Rgb {
            r: rgb.red,
            g: rgb.green,
            b: rgb.blue,
            brightness: brightness.map(Percent::value),
            target: target.to_ipc(),
        }),
        Action::Brightness { level, target } => Some(IpcRequest::Brightness {
            level: level.value(),
            target: target.to_ipc(),
        }),
        Action::White { level, target } => Some(IpcRequest::White {
            level: level.value(),
            target: target.to_ipc(),
        }),
        Action::Ct { warm, target } => Some(IpcRequest::Ct {
            warm: warm.value(),
            target: target.to_ipc(),
        }),
        Action::Effect {
            id,
            speed,
            brightness,
            scene,
            target,
        } => Some(IpcRequest::Effect {
            id: *id,
            speed: speed.map(Percent::value),
            brightness: brightness.map(Percent::value),
            scene: *scene,
            target: target.to_ipc(),
        }),
        Action::Sleep { minutes } => Some(IpcRequest::Sleep { minutes: *minutes }),
        Action::Query => Some(IpcRequest::QueryState),
        Action::Help | Action::Version | Action::List { .. } => None,
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedTarget {
    pub id: DeviceId,
    pub alias: String,
    pub binding: Binding,
    pub look: Look,
}

fn resolve_target_ids(cfg: &Config, selector: &TargetSelector) -> Result<Vec<DeviceId>, String> {
    match selector {
        TargetSelector::Device(name) => {
            let want = name.trim().to_lowercase();
            let dev = cfg
                .devices
                .iter()
                .find(|d| d.alias.trim().to_lowercase() == want)
                .ok_or_else(|| format!("Saved device '{name}' not found."))?;
            Ok(vec![dev.id()])
        }
        TargetSelector::Group(name) => {
            let want = name.trim().to_lowercase();
            let group = cfg
                .groups
                .iter()
                .find(|g| g.name.trim().to_lowercase() == want)
                .ok_or_else(|| format!("Saved group '{name}' not found."))?;
            Ok(group.members().iter().map(|e| e.device).collect())
        }
        TargetSelector::All => {
            if cfg.devices.is_empty() {
                return Err("No saved devices in configuration.".into());
            }
            Ok(cfg.devices.iter().map(|d| d.id()).collect())
        }
    }
}

pub fn resolve_targets(
    cfg: &Config,
    selector: &TargetSelector,
    look: Look,
) -> Result<Vec<ResolvedTarget>, String> {
    resolve_targets_with(cfg, selector, |_| Ok(look))
}

pub fn resolve_targets_with(
    cfg: &Config,
    selector: &TargetSelector,
    make_look: impl Fn(Option<&Profile>) -> Result<Look, String>,
) -> Result<Vec<ResolvedTarget>, String> {
    let ids = resolve_target_ids(cfg, selector)?;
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
        let profile = dev
            .profile_hint
            .as_ref()
            .zip(dev.last_ble_name.as_deref())
            .and_then(|(hint, ble_name)| protocol::profile_for(hint.driver, ble_name));
        let look =
            make_look(profile.as_ref()).map_err(|e| format!("Device '{}': {e}", dev.alias))?;
        if let Some(p) = &profile
            && let Err(err) = p.validate(Output::Main, &look)
        {
            return Err(format!(
                "Command incompatible with '{}' ({}): {err:?}.",
                dev.alias,
                protocol::driver_name(p.key.driver)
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

async fn run_one_target(
    backend: &impl Backend,
    idx: usize,
    target: ResolvedTarget,
    candidate: Option<lumalink::model::Candidate>,
) -> (usize, String, Result<(), String>) {
    let Some(candidate) = candidate else {
        return (idx, target.alias, Err("device not found in scan".into()));
    };
    let (link, _lost) = match timeout(Duration::from_secs(10), backend.prepare(&candidate)).await {
        Ok(Ok(pair)) => pair,
        Ok(Err(e)) => return (idx, target.alias, Err(format!("prepare failed: {e:?}"))),
        Err(_) => return (idx, target.alias, Err("prepare timed out".into())),
    };
    let (session, worker) = match Session::spawn(target.id, candidate.clone(), link) {
        Ok(pair) => pair,
        Err(e) => return (idx, target.alias, Err(format!("session error: {e:?}"))),
    };
    let mut updates = session.observe();
    if let Err(e) = session.connect() {
        session.close();
        let _ = worker.await;
        return (idx, target.alias, Err(format!("connect failed: {e:?}")));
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
    (idx, target.alias, outcome)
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

    let backend_ref: &_ = backend;
    let mut futs = FuturesUnordered::new();
    for (idx, target) in targets.into_iter().enumerate() {
        let candidate = found
            .iter()
            .find(|c| c.binding == target.binding && protocol::identify(c).is_ok())
            .cloned();
        futs.push(run_one_target(backend_ref, idx, target, candidate));
    }
    let mut ordered = Vec::new();
    while let Some(item) = futs.next().await {
        ordered.push(item);
    }
    ordered.sort_by_key(|(idx, _, _)| *idx);
    Ok(ordered
        .into_iter()
        .map(|(_, alias, res)| (alias, res))
        .collect())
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

    // IPC-first routing when a local GUI/tray instance is running.
    if !invocation.standalone
        && invocation.config.is_none()
        && let Some(ipc_req) = to_ipc_request(&invocation.action)
    {
        if let Some(reply) = ipc::try_send(&ipc_req) {
            return match reply {
                Ok(IpcResponse::Ok { message, data }) => {
                    if let Action::Status { json: true } = invocation.action {
                        if let Some(val) = data {
                            println!("{}", serde_json::to_string_pretty(&val).unwrap_or_default());
                        } else {
                            println!("{{\"state\": \"{message}\"}}");
                        }
                    } else {
                        println!("{message}");
                    }
                    ExitCode::SUCCESS
                }
                Ok(IpcResponse::Error { message }) => {
                    eprintln!("{message}");
                    ExitCode::FAILURE
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            };
        }
        // Commands that require a running GUI instance.
        match invocation.action {
            Action::Status { json } => {
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "running": false,
                            "state": "not_running",
                        }))
                        .unwrap_or_default()
                    );
                } else {
                    println!("not running");
                }
                return ExitCode::SUCCESS;
            }
            Action::Show => {
                eprintln!("LumaLink GUI is not running.");
                return ExitCode::FAILURE;
            }
            Action::Sleep { .. } => {
                eprintln!("Sleep timer requires a running LumaLink GUI/tray session.");
                return ExitCode::FAILURE;
            }
            Action::Query => {
                eprintln!("State query requires a running LumaLink GUI/tray session.");
                return ExitCode::FAILURE;
            }
            _ => {}
        }
    } else if matches!(
        invocation.action,
        Action::Status { .. } | Action::Show | Action::Sleep { .. } | Action::Query
    ) {
        eprintln!(
            "This command requires a running LumaLink GUI/tray instance (omit --standalone)."
        );
        return ExitCode::from(2);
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
        Action::Toggle { default_on, target } => resolve_targets(
            &cfg,
            &target,
            Look {
                power: Some(default_on),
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
        Action::White { level, target } => resolve_targets(
            &cfg,
            &target,
            Look {
                mode: Some(Mode::White(level)),
                ..Default::default()
            },
        ),
        Action::Ct { warm, target } => resolve_targets(
            &cfg,
            &target,
            Look {
                mode: Some(Mode::Ct(WhiteMix { warm })),
                ..Default::default()
            },
        ),
        Action::Effect {
            id,
            speed,
            brightness,
            scene,
            target,
        } => resolve_targets_with(&cfg, &target, |profile| {
            let p = profile
                .ok_or_else(|| "profile unknown; scan and save the device first".to_string())?;
            let caps = p
                .outputs
                .get(&Output::Main)
                .ok_or_else(|| "device has no Main output".to_string())?;
            let catalog = caps
                .effects
                .ok_or_else(|| "device does not support effects".to_string())?;
            let kind = if scene {
                EffectKind::HardwareScene
            } else {
                EffectKind::Effect
            };
            Ok(Look {
                mode: Some(Mode::Effect {
                    brightness,
                    key: EffectKey {
                        driver: p.key.driver,
                        catalog,
                        kind,
                        id,
                    },
                    speed,
                }),
                ..Default::default()
            })
        }),
        Action::Help
        | Action::Version
        | Action::List { .. }
        | Action::Status { .. }
        | Action::Show
        | Action::Sleep { .. }
        | Action::Query => unreachable!(),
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
            parse_args(&sv(&["status", "--json"])).unwrap().action,
            Action::Status { json: true }
        );
        assert_eq!(parse_args(&sv(&["show"])).unwrap().action, Action::Show);
        assert_eq!(
            parse_args(&sv(&["sleep", "30"])).unwrap().action,
            Action::Sleep { minutes: Some(30) }
        );
        assert_eq!(
            parse_args(&sv(&["sleep", "off"])).unwrap().action,
            Action::Sleep { minutes: None }
        );
        assert_eq!(parse_args(&sv(&["query"])).unwrap().action, Action::Query);
        assert!(parse_args(&sv(&["query", "extra"])).is_err());
        assert_eq!(
            parse_args(&sv(&[
                "--standalone",
                "--config",
                "/tmp/c.json",
                "scene",
                "Wieczór"
            ]))
            .unwrap(),
            Invocation {
                config: Some(PathBuf::from("/tmp/c.json")),
                standalone: true,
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
            parse_args(&sv(&["toggle", "--default", "off", "--all"]))
                .unwrap()
                .action,
            Action::Toggle {
                default_on: false,
                target: TargetSelector::All,
            }
        );
        assert_eq!(
            parse_args(&sv(&["white", "75", "--device", "Desk"]))
                .unwrap()
                .action,
            Action::White {
                level: Percent::try_from(75).unwrap(),
                target: TargetSelector::Device("Desk".into()),
            }
        );
        assert_eq!(
            parse_args(&sv(&["ct", "30", "--device", "Desk"]))
                .unwrap()
                .action,
            Action::Ct {
                warm: Percent::try_from(30).unwrap(),
                target: TargetSelector::Device("Desk".into()),
            }
        );
        assert_eq!(
            parse_args(&sv(&["effect", "49", "--speed", "80", "--scene", "--all"]))
                .unwrap()
                .action,
            Action::Effect {
                id: 49,
                speed: Some(Percent::try_from(80).unwrap()),
                brightness: None,
                scene: true,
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
        let args = parse_args(&sv(&[
            "effect",
            "37",
            "--speed",
            "0",
            "--brightness",
            "43",
            "--all",
        ]))
        .unwrap();
        assert!(matches!(
            to_ipc_request(&args.action),
            Some(IpcRequest::Effect {
                id: 37,
                speed: Some(0),
                brightness: Some(43),
                ..
            })
        ));
        assert!(parse_args(&sv(&["effect", "37", "--brightness", "0", "--all"])).is_err());
        assert!(parse_args(&sv(&["rgb", "badhex", "--all"])).is_err());
        assert!(parse_args(&sv(&["power", "on"])).is_err());
        assert!(parse_args(&sv(&["white", "50", "--speed", "10", "--all"])).is_err());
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
        let lednetwf = groups::tests::lamp("dev-wf", "LEDnetWF010033C5C1F6");
        let lotus = groups::tests::lamp("dev-lt", "ELK-BLEDOM");
        cfg.remember(&triones, "Tasma", None).unwrap();
        cfg.remember(&magic, "Sufit", None).unwrap();
        cfg.remember(&lednetwf, "Pokoj", None).unwrap();
        cfg.remember(&lotus, "Biurko", None).unwrap();

        // Triones does not have a separate brightness channel -> rejected before BLE scan.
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

        // Triones does not support CT -> rejected before BLE scan.
        let err_ct = resolve_targets(
            &cfg,
            &TargetSelector::Device("Tasma".into()),
            Look {
                mode: Some(Mode::Ct(WhiteMix {
                    warm: Percent::try_from(40).unwrap(),
                })),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(err_ct.contains("Ct"));

        // LEDnetWF 0x33 (Ctrl_Mini_RGB) has no White or Brightness channel -> rejected before BLE scan.
        let err_wf_white = resolve_targets(
            &cfg,
            &TargetSelector::Device("Pokoj".into()),
            Look {
                mode: Some(Mode::White(Percent::try_from(50).unwrap())),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(err_wf_white.contains("lednetwf"));
        assert!(err_wf_white.contains("White"));
        let err = resolve_targets(
            &cfg,
            &TargetSelector::Device("Pokoj".into()),
            Look {
                brightness: Some(Percent::FULL),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(err.contains("lednetwf") && err.contains("Brightness"));

        // Lotus supports White and CT.
        assert!(
            resolve_targets(
                &cfg,
                &TargetSelector::Device("Biurko".into()),
                Look {
                    mode: Some(Mode::White(Percent::try_from(80).unwrap())),
                    ..Default::default()
                },
            )
            .is_ok()
        );

        let txt = format_list(&cfg, false);
        assert!(txt.contains("Tasma (triones, bound)"));
        assert!(txt.contains("Sufit (magichome, bound)"));
        assert!(txt.contains("Pokoj (lednetwf, bound)"));
        assert!(txt.contains("Biurko (fff0, bound)"));
    }
}

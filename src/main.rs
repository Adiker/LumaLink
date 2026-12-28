// SPDX-License-Identifier: GPL-3.0-only

#[macro_use]
mod i18n;
mod autostart;
#[cfg(feature = "budget")]
mod budget;
mod cli;
mod config;
mod control;
mod desktop;
mod groups;
mod ipc;
mod library;
mod panel;
mod scenes;
mod scheduler;
mod tray;
use control::{Request, State, View};
use lumalink::model::{Command, Mode, Percent, Rgb};
use serde_json as _;
use slint::{ComponentHandle, Model};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::mpsc;

slint::include_modules!();

#[cfg(any(
    all(feature = "software", feature = "femtovg"),
    not(any(feature = "software", feature = "femtovg"))
))]
compile_error!("Select exactly one renderer: software or femtovg");

const RENDERER: &str = if cfg!(feature = "femtovg") {
    "femtovg"
} else {
    "software"
};

fn main() -> Result<(), slint::PlatformError> {
    if std::env::args_os().nth(1).as_deref() == Some("--version".as_ref()) {
        println!("LumaLink {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if std::env::args_os().nth(1).as_deref() == Some("ctl".as_ref()) {
        let args: Vec<String> = std::env::args().skip(2).collect();
        let code = cli::run(&args);
        if code != std::process::ExitCode::SUCCESS {
            std::process::exit(1);
        }
        return Ok(());
    }

    let arg1 = std::env::args_os().nth(1);
    let is_special_mode = matches!(
        arg1.as_deref().and_then(|s| s.to_str()),
        Some("--probe" | "--budget" | "--budget-start")
    );
    let start_in_tray_arg = std::env::args_os().any(|a| a == "--tray");
    if !is_special_mode {
        let probe_req = if start_in_tray_arg {
            ipc::IpcRequest::Ping
        } else {
            ipc::IpcRequest::ShowWindow
        };
        if matches!(
            ipc::try_send(&probe_req),
            Some(Ok(ipc::IpcResponse::Ok { .. }))
        ) {
            return Ok(());
        }
    }

    #[cfg(feature = "budget")]
    let start = std::time::Instant::now();
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name(RENDERER.into())
        .select()?;
    #[cfg(feature = "budget")]
    let backend_us = start.elapsed().as_micros();
    // Match lumalink.desktop before winit creates the Wayland or X11 window.
    #[cfg(target_os = "linux")]
    slint::set_xdg_app_id(env!("CARGO_PKG_NAME"))?;
    let ui = MainWindow::new()?;
    ui.set_renderer(
        if cfg!(feature = "femtovg") {
            "FemtoVG · OpenGL"
        } else {
            "Software"
        }
        .into(),
    );
    ui.on_close_requested(|| {
        let _ = slint::quit_event_loop();
    });
    let probe = std::env::args_os().nth(1).as_deref() == Some("--probe".as_ref());
    ui.set_probe(probe);
    if probe {
        i18n::Language::Pl.apply(&ui);
        let weak = ui.as_weak();
        ui.on_change_language(move |index| {
            let language = crate::i18n::Language::from_index(index);
            language.apply(&weak.unwrap());
        });
    }
    ui.show()?;
    #[cfg(feature = "budget")]
    if std::env::args_os().nth(1).as_deref() == Some("--budget-start".as_ref()) {
        let show_us = start.elapsed().as_micros();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            println!(
                "{}",
                serde_json::json!({
                    "backend_us": backend_us, "show_us": show_us,
                    "loop_us": start.elapsed().as_micros()
                })
            );
        });
    }
    if probe {
        let handle = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(500), move || {
            if let Some(ui) = handle.upgrade() {
                let size = ui.window().size();
                println!(
                    "{} {} {} {}",
                    RENDERER,
                    size.width,
                    size.height,
                    ui.window().scale_factor()
                );
            }
        });
        return slint::run_event_loop();
    }
    #[cfg(feature = "budget")]
    if std::env::args_os().nth(1).as_deref() == Some("--budget".as_ref()) {
        return budget::start(&ui);
    }
    run_window(&ui, control::Bluetooth::default(), config::path())
}

fn run_window(
    ui: &MainWindow,
    backend: impl control::Backend + Send + 'static,
    path: std::io::Result<std::path::PathBuf>,
) -> Result<(), slint::PlatformError> {
    let (tx, rx) = mpsc::channel(128);
    let (library, writer) = library::start(ui, path)?;
    if let Some(adapter) = library.lock().unwrap().preferred_adapter() {
        let _ = tx.try_send(Request::SetAdapter(Some(adapter)));
    }
    bind(ui, &tx, library.clone());
    let handle = ui.as_weak();
    let mut builder = tokio::runtime::Builder::new_current_thread();
    #[cfg(feature = "budget")]
    builder.on_thread_unpark(|| {
        budget::WAKES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    let runtime = builder
        .enable_all()
        .build()
        .map_err(|e| slint::PlatformError::Other(e.to_string()))?;
    #[cfg(feature = "budget")]
    if std::env::args_os().nth(1).as_deref() == Some("--budget".as_ref()) {
        budget::listen(ui, runtime.handle().clone(), tx.downgrade());
    }
    let history = Arc::new(Mutex::new(std::collections::VecDeque::new()));
    let weak = ui.as_weak();
    let log = history.clone();
    ui.on_sync_history(move || {
        if let Some(ui) = weak.upgrade() {
            sync_history(&ui, &log);
        }
    });
    let weak = ui.as_weak();
    let log = history.clone();
    ui.on_copy_diagnostics(move || {
        let Some(ui) = weak.upgrade() else { return };
        let events: Vec<String> = log.lock().unwrap().iter().cloned().collect();
        let report = panel::diagnostic_report(&ui, &events);
        let msg = match panel::export_report(&report) {
            Ok(panel::ReportExport::Clipboard) => crate::i18n::text(
                "Skopiowano zanonimizowany raport diagnostyczny do schowka.",
                "Copied anonymized diagnostic report to clipboard.",
            )
            .to_string(),
            Ok(panel::ReportExport::SavedFile(path)) => tr_format!(
                "Zapisano raport diagnostyczny: {}",
                "Saved diagnostic report: {}",
                path.display()
            ),
            Err(e) => tr_format!(
                "Nie udało się wyeksportować raportu: {e}",
                "Failed to export diagnostic report: {e}"
            ),
        };
        ui.set_notice(msg.into());
    });
    let tray_slot: Arc<Mutex<Option<tray::Tray>>> = Arc::new(Mutex::new(None));
    let last_reported: Arc<Mutex<Option<lumalink::model::Look>>> = Arc::new(Mutex::new(None));
    let window_visible = Arc::new(AtomicBool::new(true));
    let quitting = Arc::new(AtomicBool::new(false));
    let is_budget = std::env::args_os().nth(1).as_deref() == Some("--budget".as_ref());
    let start_in_tray = std::env::args_os().any(|a| a == "--tray");

    let build_tray_state = {
        let shared = library.clone();
        move |status_line: String, sleep_active: bool| tray::TrayState {
            scenes: shared.lock().unwrap().scene_names(),
            status_line,
            sleep_active,
        }
    };

    let set_tray = {
        let tray_slot = tray_slot.clone();
        let window_visible = window_visible.clone();
        let quitting = quitting.clone();
        let weak = ui.as_weak();
        let shared = library.clone();
        let tx_tray = tx.downgrade();
        let build_tray_state = build_tray_state.clone();
        move |ui: &MainWindow, enable: bool| {
            let mut slot = tray_slot.lock().unwrap();
            if !enable {
                slot.take();
                ui.set_tray_active(false);
                return;
            }
            if slot.is_some() {
                ui.set_tray_active(true);
                return;
            }
            let weak_cb = weak.clone();
            let vis_cb = window_visible.clone();
            let quit_cb = quitting.clone();
            let shared_cb = shared.clone();
            let tx_cb = tx_tray.clone();
            let initial = build_tray_state(
                if ui.get_ready() {
                    crate::i18n::text("Połączono", "Connected").into()
                } else {
                    crate::i18n::text("Bezczynny", "Idle").into()
                },
                ui.get_sleep_active(),
            );
            match tray::Tray::start(initial, move |action| {
                let weak_cb = weak_cb.clone();
                let vis_cb = vis_cb.clone();
                let quit_cb = quit_cb.clone();
                let shared_cb = shared_cb.clone();
                let tx_cb = tx_cb.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    let Some(ui) = weak_cb.upgrade() else { return };
                    match action {
                        tray::TrayAction::ToggleWindow => {
                            if vis_cb.load(Ordering::Relaxed) {
                                if ui.hide().is_ok() {
                                    vis_cb.store(false, Ordering::Relaxed);
                                }
                            } else if ui.show().is_ok() {
                                vis_cb.store(true, Ordering::Relaxed);
                            }
                        }
                        tray::TrayAction::Power(on) => ui.invoke_power(on),
                        tray::TrayAction::Scene(name) => {
                            if let Ok(plays) =
                                shared_cb.lock().unwrap().prepare_scene_by_name(&name)
                                && let Some(tx) = tx_cb.upgrade()
                            {
                                let _ = tx.try_send(Request::Apply(plays));
                            }
                        }
                        tray::TrayAction::SleepOff => {
                            if let Some(tx) = tx_cb.upgrade() {
                                let _ = tx.try_send(Request::SetSleepTimer(None));
                            }
                        }
                        tray::TrayAction::Quit => {
                            quit_cb.store(true, Ordering::Relaxed);
                            let _ = ui.hide();
                            let _ = slint::quit_event_loop();
                        }
                    }
                });
            }) {
                Ok(t) => {
                    *slot = Some(t);
                    ui.set_tray_active(true);
                }
                Err(e) => {
                    ui.set_tray_active(false);
                    ui.set_notice(
                        tr_format!(
                            "Zasobnik systemowy niedostępny: {e}",
                            "System tray unavailable: {e}"
                        )
                        .into(),
                    );
                }
            }
        }
    };

    if !is_budget && (library.lock().unwrap().minimize_to_tray() || start_in_tray) {
        set_tray(ui, true);
        if start_in_tray && ui.get_tray_active() && ui.hide().is_ok() {
            window_visible.store(false, Ordering::Relaxed);
        }
    }

    {
        let shared = library.clone();
        let weak = ui.as_weak();
        let set_tray = set_tray.clone();
        ui.on_toggle_tray(move |enabled| {
            let ui = weak.unwrap();
            shared.lock().unwrap().set_minimize_to_tray(&ui, enabled);
            set_tray(&ui, enabled);
        });
    }
    {
        let shared = library.clone();
        let weak = ui.as_weak();
        let tray_slot = tray_slot.clone();
        let reported_slot = last_reported.clone();
        ui.on_change_language(move |index| {
            let ui = weak.unwrap();
            shared.lock().unwrap().apply_language(&ui, index);
            ui.set_reported_state(
                (*reported_slot.lock().unwrap())
                    .map(panel::describe_reported)
                    .unwrap_or_default()
                    .into(),
            );
            if let Some(t) = tray_slot.lock().unwrap().as_ref() {
                t.refresh_labels();
            }
        });
    }
    let schedule_notify = Arc::new(tokio::sync::Notify::new());
    library
        .lock()
        .unwrap()
        .set_schedule_notify(schedule_notify.clone());
    {
        let shared = library.clone();
        let weak = ui.as_weak();
        let set_tray = set_tray.clone();
        let tray_slot = tray_slot.clone();
        let tx_import = tx.downgrade();
        let schedule_notify = schedule_notify.clone();
        ui.on_import_config(move |path| {
            let ui = weak.unwrap();
            let imported = {
                let mut lib = shared.lock().unwrap();
                if lib.import_from_path(&ui, &path) {
                    Some((lib.minimize_to_tray(), lib.preferred_adapter()))
                } else {
                    None
                }
            };
            if let Some((want_tray, adapter)) = imported {
                set_tray(&ui, want_tray);
                if let Some(t) = tray_slot.lock().unwrap().as_ref() {
                    let scenes = shared.lock().unwrap().scene_names();
                    t.update_state(tray::TrayState {
                        scenes,
                        status_line: crate::i18n::text("Bezczynny", "Idle").into(),
                        sleep_active: ui.get_sleep_active(),
                    });
                    t.refresh_labels();
                }
                if let Some(tx) = tx_import.upgrade() {
                    let _ = tx.try_send(Request::SetAdapter(adapter));
                }
                schedule_notify.notify_one();
            }
        });
    }
    {
        let shared = library.clone();
        let weak = ui.as_weak();
        ui.on_toggle_autostart(move |enabled| {
            let ui = weak.unwrap();
            match autostart::set_enabled(enabled) {
                Ok(()) => shared.lock().unwrap().set_autostart(&ui, enabled),
                Err(e) => {
                    ui.set_autostart(!enabled);
                    ui.set_notice(
                        tr_format!(
                            "Nie udało się zmienić autostartu: {e}",
                            "Failed to update autostart: {e}"
                        )
                        .into(),
                    );
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let vis = window_visible.clone();
        ui.on_hide_to_tray(move || {
            let ui = weak.unwrap();
            if ui.get_tray_active() && ui.hide().is_ok() {
                vis.store(false, Ordering::Relaxed);
            }
        });
    }
    {
        let quit = quitting.clone();
        ui.on_close_requested(move || {
            quit.store(true, Ordering::Relaxed);
            let _ = slint::quit_event_loop();
        });
    }
    {
        let weak = ui.as_weak();
        let vis = window_visible.clone();
        let quit = quitting.clone();
        ui.window().on_close_requested(move || {
            if let Some(ui) = weak.upgrade()
                && !quit.load(Ordering::Relaxed)
                && ui.get_tray_active()
                && ui.get_minimize_to_tray()
            {
                vis.store(false, Ordering::Relaxed);
                return slint::CloseRequestResponse::HideWindow;
            }
            let _ = slint::quit_event_loop();
            slint::CloseRequestResponse::HideWindow
        });
    }

    let ipc_server = if is_budget || cfg!(test) {
        None
    } else {
        let lib_ipc = library.clone();
        let tx_ipc = tx.downgrade();
        let weak_ipc = ui.as_weak();
        let vis_ipc = window_visible.clone();
        let handler: ipc::Handler = Arc::new(move |req, reply| {
            handle_ipc_request(req, reply, &lib_ipc, &tx_ipc, &weak_ipc, &vis_ipc);
        });
        ipc::spawn_server(runtime.handle(), handler).ok()
    };

    let desktop_watcher = if is_budget || cfg!(test) {
        None
    } else {
        let lib_desk = library.clone();
        let tx_desk = tx.downgrade();
        let sched_desk = schedule_notify.clone();
        Some(desktop::Watcher::start(runtime.handle(), move |event| {
            if event == desktop::DesktopEvent::Resume {
                sched_desk.notify_one();
                return;
            }
            let action = {
                let lib = lib_desk.lock().unwrap();
                let (hooks, _, _) = lib.automation_snapshot();
                match event {
                    desktop::DesktopEvent::Lock => hooks.on_lock,
                    desktop::DesktopEvent::Unlock => hooks.on_unlock,
                    desktop::DesktopEvent::Suspend => hooks.on_suspend,
                    desktop::DesktopEvent::Resume => None,
                }
            };
            if let Some(act) = action
                && let Some(plays) = lib_desk.lock().unwrap().prepare_automation_action(act)
                && let Some(tx) = tx_desk.upgrade()
            {
                let _ = tx.try_send(Request::Apply(plays));
            }
        }))
    };

    let schedule_stop = if is_budget || cfg!(test) {
        None
    } else {
        let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel::<()>();
        let lib_sched = library.clone();
        let tx_sched = tx.downgrade();
        let notify = schedule_notify.clone();
        runtime.handle().spawn(async move {
            const MAX_SLEEP: std::time::Duration = std::time::Duration::from_secs(3600);
            loop {
                let next = {
                    let lib = lib_sched.lock().unwrap();
                    let (_, rules, location) = lib.automation_snapshot();
                    scheduler::next_event_system(&rules, location)
                };
                match next {
                    None => {
                        tokio::select! {
                            biased;
                            _ = &mut stop_rx => break,
                            _ = notify.notified() => continue,
                        }
                    }
                    Some(ev) => {
                        let chunk = ev.wait.min(MAX_SLEEP);
                        let is_final = ev.wait <= MAX_SLEEP;
                        tokio::select! {
                            biased;
                            _ = &mut stop_rx => break,
                            _ = notify.notified() => continue,
                            _ = tokio::time::sleep(chunk) => {
                                if !is_final {
                                    // Re-evaluate against host clock/timezone in case TZ changed.
                                    continue;
                                }
                                if let Some(plays) = lib_sched.lock().unwrap().prepare_automation_action(ev.action)
                                    && let Some(tx) = tx_sched.upgrade()
                                {
                                    let _ = tx.try_send(Request::Apply(plays));
                                }
                                // Avoid double-triggering within the same second.
                                tokio::select! {
                                    _ = &mut stop_rx => break,
                                    _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
                                }
                            }
                        }
                    }
                }
            }
        });
        Some(stop_tx)
    };

    {
        let weak = ui.as_weak();
        let reported_slot = last_reported.clone();
        ui.on_apply_reported_state(move || {
            let Some(ui) = weak.upgrade() else { return };
            if let Some(look) = *reported_slot.lock().unwrap() {
                panel::apply_reported(&ui, look);
            }
        });
    }
    let tray_updates = tray_slot.clone();
    let reported_updates = last_reported.clone();
    let worker = std::thread::Builder::new()
        .name("lumalink-ble".into())
        .spawn(move || {
            runtime.block_on(control::run(
                backend,
                rx,
                updates(handle, library, history, tray_updates, reported_updates),
            ));
        })
        .map_err(|e| slint::PlatformError::Other(e.to_string()))?;
    let result = if is_budget {
        slint::run_event_loop()
    } else {
        slint::run_event_loop_until_quit()
    };
    if let Some(tx) = schedule_stop {
        let _ = tx.send(());
    }
    drop(desktop_watcher);
    drop(ipc_server);
    tray_slot.lock().unwrap().take();
    drop(tx);
    worker.join().map_err(|_| {
        slint::PlatformError::Other(
            crate::i18n::text("Błąd wątku Bluetooth", "Bluetooth worker failed").into(),
        )
    })?;
    writer.finish()?;
    result
}

fn bind(ui: &MainWindow, tx: &mpsc::Sender<Request>, library: library::Shared) {
    library::bind_scenes(ui, tx, library.clone());
    let weak = ui.as_weak();
    let sender = tx.downgrade();
    let shared = library.clone();
    let send = move |request: Request| {
        let (Some(tx), Some(ui)) = (sender.upgrade(), weak.upgrade()) else {
            return;
        };
        let transition = !matches!(
            request,
            Request::Send(_)
                | Request::SetAdapter(_)
                | Request::SetSleepTimer(_)
                | Request::QueryState
        );
        let request = match request {
            Request::Send(command) if ui.get_multi() => {
                let ids = shared.lock().unwrap().selected_ids();
                if ids.is_empty() {
                    return;
                }
                Request::Fanout(ids, command)
            }
            other => other,
        };
        match tx.try_send(request) {
            Ok(()) if transition => {
                ui.invoke_cancel_live();
                ui.set_idle(false);
                ui.set_ready(false);
                ui.set_scanning(false);
                ui.set_closing(true);
                ui.set_busy_reset(false);
            }
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => ui.set_status(
                crate::i18n::text(
                    "Kolejka jest pełna. Spróbuj ponownie.",
                    "The queue is full. Try again.",
                )
                .into(),
            ),
            Err(_) => ui.set_status(
                crate::i18n::text(
                    "Wątek Bluetooth jest niedostępny.",
                    "Bluetooth worker unavailable.",
                )
                .into(),
            ),
        }
    };
    let f = send.clone();
    ui.on_search(move || f(Request::Scan));
    let f = send.clone();
    let manual = panel::bind(ui, send.clone());
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_select_profile(move |i| {
        shared
            .lock()
            .unwrap()
            .set_profile(&weak.unwrap(), i as usize)
    });
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_connect_device(move |i| {
        let ui = weak.unwrap();
        if ui.get_multi() {
            let targets = shared.lock().unwrap().targets();
            if !targets.is_empty() {
                f(Request::ConnectMany(targets));
            }
            return;
        }
        let lib = shared.lock().unwrap();
        if let Ok(i) = usize::try_from(i)
            && ui.get_devices().row_count() > i
        {
            if let Some(id) = lib.identity(i) {
                drop(lib);
                f(Request::Connect(i, id));
                return;
            }
            ui.set_status(
                crate::i18n::text(
                    "Profil nie pasuje do powiązania.",
                    "The profile does not match the binding.",
                )
                .into(),
            );
            return;
        }
        if let Some((target, binding)) = lib.saved_target(&ui) {
            drop(lib);
            f(Request::ConnectSaved(Box::new((target, binding))));
        }
    });
    let f = send.clone();
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_force_connect(move |i| {
        let Ok(i) = usize::try_from(i) else { return };
        if let Some(id) = shared.lock().unwrap().identity(i) {
            f(Request::ForceConnect(i, id));
        } else {
            weak.unwrap().set_status(
                crate::i18n::text(
                    "Profil nie pasuje do powiązania.",
                    "The profile does not match the binding.",
                )
                .into(),
            );
        }
    });
    let f = send.clone();
    ui.on_refresh_adapters(move || f(Request::RefreshAdapters));
    let f = send.clone();
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_change_adapter(move |index| {
        let ui = weak.unwrap();
        let next = shared.lock().unwrap().choose_adapter(&ui, index);
        f(Request::SetAdapter(next));
    });
    let f = send.clone();
    ui.on_set_sleep_timer(move |minutes| {
        if minutes <= 0 {
            f(Request::SetSleepTimer(None));
        } else {
            f(Request::SetSleepTimer(Some(minutes as u64 * 60)));
        }
    });
    let f = send.clone();
    ui.on_query_state(move || f(Request::QueryState));
    let f = send.clone();
    ui.on_stop(move || f(Request::Stop));
    let f = manual.clone();
    ui.on_power(move |on| f(Command::Power(on)));
    let f = manual.clone();
    let weak = ui.as_weak();
    let shared = library.clone();
    ui.on_send_rgb(move |r, g, b| {
        if let Ok(rgb) = Rgb::try_from([r, g, b]) {
            shared
                .lock()
                .unwrap()
                .remember_recent_color(&weak.unwrap(), rgb);
            f(Command::Mode(Mode::Rgb(rgb)))
        }
    });
    ui.on_brightness(move |value| {
        if let Ok(p) = Percent::try_from(value) {
            manual(Command::Brightness(p))
        }
    });
}

fn sync_history(ui: &MainWindow, history: &Mutex<std::collections::VecDeque<String>>) {
    if ui.get_page() == 1 {
        ui.set_history(
            history
                .lock()
                .unwrap()
                .iter()
                .map(String::as_str)
                .rev()
                .collect::<Vec<_>>()
                .join("\n")
                .into(),
        );
    } else if !ui.get_history().is_empty() {
        ui.set_history(slint::SharedString::default());
    }
}

// At most one pending event-loop callback, carrying the latest complete view.
fn updates(
    weak: slint::Weak<MainWindow>,
    library: library::Shared,
    history: Arc<Mutex<std::collections::VecDeque<String>>>,
    tray_slot: Arc<Mutex<Option<tray::Tray>>>,
    last_reported: Arc<Mutex<Option<lumalink::model::Look>>>,
) -> impl FnMut(View) {
    let pending = Arc::new(Mutex::new(None));
    move |view| {
        {
            let mut events = history.lock().unwrap();
            if events.len() == 256 {
                events.pop_front();
            }
            events.push_back(view.message.clone());
        }
        if pending.lock().unwrap().replace(view).is_some() {
            return;
        }
        let slot = pending.clone();
        let history = history.clone();
        let library = library.clone();
        let tray_slot = tray_slot.clone();
        let last_reported = last_reported.clone();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let view = slot.lock().unwrap().take().unwrap();
            *last_reported.lock().unwrap() = view.reported;
            ui.set_can_query_state(view.can_query_state);
            ui.set_reported_state(
                view.reported
                    .map(panel::describe_reported)
                    .unwrap_or_default()
                    .into(),
            );
            let scenes_list = {
                let mut lib = library.lock().unwrap();
                lib.scan(&ui, view.devices);
                lib.reports(&ui, view.reports);
                if let Some(adapters) = view.adapters {
                    lib.set_adapters(&ui, adapters);
                }
                lib.render_playback(&ui);
                lib.scene_names()
            };
            ui.set_idle(view.state == State::Idle);
            ui.set_scanning(view.state == State::Scanning);
            if view.state != State::Ready && !ui.get_scene_pending() {
                ui.invoke_cancel_live();
            }
            ui.set_ready(view.state == State::Ready);
            ui.set_closing(view.state == State::Closing);
            ui.set_busy_reset(view.busy_reset);
            ui.set_sleep_active(view.sleep_active);
            if let Some(t) = tray_slot.lock().unwrap().as_ref() {
                let status_line = match view.state {
                    State::Ready => crate::i18n::text("Połączono", "Connected"),
                    State::Connecting => crate::i18n::text("Łączenie…", "Connecting…"),
                    State::Scanning => crate::i18n::text("Skanowanie…", "Scanning…"),
                    State::Closing => crate::i18n::text("Rozłączanie…", "Disconnecting…"),
                    State::Idle => crate::i18n::text("Bezczynny", "Idle"),
                }
                .to_string();
                t.update_state(tray::TrayState {
                    scenes: scenes_list,
                    status_line,
                    sleep_active: view.sleep_active,
                });
            }
            ui.set_gatt_target(
                view.gatt_target
                    .map(lumalink::protocol::GattTarget::label)
                    .unwrap_or_default()
                    .into(),
            );
            ui.set_gatt_mode(
                match view.gatt_target.map(|t| t.mode) {
                    Some(lumalink::model::gatt::WriteMode::WithoutResponse) => "WithoutResponse",
                    Some(lumalink::model::gatt::WriteMode::WithResponse) => "WithResponse",
                    None => "",
                }
                .into(),
            );
            if ui.get_page() == 1 {
                sync_history(&ui, &history);
            }
            ui.set_status(view.message.into());
        });
    }
}

fn handle_ipc_request(
    req: ipc::IpcRequest,
    reply: tokio::sync::oneshot::Sender<ipc::IpcResponse>,
    library: &library::Shared,
    tx_weak: &mpsc::WeakSender<Request>,
    weak: &slint::Weak<MainWindow>,
    window_visible: &Arc<AtomicBool>,
) {
    use ipc::{IpcRequest, IpcResponse};
    use lumalink::model::{EffectKey, EffectKind, Look, Output, WhiteMix};

    let send_ctrl = |cmd: control::IpcCommand, reply: tokio::sync::oneshot::Sender<IpcResponse>| {
        let Some(tx) = tx_weak.upgrade() else {
            let _ = reply.send(IpcResponse::err("Bluetooth worker unavailable."));
            return;
        };
        if let Err(err) = tx.try_send(Request::Ipc(cmd, reply))
            && let Request::Ipc(_, reply) = match err {
                mpsc::error::TrySendError::Full(r) | mpsc::error::TrySendError::Closed(r) => r,
            }
        {
            let _ = reply.send(IpcResponse::err("Control queue full or closed."));
        }
    };

    match req {
        IpcRequest::Ping => {
            let _ = reply.send(IpcResponse::ok("pong", None));
        }
        IpcRequest::ShowWindow => {
            let weak_cb = weak.clone();
            let vis_cb = window_visible.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak_cb.upgrade() {
                    ui.window().set_minimized(false);
                    if ui.show().is_ok() {
                        vis_cb.store(true, Ordering::Relaxed);
                    }
                }
            });
            let _ = reply.send(IpcResponse::ok("Window shown.", None));
        }
        IpcRequest::Status => send_ctrl(control::IpcCommand::Status, reply),
        IpcRequest::Sleep { minutes } => {
            send_ctrl(control::IpcCommand::Sleep(minutes.map(|m| m * 60)), reply);
        }
        IpcRequest::QueryState => send_ctrl(control::IpcCommand::QueryState, reply),
        IpcRequest::Scene { name } => {
            let prepared = library.lock().unwrap().prepare_scene_by_name(&name);
            match prepared {
                Ok(plays) => send_ctrl(control::IpcCommand::Apply(plays), reply),
                Err(e) => {
                    let _ = reply.send(IpcResponse::err(e));
                }
            }
        }
        IpcRequest::Toggle { default_on, target } => {
            let resolved = library.lock().unwrap().resolve_ipc_targets(&target);
            match resolved {
                Ok(list) => {
                    let targets = list
                        .into_iter()
                        .map(|t| (t.id, t.target, t.binding))
                        .collect();
                    send_ctrl(
                        control::IpcCommand::Toggle {
                            targets,
                            default_on,
                        },
                        reply,
                    );
                }
                Err(e) => {
                    let _ = reply.send(IpcResponse::err(e));
                }
            }
        }
        IpcRequest::Power { on, target } => {
            dispatch_ipc_look(
                library,
                &target,
                |_| {
                    Ok(Look {
                        power: Some(on),
                        ..Default::default()
                    })
                },
                send_ctrl,
                reply,
            );
        }
        IpcRequest::Rgb {
            r,
            g,
            b,
            brightness,
            target,
        } => {
            let br = match brightness {
                Some(v) => match Percent::try_from(v) {
                    Ok(p) => Some(p),
                    Err(e) => {
                        let _ = reply.send(IpcResponse::err(e));
                        return;
                    }
                },
                None => None,
            };
            let look = Look {
                power: None,
                brightness: br,
                mode: Some(Mode::Rgb(Rgb {
                    red: r,
                    green: g,
                    blue: b,
                })),
            };
            dispatch_ipc_look(library, &target, |_| Ok(look), send_ctrl, reply);
        }
        IpcRequest::Brightness { level, target } => match Percent::try_from(level) {
            Ok(p) => {
                let look = Look {
                    brightness: Some(p),
                    ..Default::default()
                };
                dispatch_ipc_look(library, &target, |_| Ok(look), send_ctrl, reply);
            }
            Err(e) => {
                let _ = reply.send(IpcResponse::err(e));
            }
        },
        IpcRequest::White { level, target } => match Percent::try_from(level) {
            Ok(p) => {
                let look = Look {
                    mode: Some(Mode::White(p)),
                    ..Default::default()
                };
                dispatch_ipc_look(library, &target, |_| Ok(look), send_ctrl, reply);
            }
            Err(e) => {
                let _ = reply.send(IpcResponse::err(e));
            }
        },
        IpcRequest::Ct { warm, target } => match Percent::try_from(warm) {
            Ok(p) => {
                let look = Look {
                    mode: Some(Mode::Ct(WhiteMix { warm: p })),
                    ..Default::default()
                };
                dispatch_ipc_look(library, &target, |_| Ok(look), send_ctrl, reply);
            }
            Err(e) => {
                let _ = reply.send(IpcResponse::err(e));
            }
        },
        IpcRequest::Effect {
            id,
            speed,
            brightness,
            scene,
            target,
        } => {
            let sp = match speed {
                Some(v) => match Percent::try_from(v) {
                    Ok(p) => Some(p),
                    Err(e) => {
                        let _ = reply.send(IpcResponse::err(e));
                        return;
                    }
                },
                None => None,
            };
            dispatch_ipc_look(
                library,
                &target,
                |profile| {
                    let p = profile.ok_or_else(|| {
                        "Device profile unknown; scan the device first.".to_string()
                    })?;
                    let caps = p
                        .outputs
                        .get(&Output::Main)
                        .ok_or_else(|| "Device has no Main output.".to_string())?;
                    let catalog = caps
                        .effects
                        .ok_or_else(|| "Device does not support effects.".to_string())?;
                    let kind = if scene {
                        EffectKind::HardwareScene
                    } else {
                        EffectKind::Effect
                    };
                    let key = EffectKey {
                        driver: p.key.driver,
                        catalog,
                        kind,
                        id,
                    };
                    Ok(Look {
                        mode: Some(Mode::Effect {
                            key,
                            speed: sp,
                            brightness: brightness
                                .map(Percent::try_from)
                                .transpose()
                                .map_err(|e| format!("{e:?}"))?,
                        }),
                        ..Default::default()
                    })
                },
                send_ctrl,
                reply,
            );
        }
    }
}

fn dispatch_ipc_look(
    library: &library::Shared,
    target: &ipc::IpcTarget,
    make_look: impl Fn(Option<&lumalink::model::Profile>) -> Result<lumalink::model::Look, String>,
    send_ctrl: impl FnOnce(control::IpcCommand, tokio::sync::oneshot::Sender<ipc::IpcResponse>),
    reply: tokio::sync::oneshot::Sender<ipc::IpcResponse>,
) {
    let resolved = library.lock().unwrap().resolve_ipc_targets(target);
    let list = match resolved {
        Ok(list) => list,
        Err(e) => {
            let _ = reply.send(ipc::IpcResponse::err(e));
            return;
        }
    };
    let mut plays = Vec::with_capacity(list.len());
    for item in list {
        let look = match make_look(item.profile.as_ref()) {
            Ok(l) => l,
            Err(e) => {
                let _ = reply.send(ipc::IpcResponse::err(format!("{}: {e}", item.alias)));
                return;
            }
        };
        if let Some(p) = &item.profile
            && let Err(e) = p.validate(lumalink::model::Output::Main, &look)
        {
            let _ = reply.send(ipc::IpcResponse::err(format!(
                "Command incompatible with '{}' ({}): {e:?}.",
                item.alias,
                lumalink::protocol::driver_name(p.key.driver)
            )));
            return;
        }
        plays.push(scenes::Play::new(item.id, item.target, item.binding, look));
    }
    send_ctrl(control::IpcCommand::Apply(plays), reply);
}

#[cfg(test)]
mod control_tests;
#[cfg(test)]
#[path = "../tests/support/mock.rs"]
#[expect(
    dead_code,
    reason = "the UI owns the link, so its trace is checked externally"
)]
mod mock;

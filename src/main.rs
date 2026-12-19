// SPDX-License-Identifier: GPL-3.0-only

mod control;
use control::{Request, State, View};
use lumalink::model::{Command, Mode, Percent, Rgb};
use serde_json as _;
use slint::{ComponentHandle, Model};
use std::sync::{Arc, Mutex};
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

    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name(RENDERER.into())
        .select()?;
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
    ui.show()?;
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
    run_window(&ui, control::Bluetooth::default())
}

fn run_window(
    ui: &MainWindow,
    backend: impl control::Backend + Send + 'static,
) -> Result<(), slint::PlatformError> {
    let (tx, rx) = mpsc::channel(16);
    bind(ui, &tx);
    let handle = ui.as_weak();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| slint::PlatformError::Other(e.to_string()))?;
    let worker = std::thread::Builder::new()
        .name("lumalink-ble".into())
        .spawn(move || {
            runtime.block_on(control::run(backend, rx, updates(handle)));
        })
        .map_err(|e| slint::PlatformError::Other(e.to_string()))?;
    let result = slint::run_event_loop();
    drop(tx);
    worker
        .join()
        .map_err(|_| slint::PlatformError::Other("Błąd wątku Bluetooth".into()))?;
    result
}

fn bind(ui: &MainWindow, tx: &mpsc::Sender<Request>) {
    let weak = ui.as_weak();
    let sender = tx.downgrade();
    let send = move |request: Request| {
        let (Some(tx), Some(ui)) = (sender.upgrade(), weak.upgrade()) else {
            return;
        };
        let transition = !matches!(request, Request::Send(_));
        match tx.try_send(request) {
            Ok(()) if transition => {
                ui.set_idle(false);
                ui.set_ready(false);
                ui.set_scanning(false);
                ui.set_closing(true);
            }
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => {
                ui.set_status("Kolejka jest pełna. Spróbuj ponownie.".into())
            }
            Err(_) => ui.set_status("Wątek Bluetooth jest niedostępny.".into()),
        }
    };
    let f = send.clone();
    ui.on_search(move || f(Request::Scan));
    let f = send.clone();
    ui.on_connect_device(move |i| {
        if let Ok(i) = usize::try_from(i) {
            f(Request::Connect(i))
        }
    });
    let f = send.clone();
    ui.on_stop(move || f(Request::Stop));
    let f = send.clone();
    ui.on_power(move |on| f(Request::Send(Command::Power(on))));
    let f = send.clone();
    ui.on_send_rgb(move |r, g, b| {
        if let Ok(rgb) = Rgb::try_from([r, g, b]) {
            f(Request::Send(Command::Mode(Mode::Rgb(rgb))))
        }
    });
    ui.on_brightness(move |value| {
        if let Ok(p) = Percent::try_from(value) {
            send(Request::Send(Command::Brightness(p)))
        }
    });
}

// At most one pending event-loop callback, carrying the latest complete view.
fn updates(weak: slint::Weak<MainWindow>) -> impl FnMut(View) {
    let pending = Arc::new(Mutex::new(None));
    move |view| {
        if pending.lock().unwrap().replace(view).is_some() {
            return;
        }
        let slot = pending.clone();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let view = slot.lock().unwrap().take().unwrap();
            let current = ui.get_devices();
            if current
                .iter()
                .map(|s| s.to_string())
                .ne(view.devices.iter().cloned())
            {
                ui.set_devices(slint::ModelRc::from(
                    view.devices
                        .iter()
                        .map(|s| slint::SharedString::from(s.as_str()))
                        .collect::<Vec<_>>()
                        .as_slice(),
                ));
                ui.set_selection(0);
            }
            ui.set_idle(view.state == State::Idle);
            ui.set_scanning(view.state == State::Scanning);
            ui.set_ready(view.state == State::Ready);
            ui.set_closing(view.state == State::Closing);
            ui.set_status(view.message.into());
        });
    }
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

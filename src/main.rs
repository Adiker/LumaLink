// SPDX-License-Identifier: GPL-3.0-only

use slint::ComponentHandle;
use {btleplug as _, futures_util as _, serde as _, serde_json as _, tokio as _, uuid as _};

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
    ui.show()?;
    if std::env::args_os().nth(1).as_deref() == Some("--probe".as_ref()) {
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
    }
    slint::run_event_loop()
}

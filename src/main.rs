#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs::File;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui::{IconData, ViewportBuilder};
use keywright::config::paths::Paths;
use keywright::config::settings::{AppState, Settings, load_or_default};
use keywright::ui::app::App;

const MAX_LOG: u64 = 1_000_000;

/// Logs to a file in the data folder, which starts over when it gets large.
fn start_log(paths: &Paths) {
    let path = paths.log();
    let large = std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG);
    let file = File::options().create(true).write(true).append(!large).truncate(large).open(path);
    // `KEYWRIGHT_LOG=info` also records the start-up time.
    let info = std::env::var("KEYWRIGHT_LOG").is_ok_and(|v| v == "info");
    let level = if info { tracing::Level::INFO } else { tracing::Level::WARN };
    if let Ok(file) = file {
        tracing_subscriber::fmt()
            .with_writer(Mutex::new(file))
            .with_ansi(false)
            .with_max_level(level)
            .init();
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("{info}");
        default(info);
    }));
}

fn fail(message: &str) {
    tracing::error!("{message}");
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Keywright cannot start")
        .set_description(message)
        .show();
}

fn main() {
    let started = Instant::now();
    let paths = Paths::locate();
    if let Err(e) = paths.create() {
        return fail(&format!("The data folder {} cannot be created: {e}", paths.root.display()));
    }
    start_log(&paths);

    let (state, _) = load_or_default::<AppState>(&paths.app_state());
    // Vertical sync and the window mode are fixed when the window is created.
    let (settings, _) = load_or_default::<Settings>(&paths.settings(state.profile));
    let size = state.window.unwrap_or([1120.0, 760.0]).map(|v| v.clamp(480.0, 8000.0));
    let icon = IconData {
        rgba: include_bytes!("../assets/icons/keywright-64.rgba").to_vec(),
        width: 64,
        height: 64,
    };
    let mut options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Keywright")
            .with_app_id("keywright")
            .with_inner_size(size)
            .with_min_inner_size([480.0, 400.0])
            .with_fullscreen(settings.appearance.fullscreen)
            .with_icon(Arc::new(icon)),
        centered: true,
        persist_window: false,
        ..Default::default()
    };
    options.glow_options.vsync = settings.performance.vsync;

    let result = eframe::run_native(
        "Keywright",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, paths, state)?.timed(started)))),
    );
    if let Err(e) = result {
        fail(&format!(
            "The window could not be opened: {e}. Updating the graphics driver may help."
        ));
    }
}

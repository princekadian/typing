//! An eframe window with one label. Shows how much memory the window system and the graphics
//! driver need before Keywright adds anything: `installer/measure.ps1 empty_window.exe`.

use eframe::egui;

struct Empty;

impl eframe::App for Empty {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        ui.label("Empty");
    }
}

fn main() -> eframe::Result {
    eframe::run_native("Empty", Default::default(), Box::new(|_| Ok(Box::new(Empty))))
}

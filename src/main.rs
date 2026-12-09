#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod file_ops;
mod fs_worker;
mod icon_cache;
mod model;
mod platform;
mod preview;
mod ui;

use ui::app::RustyFilesApp;

fn main() -> Result<(), eframe::Error> {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RustyFiles — Windows 8.1 Edition")
            .with_inner_size([1240.0, 780.0])
            .with_min_inner_size([720.0, 480.0]),
        // Use OpenGL (`glow`) renderer for broad Windows 8.1 GPU & driver compatibility
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "RustyFiles Win8.1",
        native_options,
        Box::new(|cc| Ok(Box::new(RustyFilesApp::new(cc)))),
    )
}

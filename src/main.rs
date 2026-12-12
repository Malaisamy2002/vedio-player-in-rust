mod app;
mod backend;
mod history;
mod net;
mod panels;
mod playlist;
mod settings;
mod share;
mod theme;
#[cfg(feature = "vlc")]
mod vlc;

use std::path::PathBuf;

fn main() -> eframe::Result {
    let args: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 650.0])
            .with_min_inner_size([320.0, 200.0])
            .with_title("REX-rs")
            .with_drag_and_drop(true),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native("REX-rs", opts, Box::new(|cc| Ok(Box::new(app::App::new(cc, args)))))
}

// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// First, so that `tr!` can be used by every module below.
#[macro_use]
mod i18n;
mod app;
mod canvas;
mod dialogs;
mod doc;
mod io;
mod ops;
mod panels;
mod psd_text;
mod recovery;
mod text;
mod theme;
mod update;
mod widgets;

fn main() -> eframe::Result {
    // Files passed on the command line (e.g. "Open with TexFlow") open as tabs.
    let files: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("TexFlow")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([900.0, 560.0])
            .with_drag_and_drop(true)
            // TexFlow draws its own title bar (menu + window buttons).
            .with_decorations(false)
            .with_transparent(false),
        ..Default::default()
    };
    eframe::run_native("TexFlow", options, Box::new(|cc| Ok(Box::new(app::TexFlowApp::new(cc, files)))))
}

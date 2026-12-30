// The release build is a window only. The debug build keeps a console for error messages.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod clock;
mod github;
mod model;
mod naming;
mod obsidian;
mod ops;
mod query;
mod repos;
mod scan;
mod settings;
mod store;
#[cfg(test)]
mod testing;
mod ui;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SemManager")
            .with_app_id("SemManager")
            .with_inner_size([1360.0, 820.0])
            .with_min_inner_size([860.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "SemManager",
        options,
        Box::new(|cc| {
            ui::style(&cc.egui_ctx);
            Ok(Box::new(app::App::new(&cc.egui_ctx)))
        }),
    )
}

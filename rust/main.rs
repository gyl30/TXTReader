#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod appearance;
use txtreader_core::{book, history};
mod reader;
mod viewport;

use eframe::egui;

use txtreader_core::toolbar;

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let _ = std::thread::Builder::new()
        .name("reader-fonts".into())
        .spawn(appearance::preload_fonts);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(txtreader_core::APPLICATION_TITLE)
            .with_decorations(false)
            .with_inner_size([toolbar::DEFAULT_WIDTH as f32, 768.0])
            .with_min_inner_size([toolbar::MIN_WIDTH as f32, toolbar::MIN_HEIGHT as f32]),
        ..Default::default()
    };
    eframe::run_native(
        "TXTReader",
        options,
        Box::new(move |cc| {
            appearance::setup(&cc.egui_ctx);
            Ok(Box::new(app::App::new(&cc.egui_ctx, path)))
        }),
    )
}

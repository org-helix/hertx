#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // no console window on Windows release builds

mod app;
mod audio;
mod history;
mod i18n;
mod io;
mod model;
mod render;
mod samples;
mod theme;
mod titlebar;
mod ui;

fn main() -> eframe::Result {
    // `hertx beat.hertx` opens that project.
    let open = std::env::args_os().nth(1).map(std::path::PathBuf::from);

    let options = eframe::NativeOptions {
        viewport: titlebar::viewport(eframe::egui::ViewportBuilder::default())
            .with_title("hertx")
            .with_app_id("hertx")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([900.0, 600.0])
            .with_drag_and_drop(true)
            .with_icon(std::sync::Arc::new(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/hertx.png"))
                    .expect("bundled icon is a valid PNG"),
            )),
        ..Default::default()
    };
    eframe::run_native(
        "hertx",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc, open)))),
    )
}

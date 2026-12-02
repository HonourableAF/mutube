mod app;
mod dsp;
mod fonts;
mod fuzzy;
mod groups;
mod ipc;
mod library;
mod lyrics;
mod media;
mod discord;
mod pcm;
mod player;
mod scrobble;
mod thumbs;
mod theme;
mod ui;
mod viz;
mod viz2;
mod youtube;
mod ytapi;

use eframe::egui;

fn main() -> eframe::Result {
    // `mutube --next`, `mutube --status ...` etc. talk to an already running player and exit
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(ipc::run_cli(&args, &ipc::runtime_dir()));
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Mutube")
            .with_app_id("mutube")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([1100.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native("Mutube", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

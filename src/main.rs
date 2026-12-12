mod app;
mod clip;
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

    // Under Hyprland (and other tiling compositors) the window manager owns the frame: no client-side title bar.
    let tiling_wm = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some();
    // A tiled half-screen window can be narrower than the default minimum; `MUTUBE_MIN_SIZE=900x560` lowers it.
    let min_size = std::env::var("MUTUBE_MIN_SIZE").ok().and_then(|v| parse_size(&v)).unwrap_or([1100.0, 640.0]);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Mutube")
        .with_app_id("mutube")
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size(min_size);
    if tiling_wm {
        viewport = viewport.with_decorations(false);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Mutube", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

/// `"900x560"` -> `[900.0, 560.0]`; anything smaller than 480x320 is ignored.
fn parse_size(v: &str) -> Option<[f32; 2]> {
    let (w, h) = v.trim().split_once(['x', 'X'])?;
    let (w, h): (f32, f32) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    (w >= 480.0 && h >= 320.0).then_some([w, h])
}

#[cfg(test)]
mod tests {
    use super::parse_size;

    #[test]
    fn parses_min_size_overrides() {
        assert_eq!(parse_size("900x560"), Some([900.0, 560.0]));
        assert_eq!(parse_size(" 800 X 500 "), Some([800.0, 500.0]));
        assert_eq!(parse_size("100x100"), None);
        assert_eq!(parse_size("wide"), None);
    }
}

/// `MUTUBE_DEBUG=1 mutube` prints what the media-key / MPRIS / hidden-window paths are doing to stderr.
pub fn debug_log(msg: impl FnOnce() -> String) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("MUTUBE_DEBUG").is_some()) {
        eprintln!("[mutube] {}", msg());
    }
}

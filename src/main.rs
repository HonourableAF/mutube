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
mod util;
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

    // Tiling compositors own the window frame (a title bar would just waste space); every other desktop gets a normal
    // one: a server-side frame where the compositor draws it (KDE, Xfce, ...), otherwise winit draws one (GNOME).
    // A tiled half-screen window can be narrower than the default minimum; `MUTUBE_MIN_SIZE=900x560` lowers it.
    let min_size = std::env::var("MUTUBE_MIN_SIZE").ok().and_then(|v| parse_size(&v)).unwrap_or([1100.0, 640.0]);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Mutube")
        .with_app_id("mutube")
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size(min_size);
    if tiling_wm() {
        viewport = viewport.with_decorations(false);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Mutube", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

/// Is this a tiling window manager / compositor (Hyprland, sway, niri, i3, ...)? `MUTUBE_DECORATIONS=1` forces a
/// title bar, `MUTUBE_DECORATIONS=0` removes it.
fn tiling_wm() -> bool {
    if let Ok(v) = std::env::var("MUTUBE_DECORATIONS") {
        return matches!(v.trim().to_lowercase().as_str(), "0" | "off" | "false" | "no");
    }
    if ["HYPRLAND_INSTANCE_SIGNATURE", "SWAYSOCK", "NIRI_SOCKET", "I3SOCK"].iter().any(|v| std::env::var_os(v).is_some()) {
        return true;
    }
    let desktop = format!("{} {}", std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(), std::env::var("DESKTOP_SESSION").unwrap_or_default()).to_lowercase();
    const TILING: [&str; 14] = ["hyprland", "sway", "niri", "river", "i3", "bspwm", "dwm", "qtile", "awesome", "herbstluftwm", "leftwm", "xmonad", "mango", "scroll"];
    desktop.split(|c: char| !c.is_alphanumeric()).any(|w| TILING.contains(&w))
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

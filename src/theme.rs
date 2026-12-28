//! Theme engine: presets, accents, and fully custom colours / border / shadow.

use eframe::egui::{
    self, style::ScrollStyle, Color32, CornerRadius, FontFamily, FontId, Stroke,
    TextStyle,
};
use eframe::epaint::Shadow;
use serde::{Deserialize, Serialize};

pub type Rgb = [u8; 3];

pub const fn hex(h: u32) -> Rgb {
    [(h >> 16) as u8, (h >> 8) as u8, h as u8]
}
pub fn col(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}
pub fn luma(c: Rgb) -> f32 {
    (0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32) / 255.0
}
/// Black or white, whichever reads best on top of `c`.
pub fn on_color(c: Rgb) -> Color32 {
    if luma(c) > 0.55 {
        Color32::from_rgb(12, 12, 14)
    } else {
        Color32::from_rgb(250, 250, 250)
    }
}
pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

pub struct Preset {
    pub name: &'static str,
    pub bg: u32,
    pub surface: u32,
    pub surface2: u32,
    pub text: u32,
    pub muted: u32,
    pub border: u32,
}

macro_rules! p {
    ($n:expr, $bg:expr, $s:expr, $s2:expr, $t:expr, $m:expr, $b:expr) => {
        Preset { name: $n, bg: $bg, surface: $s, surface2: $s2, text: $t, muted: $m, border: $b }
    };
}

pub const PRESETS: &[Preset] = &[
    // the electric-blue terminal look: near-black navy, a slightly lighter panel, a steel-blue border
    p!("TUI Electric",     0x070D16, 0x0B1420, 0x0B2038, 0xD7EAFF, 0x7798B8, 0x294766),
    // the classic 90s player: black displays, bright-green text, steel chrome, selection blue
    p!("Winamp Classic",   0x000000, 0x161922, 0x0000C6, 0x00F000, 0x00A000, 0x5C6378),
    p!("Mutube Night",     0x0B0D12, 0x12151C, 0x1B1F29, 0xE8EAF0, 0x6F7689, 0x232836),
    p!("Ink",              0x0A0A0A, 0x111111, 0x1A1A1A, 0xEDEDED, 0x777777, 0x262626),
    p!("Sakura Night",     0x14101A, 0x1B1522, 0x251D2E, 0xF1E9F5, 0x8C7E99, 0x30263B),
    p!("Nord",             0x2E3440, 0x3B4252, 0x434C5E, 0xECEFF4, 0x9AA5B8, 0xD8DEE9),
    p!("Gruvbox Dark",     0x282828, 0x3C3836, 0x504945, 0xEBDBB2, 0xA89984, 0xEBDBB2),
    p!("Catppuccin Mocha", 0x1E1E2E, 0x313244, 0x45475A, 0xCDD6F4, 0x9399B2, 0xCDD6F4),
    p!("Dracula",          0x282A36, 0x343746, 0x44475A, 0xF8F8F2, 0x9AA0C0, 0xF8F8F2),
    p!("Tokyo Night",      0x1A1B26, 0x24283B, 0x2F334D, 0xC0CAF5, 0x7A84B8, 0xC0CAF5),
    p!("Rose Pine",        0x191724, 0x1F1D2E, 0x26233A, 0xE0DEF4, 0x908CAA, 0xE0DEF4),
    p!("Everforest",       0x2D353B, 0x343F44, 0x3D484D, 0xD3C6AA, 0x859289, 0xD3C6AA),
    p!("Solarized Dark",   0x002B36, 0x073642, 0x0F4552, 0xEEE8D5, 0x93A1A1, 0x93A1A1),
    p!("Brutal Dark",      0x121212, 0x1C1C1C, 0x2A2A2A, 0xFFFFFF, 0x9A9A9A, 0xFFFFFF),
    p!("OLED Black",       0x000000, 0x0D0D0D, 0x1A1A1A, 0xFFFFFF, 0x8A8A8A, 0xFFFFFF),
    p!("Brutal Light",     0xFFF4D6, 0xFFFFFF, 0xFFE9A8, 0x111111, 0x5A5A5A, 0x000000),
    p!("Paper",            0xF4F1EA, 0xFBFAF7, 0xE7E2D6, 0x24211C, 0x6B665C, 0x1A1814),
    p!("Catppuccin Latte", 0xEFF1F5, 0xFFFFFF, 0xDCE0E8, 0x4C4F69, 0x6C6F85, 0x4C4F69),
    p!("Gruvbox Light",    0xFBF1C7, 0xF9F5D7, 0xEBDBB2, 0x3C3836, 0x7C6F64, 0x282828),
];

pub const ACCENTS: &[(&str, Rgb)] = &[
    ("Electric", hex(0x36A9FF)),
    ("LED Green", hex(0x00E000)),
    ("LED Amber", hex(0xFFB000)),
    ("LED Cyan", hex(0x00E0FF)),
    ("Frost",   hex(0x88C0D0)),
    ("Pink",    hex(0xFF5C8A)),
    ("Orange",  hex(0xFF9F43)),
    ("Yellow",  hex(0xFFD93D)),
    ("Lime",    hex(0xA3E635)),
    ("Green",   hex(0x4ADE80)),
    ("Aqua",    hex(0x22D3EE)),
    ("Blue",    hex(0x60A5FA)),
    ("Violet",  hex(0xA78BFA)),
    ("Red",     hex(0xF87171)),
];

/// The four layered colours of a preset, with the depth relationship enforced:
/// background (darkest) < surface (sidebar, panels) < surface 2 (hover / selected) with a quiet border.
pub struct Layers {
    pub bg: Rgb,
    pub surface: Rgb,
    pub surface2: Rgb,
    pub border: Rgb,
}

pub fn layers(p: &Preset) -> Layers {
    let (mut bg, surface, surface2) = (hex(p.bg), hex(p.surface), hex(p.surface2));
    // dark themes whose background sits close to their surfaces (Nord, Gruvbox, Everforest ...) get a deeper
    // background so the panels read as one step lighter; near-black themes are left alone
    if luma(bg) < 0.5 && luma(bg) > 0.08 {
        bg = mix(bg, [0, 0, 0], 0.22);
    }
    // quiet hairline by default; the "Brutal" presets and OLED keep their loud borders
    let border = if p.name.starts_with("Brutal") || p.name == "OLED Black" || p.name == "TUI Electric" || p.name == "Winamp Classic" { hex(p.border) } else { mix(surface2, hex(p.muted), 0.28) };
    Layers { bg, surface, surface2, border }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub preset: String,
    pub bg: Rgb,
    pub surface: Rgb,
    pub surface2: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub border: Rgb,
    pub accent: Rgb,
    /// Border thickness in px.
    pub border_w: f32,
    /// Hard (zero-blur) shadow offset in px.
    pub shadow: f32,
    pub font_scale: f32,
    pub mono_ui: bool,
    /// Pull the accent colour from the current artwork / thumbnail.
    pub art_accent: bool,
    pub show_viz: bool,
    /// 0 = spectrum, 1 = bars, 2 = mirror, 3 = LED, 4 = glow, 5 = circle, 6 = waveform
    pub viz_style: u8,
    /// Frosted-glass panels over a blurred copy of the cover (0 = solid, 1 = most transparent).
    pub glass: f32,
    /// Blurred cover art behind the whole window.
    pub backdrop: bool,
    /// Animations (tab transitions, hover lifts, smooth accent changes).
    pub motion: bool,
    /// Cover / transport buttons pulse with the beat.
    pub beat_ui: bool,
    /// Terminal (TUI) styling: labelled panel borders, neon glow on hover and selection, chamfered menu rows.
    pub tui: bool,
    /// Glow strength for the TUI styling (0 = none, 2 = strong).
    pub glow: f32,
    /// The classic-player look: selection-blue rows, plain dark buttons, compact page headings.
    pub wa: bool,
}

impl Default for Theme {
    fn default() -> Self {
        let mut t = Theme {
            preset: String::new(),
            bg: [0; 3],
            surface: [0; 3],
            surface2: [0; 3],
            text: [0; 3],
            muted: [0; 3],
            border: [0; 3],
            accent: ACCENTS[0].1,
            border_w: 1.0,
            shadow: 0.0,
            font_scale: 1.0,
            mono_ui: true,
            art_accent: false,
            show_viz: true,
            viz_style: 0,
            glass: 0.6,
            backdrop: false,
            motion: true,
            beat_ui: true,
            tui: true,
            glow: 1.0,
            wa: false,
        };
        let base = PRESETS.iter().find(|p| p.name == "TUI Electric").unwrap_or(&PRESETS[0]);
        t.set_preset(base);
        t
    }
}

impl Theme {
    pub fn set_preset(&mut self, p: &Preset) {
        self.preset = p.name.to_string();
        let l = layers(p);
        self.bg = l.bg;
        self.surface = l.surface;
        self.surface2 = l.surface2;
        self.text = hex(p.text);
        self.muted = hex(p.muted);
        self.border = l.border;
    }
    /// The look Mutube started with: Mutube Night, violet accent, cover-coloured accents, blurred backdrop.
    pub fn original_from(old: &Theme) -> Theme {
        let mut t = Theme { show_viz: old.show_viz, viz_style: old.viz_style, motion: old.motion, font_scale: old.font_scale, beat_ui: old.beat_ui, tui: false, wa: false, art_accent: true, backdrop: true, mono_ui: false, ..Theme::default() };
        if let Some(p) = PRESETS.iter().find(|p| p.name == "Mutube Night") {
            t.set_preset(p);
        }
        if let Some(a) = ACCENTS.iter().find(|a| a.0 == "Violet") {
            t.accent = a.1;
        }
        t
    }

    /// The electric-blue terminal look (the default theme), keeping the visualiser / motion / font-size choices.
    pub fn terminal_from(old: &Theme) -> Theme {
        Theme { show_viz: old.show_viz, viz_style: old.viz_style, motion: old.motion, font_scale: old.font_scale, beat_ui: old.beat_ui, ..Theme::default() }
    }

    /// The classic player theme: keeps the visualiser / motion / font-size choices of `old`, LED-green accent.
    pub fn winamp_from(old: &Theme) -> Theme {
        let mut t = Theme { show_viz: old.show_viz, viz_style: old.viz_style, motion: old.motion, font_scale: old.font_scale, tui: false, beat_ui: false, wa: true, ..Theme::default() };
        if let Some(p) = PRESETS.iter().find(|p| p.name == "Winamp Classic") {
            t.set_preset(p);
        }
        if let Some(a) = ACCENTS.iter().find(|a| a.0 == "LED Green") {
            t.accent = a.1;
        }
        t
    }

    /// Glow strength actually used: 0 unless the TUI styling is on.
    pub fn glow_a(&self) -> f32 {
        if self.tui {
            self.glow.clamp(0.0, 2.0)
        } else {
            0.0
        }
    }
    pub fn dark(&self) -> bool {
        luma(self.bg) < 0.5
    }
    pub fn cr(&self) -> CornerRadius {
        CornerRadius::ZERO // sharp. always. no setting can change that.
    }
    fn sh(&self, color: Color32) -> Shadow {
        let o = self.shadow.round().clamp(0.0, 20.0) as i8;
        Shadow { offset: [o, o], blur: 0, spread: 0, color }
    }
    pub fn stroke(&self) -> Stroke {
        Stroke::new(self.border_w, col(self.border))
    }
}

/// Push the theme (with the effective accent) into egui.
pub fn apply(ctx: &egui::Context, th: &Theme, accent: Rgb) {
    let mut v = if th.dark() { egui::Visuals::dark() } else { egui::Visuals::light() };
    let acc = col(accent);
    let on_acc = on_color(accent);
    let border = col(th.border);
    let bw = th.border_w;
    let cr = th.cr();

    v.panel_fill = col(th.bg);
    v.window_fill = col(th.surface);
    v.extreme_bg_color = col(th.surface);
    v.faint_bg_color = col(th.surface);
    v.code_bg_color = col(th.surface2);
    v.window_stroke = Stroke::new(bw, border);
    v.window_corner_radius = cr;
    v.menu_corner_radius = cr;
    v.window_shadow = th.sh(border);
    v.popup_shadow = th.sh(border);
    v.override_text_color = Some(col(th.text));
    v.hyperlink_color = acc;
    v.selection.bg_fill = acc;
    v.slider_trailing_fill = true; // the played part of a slider shows in the accent, so sliders read as sliders
    v.selection.stroke = Stroke::new(1.0, on_acc);
    v.striped = false;
    v.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.45 };

    let thin = Stroke::new((bw * 0.5).max(if bw > 0.0 { 1.0 } else { 0.0 }), border);
    let full = Stroke::new(bw, border);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = col(th.surface);
    w.noninteractive.weak_bg_fill = col(th.surface);
    w.noninteractive.bg_stroke = thin;
    w.noninteractive.fg_stroke = Stroke::new(1.0, col(th.text));
    w.noninteractive.corner_radius = cr;

    w.inactive.bg_fill = col(th.surface2);
    w.inactive.weak_bg_fill = col(th.surface2);
    w.inactive.bg_stroke = full;
    w.inactive.fg_stroke = Stroke::new(1.0, col(th.text));
    w.inactive.corner_radius = cr;

    // hover: a faint accent tint with an accent hairline (the full fill is kept for the pressed state)
    let tint = col(mix(th.surface2, accent, 0.16));
    w.hovered.bg_fill = tint;
    w.hovered.weak_bg_fill = tint;
    w.hovered.bg_stroke = Stroke::new(bw.max(1.0), acc);
    w.hovered.fg_stroke = Stroke::new(1.5, col(th.text));
    w.hovered.corner_radius = cr;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = acc;
    w.active.weak_bg_fill = acc;
    w.active.bg_stroke = full;
    w.active.fg_stroke = Stroke::new(2.0, on_acc);
    w.active.corner_radius = cr;
    w.active.expansion = 0.0;

    w.open.bg_fill = col(th.surface2);
    w.open.weak_bg_fill = col(th.surface2);
    w.open.bg_stroke = full;
    w.open.corner_radius = cr;

    if th.wa {
        // classic player buttons: a dark face with a steel edge and a green label; hover / pressed = selection blue
        let face = egui::Color32::from_rgb(0x1c, 0x1f, 0x29);
        let blue = egui::Color32::from_rgb(0x00, 0x00, 0xc6);
        w.inactive.bg_fill = face;
        w.inactive.weak_bg_fill = face;
        w.hovered.bg_fill = blue;
        w.hovered.weak_bg_fill = blue;
        w.hovered.bg_stroke = Stroke::new(1.0, col(th.border));
        w.hovered.fg_stroke = Stroke::new(1.5, egui::Color32::WHITE);
        w.active.bg_fill = blue;
        w.active.weak_bg_fill = blue;
        w.active.fg_stroke = Stroke::new(2.0, egui::Color32::WHITE);
    }

    let mut style = (*ctx.global_style()).clone();
    style.visuals = v;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.interact_size.y = 28.0;
    style.spacing.scroll = ScrollStyle::solid();
    style.spacing.scroll.bar_width = 6.0;

    let s = th.font_scale.clamp(0.7, 1.8);
    let fam = if th.mono_ui { FontFamily::Monospace } else { FontFamily::Proportional };
    style.text_styles.insert(TextStyle::Heading, FontId::new(22.0 * s, fam.clone()));
    style.text_styles.insert(TextStyle::Body, FontId::new(14.5 * s, fam.clone()));
    style.text_styles.insert(TextStyle::Button, FontId::new(14.0 * s, fam.clone()));
    style.text_styles.insert(TextStyle::Small, FontId::new(11.5 * s, fam));
    style.text_styles.insert(TextStyle::Monospace, FontId::new(13.5 * s, FontFamily::Monospace));
    ctx.set_global_style(style);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_the_electric_terminal_look() {
        let t = Theme::default();
        assert_eq!(t.preset, "TUI Electric");
        assert!(t.tui && t.mono_ui && !t.art_accent);
        assert_eq!(t.accent, ACCENTS[0].1);
        assert_eq!(t.border, hex(0x294766)); // the stylesheet's steel-blue border, not a derived one
        assert!(t.glow_a() > 0.0);
        let mut plain = t.clone();
        plain.tui = false;
        assert_eq!(plain.glow_a(), 0.0);
    }

    #[test]
    fn classic_player_theme_is_black_displays_and_green_led() {
        let t = Theme::winamp_from(&Theme::default());
        assert_eq!(t.preset, "Winamp Classic");
        assert!(t.wa && !t.tui && t.mono_ui);
        assert_eq!(t.accent, hex(0x00E000));
        assert_eq!(t.bg, hex(0x000000));
        assert_eq!(t.border, hex(0x5C6378));
        assert_eq!(t.glow_a(), 0.0); // no neon in the classic look
    }
}

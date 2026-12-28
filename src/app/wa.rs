//! The classic 90s player look: a main window (LED time, scrolling title, spectrum, seek / volume, transport), an
//! equaliser, a playlist editor and a media-library window, in bevelled steel chrome with striped title bars.
//!
//! Everything is drawn by hand at an integer pixel scale (positions below are in classic 1x pixels, `Win::r`
//! scales them), so it stays crisp. The pages inside the library window are the normal Mutube pages.

use super::*;
use eframe::egui::{Painter, Pos2, Rect, Shape};

// ───────────────────────── chrome palette ─────────────────────────
const HI: Color32 = Color32::from_rgb(0x9a, 0xa1, 0xb8); // bevel highlight
const LO: Color32 = Color32::from_rgb(0x08, 0x0a, 0x10); // bevel shadow
const FACE_TOP: Color32 = Color32::from_rgb(0x4d, 0x52, 0x66);
const FACE_BOT: Color32 = Color32::from_rgb(0x30, 0x34, 0x44);
const LED_BG: Color32 = Color32::BLACK;
const TITLE_A: Color32 = Color32::from_rgb(0x2a, 0x3c, 0x6c);
const TITLE_B: Color32 = Color32::from_rgb(0x12, 0x1c, 0x3a);
const TITLE_TXT: Color32 = Color32::from_rgb(0xc4, 0xd0, 0xee);
const SEL_BLUE: Color32 = Color32::from_rgb(0x00, 0x00, 0xc6);
const LBL: Color32 = Color32::from_rgb(0xa8, 0xae, 0xc2); // labels and icons on the chrome

/// A window placed on screen: `o` is its top-left corner, `s` the pixel scale. Positions are classic 1x pixels.
#[derive(Clone, Copy)]
struct Win {
    o: Pos2,
    s: f32,
}

impl Win {
    fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.o + vec2(x, y) * self.s, vec2(w, h) * self.s)
    }
    /// One classic pixel, at least one real pixel.
    fn px(&self) -> f32 {
        self.s.round().max(1.0)
    }
}

/// Text size for the tiny classic labels at a given scale.
fn fnt(s: f32) -> f32 {
    7.0 + 2.0 * s
}

fn fill(p: &Painter, r: Rect, c: Color32) {
    p.rect_filled(r, CornerRadius::ZERO, c);
}

/// A 1-pixel-style bevel: light on the top and left, dark on the bottom and right (swapped when sunken).
fn bevel(p: &Painter, r: Rect, raised: bool, t: f32) {
    let (a, b) = if raised { (HI, LO) } else { (LO, HI) };
    fill(p, Rect::from_min_size(r.min, vec2(r.width(), t)), a);
    fill(p, Rect::from_min_size(r.min, vec2(t, r.height())), a);
    fill(p, Rect::from_min_size(egui::pos2(r.left(), r.bottom() - t), vec2(r.width(), t)), b);
    fill(p, Rect::from_min_size(egui::pos2(r.right() - t, r.top()), vec2(t, r.height())), b);
}

/// The striped title bar with its centred title and the little window buttons: returns which of
/// [minimise, roll-up, close] were clicked (a double click on the bar counts as roll-up).
fn title_bar(ui: &egui::Ui, p: &Painter, w: Win, width: f32, title: &str, key: &str, btns: [bool; 3]) -> [bool; 3] {
    let r = w.r(0.0, 0.0, width, 14.0);
    let t = w.px();
    ui::grad_rect(p, r, TITLE_A, TITLE_B);
    let mut y = r.top() + t;
    while y + t <= r.bottom() {
        fill(p, Rect::from_min_size(egui::pos2(r.left() + 3.0 * t, y), vec2(r.width() - 6.0 * t, t)), Color32::from_rgba_unmultiplied(0x6a, 0x84, 0xc4, 70));
        y += 2.0 * t;
    }
    // the title sits on a patch that hides the stripes behind it
    let font = FontId::monospace(fnt(w.s) - 1.0);
    let g = p.layout_no_wrap(title.to_string(), font.clone(), TITLE_TXT);
    let patch = Rect::from_center_size(r.center(), vec2(g.size().x + 12.0 * t, r.height() - 2.0 * t));
    ui::grad_rect(p, patch, TITLE_A, TITLE_B);
    p.text(r.center(), Align2::CENTER_CENTER, title, font, TITLE_TXT);

    let mut out = [false; 3];
    for k in 0..3usize {
        if !btns[k] {
            continue;
        }
        let br = w.r(width - 31.0 + 10.0 * k as f32, 3.0, 9.0, 9.0);
        let resp = ui.interact(br, egui::Id::unique(("wa_tb", key, k)), Sense::click());
        let down = resp.is_pointer_button_down_on();
        ui::grad_rect(p, br, if down { FACE_BOT } else { FACE_TOP }, if down { FACE_TOP } else { FACE_BOT });
        bevel(p, br, !down, t);
        let c = br.center();
        match k {
            0 => fill(p, Rect::from_center_size(egui::pos2(c.x, c.y + 2.0 * t), vec2(5.0 * t, t)), LBL),
            1 => { p.rect_stroke(Rect::from_center_size(c, vec2(5.0 * t, 3.0 * t)), CornerRadius::ZERO, Stroke::new(t, LBL), StrokeKind::Inside); }
            _ => {
                p.line_segment([c + vec2(-2.0 * t, -2.0 * t), c + vec2(2.0 * t, 2.0 * t)], Stroke::new(t, LBL));
                p.line_segment([c + vec2(2.0 * t, -2.0 * t), c + vec2(-2.0 * t, 2.0 * t)], Stroke::new(t, LBL));
            }
        }
        out[k] = resp.clicked();
    }
    let bar = ui.interact(Rect::from_min_max(r.min, egui::pos2(r.right() - 34.0 * w.s, r.bottom())), egui::Id::unique(("wa_tbar", key)), Sense::click());
    if btns[1] && bar.double_clicked() {
        out[1] = true;
    }
    out
}

/// A chrome toggle / action button with a small label; `lit` shows it pressed in with a glowing label.
fn text_btn(ui: &egui::Ui, p: &Painter, w: Win, key: &str, r: Rect, label: &str, lit: bool, led: Color32) -> egui::Response {
    let t = w.px();
    let resp = ui.interact(r, egui::Id::unique(("wa_btn", key)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let down = resp.is_pointer_button_down_on() || lit;
    ui::grad_rect(p, r, if down { FACE_BOT } else { FACE_TOP }, if down { FACE_TOP } else { FACE_BOT });
    bevel(p, r, !down, t);
    let nudge = if down { vec2(t, t) * 0.5 } else { vec2(0.0, 0.0) };
    p.text(r.center() + nudge, Align2::CENTER_CENTER, label, FontId::monospace(fnt(w.s) - 2.0), if lit { led } else { LBL });
    resp
}

enum Ico {
    Prev,
    Play,
    Pause,
    Stop,
    Next,
    Eject,
}

/// A transport glyph centred on `c`, `u` = size of one classic pixel.
fn ico(p: &Painter, c: Pos2, u: f32, ico: Ico, color: Color32) {
    let poly = |pts: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(pts.iter().map(|(x, y)| c + vec2(*x, *y) * u).collect(), color, Stroke::NONE));
    };
    let bar = |x: f32, w: f32| {
        fill(p, Rect::from_center_size(c + vec2(x, 0.0) * u, vec2(w, 8.0) * u), color);
    };
    match ico {
        Ico::Play => poly(&[(-3.0, -4.5), (4.0, 0.0), (-3.0, 4.5)]),
        Ico::Pause => {
            bar(-2.5, 3.0);
            bar(2.5, 3.0);
        }
        Ico::Stop => bar(0.0, 8.0),
        Ico::Prev => {
            bar(-4.0, 2.0);
            poly(&[(4.0, -4.5), (-2.0, 0.0), (4.0, 4.5)]);
        }
        Ico::Next => {
            bar(4.0, 2.0);
            poly(&[(-4.0, -4.5), (2.0, 0.0), (-4.0, 4.5)]);
        }
        Ico::Eject => {
            poly(&[(-4.5, 1.0), (4.5, 1.0), (0.0, -4.0)]);
            fill(p, Rect::from_center_size(c + vec2(0.0, 3.5) * u, vec2(9.0, 2.0) * u), color);
        }
    }
}

// ───────────────────────── LED digits ─────────────────────────
// bit per segment: A top, B top-right, C bottom-right, D bottom, E bottom-left, F top-left, G middle
const DIGITS: [u8; 10] = [63, 6, 91, 79, 102, 109, 125, 7, 127, 111];

fn seg_digit(p: &Painter, pos: Pos2, s: f32, mask: u8, color: Color32) {
    let r = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos + vec2(x, y) * s, vec2(w, h) * s);
    let segs: [(u8, Rect); 7] = [
        (1, r(1.0, 0.0, 7.0, 2.0)),
        (2, r(7.0, 1.0, 2.0, 5.0)),
        (4, r(7.0, 7.0, 2.0, 5.0)),
        (8, r(1.0, 11.0, 7.0, 2.0)),
        (16, r(0.0, 7.0, 2.0, 5.0)),
        (32, r(0.0, 1.0, 2.0, 5.0)),
        (64, r(1.0, 5.5, 7.0, 2.0)),
    ];
    for (bit, rc) in segs {
        if mask & bit != 0 {
            fill(p, rc, color);
        }
    }
}

/// `MM:SS` in big green digits (a minus sign first when counting down).
fn led_time(p: &Painter, o: Pos2, s: f32, secs: i32, neg: bool, color: Color32) {
    let secs = secs.max(0);
    let (m, sec) = ((secs / 60).min(99) as usize, (secs % 60) as usize);
    if neg {
        seg_digit(p, o, s, 64, color);
    }
    seg_digit(p, o + vec2(12.0, 0.0) * s, s, DIGITS[m / 10], color);
    seg_digit(p, o + vec2(24.0, 0.0) * s, s, DIGITS[m % 10], color);
    fill(p, Rect::from_min_size(o + vec2(37.0, 3.5) * s, vec2(2.0, 2.0) * s), color);
    fill(p, Rect::from_min_size(o + vec2(37.0, 8.0) * s, vec2(2.0, 2.0) * s), color);
    seg_digit(p, o + vec2(42.0, 0.0) * s, s, DIGITS[sec / 10], color);
    seg_digit(p, o + vec2(54.0, 0.0) * s, s, DIGITS[sec % 10], color);
}

/// Scrolling text: static when it fits, otherwise it loops with a `***` separator.
fn marquee(p: &Painter, r: Rect, text: &str, sep: &str, font: FontId, color: Color32, t: f32, speed: f32) {
    let clip = p.with_clip_rect(r);
    let one = p.layout_no_wrap(text.to_string(), font.clone(), color).size().x;
    if one <= r.width() {
        clip.text(egui::pos2(r.left(), r.center().y), Align2::LEFT_CENTER, text, font, color);
        return;
    }
    let looped = format!("{text}{sep}");
    let cycle = p.layout_no_wrap(looped.clone(), font.clone(), color).size().x;
    let off = (t * speed) % cycle;
    for k in 0..2 {
        clip.text(egui::pos2(r.left() - off + k as f32 * cycle, r.center().y), Align2::LEFT_CENTER, looped.clone(), font.clone(), color);
    }
}

/// A vertical equaliser slider: a sunken black slot with a coloured bar from the centre to the value and a chrome
/// thumb. Returns true when the value changed (double click resets to 0).
fn wa_vslider(ui: &egui::Ui, p: &Painter, w: Win, key: &str, r: Rect, v: &mut f32, led: Color32, enabled: bool) -> bool {
    let t = w.px();
    let resp = ui.interact(r, egui::Id::unique(("wa_vs", key)), Sense::click_and_drag());
    let mut changed = false;
    if resp.double_clicked() {
        if *v != 0.0 {
            *v = 0.0;
            changed = true;
        }
    } else if resp.dragged() || resp.clicked() {
        if let Some(pp) = resp.interact_pointer_pos() {
            let k = ((r.bottom() - 3.0 * w.s - pp.y) / (r.height() - 6.0 * w.s)).clamp(0.0, 1.0);
            let mut nv = -12.0 + 24.0 * k;
            if nv.abs() < 0.7 {
                nv = 0.0; // snaps to flat
            }
            if (nv - *v).abs() > 1e-4 {
                *v = nv;
                changed = true;
            }
        }
    }
    fill(p, r, LED_BG);
    bevel(p, r, false, t);
    let k = ((*v + 12.0) / 24.0).clamp(0.0, 1.0);
    let y = (r.bottom() - 3.0 * w.s - k * (r.height() - 6.0 * w.s)).clamp(r.top(), r.bottom());
    let yc = r.center().y;
    let amount = (*v / 12.0).abs().clamp(0.0, 1.0);
    let bar_col = if enabled { Color32::from_rgb(0, 0xe0, 0).lerp_to_gamma(Color32::from_rgb(0xe0, 0x20, 0), amount) } else { Color32::from_gray(0x3a) };
    let (top, bot) = if y < yc { (y, yc) } else { (yc, y) };
    fill(p, Rect::from_min_max(egui::pos2(r.center().x - 2.0 * t, top), egui::pos2(r.center().x + 2.0 * t, bot.max(top + t))), bar_col);
    fill(p, Rect::from_center_size(egui::pos2(r.center().x, yc), vec2(r.width() * 0.6, t)), Color32::from_gray(0x50)); // the 0 dB tick
    let th = Rect::from_center_size(egui::pos2(r.center().x, y.clamp(r.top() + 3.0 * w.s, r.bottom() - 3.0 * w.s)), vec2(r.width() - 2.0 * t, 6.0 * w.s));
    ui::grad_rect(p, th, FACE_TOP, FACE_BOT);
    bevel(p, th, true, t);
    fill(p, Rect::from_center_size(th.center(), vec2(th.width() - 4.0 * t, t)), if enabled { led } else { LBL });
    changed
}

impl App {
    /// Pixel scale of the classic windows: 1 to 3, automatic from the window size unless chosen in Settings.
    fn wa_scale(&self, ctx: &egui::Context) -> f32 {
        if self.cfg.wa_scale >= 1 {
            return self.cfg.wa_scale.min(3) as f32;
        }
        let r = ctx.content_rect();
        if r.width() >= 1750.0 && r.height() >= 1000.0 {
            3.0
        } else if r.width() >= 1100.0 && r.height() >= 700.0 {
            2.0
        } else {
            1.0
        }
    }

    /// The whole classic layout: the player / equaliser / playlist windows stacked on the left, the library window
    /// filling the rest.
    pub(super) fn ui_winamp(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // the queue and sound pages are the playlist and equaliser windows here
        match self.tab {
            Tab::Queue => {
                self.cfg.wa_pl = true;
                self.tab = Tab::Library;
                self.dirty = true;
            }
            Tab::Sound => {
                self.cfg.wa_eq = true;
                self.tab = Tab::Library;
                self.dirty = true;
            }
            _ => {}
        }
        let s = self.wa_scale(&ctx);
        egui::Panel::left("wa_stack").exact_size(275.0 * s + 12.0).resizable(false).show_separator_line(false).frame(Frame::new().inner_margin(Margin::same(6))).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let avail = ui.available_height();
            self.wa_main(ui, s);
            let mut left = avail - 116.0 * s;
            if self.cfg.wa_eq {
                // no room for a full equaliser next to a usable playlist: roll it up
                let shaded = self.cfg.wa_shade & 2 != 0 || (self.cfg.wa_pl && avail < (116.0 * 2.0 + 70.0) * s);
                self.wa_eq(ui, s, shaded);
                left -= if shaded { 14.0 * s } else { 116.0 * s };
            }
            if self.cfg.wa_pl {
                self.wa_playlist(ui, s, left.max(60.0 * s));
            }
        });
        if self.cfg.wa_ml {
            let m = |v: f32| (v * s) as i8;
            let frame = Frame::new().inner_margin(Margin { left: m(12.0), right: m(12.0), top: m(22.0), bottom: m(12.0) }).outer_margin(Margin { left: 0, right: 6, top: 6, bottom: 6 });
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                self.wa_library(ui, s);
            });
        }
    }

    // ───────────────────────── main window ─────────────────────────
    fn wa_main(&mut self, ui: &mut egui::Ui, s: f32) {
        let acc = col(self.accent_rgb());
        let (rect, _) = ui.allocate_exact_size(vec2(275.0 * s, 116.0 * s), Sense::hover());
        let w = Win { o: rect.min, s };
        let t = w.px();
        let p = ui.painter().with_clip_rect(rect);
        ui::grad_rect(&p, rect, FACE_TOP, FACE_BOT);
        bevel(&p, rect, true, t);
        let tb = title_bar(ui, &p, w, 275.0, "MUTUBE", "main", [true, false, true]);
        if tb[0] {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        if tb[2] {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }

        let cur = self.current.clone();
        let pos = self.display_pos();
        let dur = cur.as_ref().map(|c| c.duration).unwrap_or(0.0);
        let time = ui.input(|i| i.time) as f32;
        let dt = ui.input(|i| i.stable_dt).min(0.1);

        // ── left display: state glyph, time, spectrum
        let disp = w.r(11.0, 21.0, 96.0, 43.0);
        fill(&p, disp, LED_BG);
        bevel(&p, disp, false, t);
        let gc = w.o + vec2(18.0, 31.0) * s;
        if self.has_audio {
            ico(&p, gc, s * 0.8, if self.paused { Ico::Pause } else { Ico::Play }, acc);
        } else {
            ico(&p, gc, s * 0.8, Ico::Stop, ui::with_alpha(acc, 0.45));
        }
        let remaining = self.cfg.wa_remaining && dur > 0.0;
        let shown = if remaining { (dur - pos).max(0.0) } else { pos.max(0.0) };
        led_time(&p, w.o + vec2(33.0, 26.0) * s, s, shown as i32, remaining, acc);
        let tr = ui.interact(w.r(33.0, 26.0, 63.0, 13.0), egui::Id::unique("wa_time"), Sense::click()).on_hover_text("click: time played / time left");
        if tr.clicked() {
            self.cfg.wa_remaining = !self.cfg.wa_remaining;
            self.dirty = true;
        }

        // 19 bars, green at the bottom to red at the top, with falling peak caps
        let sp = w.r(24.0, 43.0, 76.0, 16.0);
        let n = self.analyzer.bars.len().max(1);
        for j in 0..19usize {
            let a = j * n / 19;
            let b = ((j + 1) * n / 19).max(a + 1).min(n);
            let v = if self.analyzer.bars.is_empty() { 0.0 } else { self.analyzer.bars[a..b].iter().sum::<f32>() / (b - a) as f32 };
            let rows = (v.clamp(0.0, 1.0) * 16.0).round();
            let pk = &mut self.wa_peaks[j];
            *pk = (*pk - 14.0 * dt).max(rows);
            let x = sp.left() + j as f32 * 4.0 * s;
            for k in 0..(rows as usize) {
                let f = k as f32 / 15.0;
                let c = if f < 0.5 {
                    Color32::from_rgb(0x00, 0xd8, 0x00).lerp_to_gamma(Color32::from_rgb(0xe8, 0xd8, 0x00), f * 2.0)
                } else {
                    Color32::from_rgb(0xe8, 0xd8, 0x00).lerp_to_gamma(Color32::from_rgb(0xe0, 0x20, 0x00), (f - 0.5) * 2.0)
                };
                fill(&p, Rect::from_min_size(egui::pos2(x, sp.bottom() - (k as f32 + 1.0) * s), vec2(3.0 * s, s)), c);
            }
            if *pk >= 1.0 {
                fill(&p, Rect::from_min_size(egui::pos2(x, sp.bottom() - pk.round() * s), vec2(3.0 * s, s)), Color32::from_gray(0xc8));
            }
        }

        // ── title marquee and technical info
        let mq = w.r(111.0, 22.0, 154.0, 12.0);
        fill(&p, mq, LED_BG);
        bevel(&p, mq, false, t);
        let base = match &cur {
            Some(c) => {
                let n = self.cfg.queue_idx.map(|i| i + 1).unwrap_or(1);
                let name = if c.artist.is_empty() { c.title.clone() } else { format!("{} - {}", c.artist, c.title) };
                format!("{n}. {name} ({})", library::fmt_time(dur))
            }
            None => "MUTUBE".to_string(),
        };
        marquee(&p, mq.shrink2(vec2(2.0 * t, 0.0)), &base, "   ***   ", FontId::monospace(fnt(s)), acc, time, 18.0 * s);

        let info = w.r(111.0, 36.0, 154.0, 11.0);
        fill(&p, info, LED_BG);
        bevel(&p, info, false, t);
        let (kbps, khz, ch) = cur.as_ref().map(|c| (c.tech & 0xFFFF, (c.tech >> 16) & 0xFF, (c.tech >> 24) & 0xF)).unwrap_or((0, 0, 0));
        let f = FontId::monospace(fnt(s) - 2.0);
        let dim = ui::with_alpha(acc, 0.35);
        let num = |v: u32| if v == 0 { "--".to_string() } else { v.to_string() };
        p.text(egui::pos2(info.left() + 22.0 * s, info.center().y), Align2::RIGHT_CENTER, num(kbps), f.clone(), acc);
        p.text(egui::pos2(info.left() + 25.0 * s, info.center().y), Align2::LEFT_CENTER, "kbps", f.clone(), dim);
        p.text(egui::pos2(info.left() + 62.0 * s, info.center().y), Align2::RIGHT_CENTER, num(khz), f.clone(), acc);
        p.text(egui::pos2(info.left() + 65.0 * s, info.center().y), Align2::LEFT_CENTER, "khz", f.clone(), dim);
        p.text(egui::pos2(info.left() + 95.0 * s, info.center().y), Align2::LEFT_CENTER, "mono", f.clone(), if ch == 1 { acc } else { dim });
        p.text(egui::pos2(info.left() + 118.0 * s, info.center().y), Align2::LEFT_CENTER, "stereo", f, if ch >= 2 { acc } else { dim });

        // ── volume (green to red as it rises)
        let vr = w.r(107.0, 57.0, 108.0, 13.0);
        fill(&p, vr, LED_BG);
        bevel(&p, vr, false, t);
        let vresp = ui.interact(vr, egui::Id::unique("wa_vol"), Sense::click_and_drag());
        if vresp.dragged() || vresp.clicked() {
            if let Some(pp) = vresp.interact_pointer_pos() {
                self.set_volume(((pp.x - vr.left() - 3.0 * t) / (vr.width() - 6.0 * t)).clamp(0.0, 1.0));
            }
        }
        let cols = ((vr.width() - 4.0 * t) / t).floor().max(1.0) as usize;
        let lit = (self.cfg.volume.clamp(0.0, 1.0) * cols as f32).round() as usize;
        for i in 0..lit {
            let f = i as f32 / cols as f32;
            let c = if f < 0.5 { Color32::from_rgb(0x00, 0xc8, 0x00).lerp_to_gamma(Color32::from_rgb(0xe0, 0xd0, 0x00), f * 2.0) } else { Color32::from_rgb(0xe0, 0xd0, 0x00).lerp_to_gamma(Color32::from_rgb(0xe0, 0x20, 0x00), (f - 0.5) * 2.0) };
            fill(&p, Rect::from_min_size(egui::pos2(vr.left() + 2.0 * t + i as f32 * t, vr.top() + 2.0 * t), vec2(t, vr.height() - 4.0 * t)), c);
        }
        let tx = vr.left() + 3.0 * t + self.cfg.volume.clamp(0.0, 1.0) * (vr.width() - 6.0 * t);
        let thumb = Rect::from_center_size(egui::pos2(tx, vr.center().y), vec2(5.0 * t, vr.height() - 2.0 * t));
        ui::grad_rect(&p, thumb, FACE_TOP, FACE_BOT);
        bevel(&p, thumb, true, t);

        // ── EQ / PL toggles
        if text_btn(ui, &p, w, "eq", w.r(219.0, 58.0, 23.0, 12.0), "EQ", self.cfg.wa_eq, acc).clicked() {
            self.cfg.wa_eq = !self.cfg.wa_eq;
            self.dirty = true;
        }
        if text_btn(ui, &p, w, "pl", w.r(242.0, 58.0, 23.0, 12.0), "PL", self.cfg.wa_pl, acc).clicked() {
            self.cfg.wa_pl = !self.cfg.wa_pl;
            self.dirty = true;
        }

        // ── seek bar: click or drag, the seek happens on release
        let sr = w.r(16.0, 72.0, 248.0, 10.0);
        fill(&p, sr, LED_BG);
        bevel(&p, sr, false, t);
        let thumb_w = 29.0 * s;
        let span = (sr.width() - thumb_w).max(1.0);
        let mut frac = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) } else { 0.0 };
        let sresp = ui.interact(sr, egui::Id::unique("wa_seek"), Sense::click_and_drag());
        let mut seek: Option<f32> = None;
        if dur > 0.0 {
            if sresp.dragged() || sresp.clicked() {
                if let Some(pp) = sresp.interact_pointer_pos() {
                    self.wa_drag = Some(((pp.x - sr.left() - thumb_w / 2.0) / span).clamp(0.0, 1.0));
                }
            }
            if let Some(f) = self.wa_drag {
                frac = f;
            }
            if sresp.drag_stopped() || sresp.clicked() {
                if let Some(f) = self.wa_drag.take() {
                    seek = Some(f * dur);
                }
            }
        }
        if dur > 0.0 {
            let th = Rect::from_min_size(egui::pos2(sr.left() + frac * span, sr.top()), vec2(thumb_w, sr.height()));
            ui::grad_rect(&p, th, FACE_TOP, FACE_BOT);
            bevel(&p, th, true, t);
            fill(&p, Rect::from_center_size(th.center(), vec2(th.width() - 8.0 * t, t)), LBL);
        }

        // ── transport row
        let mut act = 0u8;
        let row = [(Ico::Prev, 16.0, 1u8), (Ico::Play, 39.0, 2), (Ico::Pause, 62.0, 3), (Ico::Stop, 85.0, 4), (Ico::Next, 108.0, 5)];
        for (icon, x, id) in row {
            let r = w.r(x, 88.0, 23.0, 18.0);
            let resp = ui.interact(r, egui::Id::unique(("wa_tr", id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let down = resp.is_pointer_button_down_on();
            ui::grad_rect(&p, r, if down { FACE_BOT } else { FACE_TOP }, if down { FACE_TOP } else { FACE_BOT });
            bevel(&p, r, !down, t);
            ico(&p, r.center() + if down { vec2(t, t) * 0.5 } else { vec2(0.0, 0.0) }, s, icon, if down { acc } else { LBL });
            if resp.clicked() {
                act = id;
            }
        }
        let er = w.r(136.0, 89.0, 22.0, 16.0);
        let eresp = ui.interact(er, egui::Id::unique("wa_eject"), Sense::click()).on_hover_text("rescan the music folders").on_hover_cursor(egui::CursorIcon::PointingHand);
        let edown = eresp.is_pointer_button_down_on();
        ui::grad_rect(&p, er, if edown { FACE_BOT } else { FACE_TOP }, if edown { FACE_TOP } else { FACE_BOT });
        bevel(&p, er, !edown, t);
        ico(&p, er.center(), s * 0.9, Ico::Eject, if edown { acc } else { LBL });
        if eresp.clicked() {
            act = 6;
        }

        // ── shuffle / repeat / library window
        if text_btn(ui, &p, w, "shuf", w.r(162.0, 89.0, 42.0, 15.0), "SHUFFLE", self.cfg.shuffle, acc).clicked() {
            self.cfg.shuffle = !self.cfg.shuffle;
            self.dirty = true;
            self.sync_auto(self.has_audio && !self.paused);
        }
        let rep = match self.cfg.repeat {
            Repeat::Off => "REP",
            Repeat::All => "REP",
            Repeat::One => "REP1",
        };
        if text_btn(ui, &p, w, "rep", w.r(205.0, 89.0, 24.0, 15.0), rep, self.cfg.repeat != Repeat::Off, acc).clicked() {
            self.cfg.repeat = self.cfg.repeat.next();
            self.dirty = true;
            self.sync_auto(self.has_audio && !self.paused);
        }
        if text_btn(ui, &p, w, "ml", w.r(231.0, 89.0, 20.0, 15.0), "ML", self.cfg.wa_ml, acc).clicked() {
            self.cfg.wa_ml = !self.cfg.wa_ml;
            self.dirty = true;
        }
        // lyrics and cover art live on the library window's "Now Playing" page
        if text_btn(ui, &p, w, "lyr", w.r(252.0, 89.0, 21.0, 15.0), "LYR", self.wa_np && self.cfg.wa_ml, acc).on_hover_text("lyrics and cover art").clicked() {
            self.wa_np = !(self.wa_np && self.cfg.wa_ml);
            self.cfg.wa_ml = true;
            self.dirty = true;
        }

        // ── apply what was clicked
        match act {
            1 => self.prev(),
            2 => {
                // play: restarts the song when it is already playing
                if self.has_audio && !self.paused {
                    self.seek_to(0.0);
                } else {
                    self.toggle_play();
                }
            }
            3 => {
                if self.has_audio {
                    self.toggle_play();
                }
            }
            4 => self.stop_all(),
            5 => self.advance(false),
            6 => {
                self.start_scan();
                self.toast("Rescanning the library...");
            }
            _ => {}
        }
        if let Some(t) = seek {
            self.seek_to(t);
        }
    }

    // ───────────────────────── equaliser window ─────────────────────────
    fn wa_eq(&mut self, ui: &mut egui::Ui, s: f32, shaded: bool) {
        let acc = col(self.accent_rgb());
        let h = if shaded { 14.0 } else { 116.0 };
        let (rect, _) = ui.allocate_exact_size(vec2(275.0 * s, h * s), Sense::hover());
        let w = Win { o: rect.min, s };
        let t = w.px();
        let p = ui.painter().with_clip_rect(rect);
        ui::grad_rect(&p, rect, FACE_TOP, FACE_BOT);
        bevel(&p, rect, true, t);
        let tb = title_bar(ui, &p, w, 275.0, "EQUALIZER", "eq", [false, true, true]);
        if tb[1] {
            self.cfg.wa_shade ^= 2;
            self.dirty = true;
        }
        if tb[2] {
            self.cfg.wa_eq = false;
            self.dirty = true;
        }
        if shaded {
            return;
        }
        let mut changed = false;
        let mut moved = false;
        if text_btn(ui, &p, w, "eq_on", w.r(14.0, 18.0, 26.0, 12.0), "ON", self.cfg.eq.on, acc).clicked() {
            self.cfg.eq.on = !self.cfg.eq.on;
            changed = true;
        }
        if text_btn(ui, &p, w, "eq_auto", w.r(40.0, 18.0, 32.0, 12.0), "AUTO", self.cfg.eq.level, acc).on_hover_text("automatic volume levelling").clicked() {
            self.cfg.eq.level = !self.cfg.eq.level;
            changed = true;
        }
        let pre = text_btn(ui, &p, w, "eq_pre", w.r(217.0, 18.0, 44.0, 12.0), "PRESETS", false, acc);
        if pre.clicked() {
            self.wa_menu = 1;
            self.wa_menu_pos = pre.rect.left_bottom();
            self.wa_menu_t0 = Instant::now();
        }

        // the response curve
        let g = w.r(86.0, 17.0, 113.0, 19.0);
        fill(&p, g, LED_BG);
        bevel(&p, g, false, t);
        fill(&p, Rect::from_min_size(egui::pos2(g.left() + 2.0 * t, g.center().y), vec2(g.width() - 4.0 * t, t)), Color32::from_gray(0x30));
        let steps = 56;
        let pts: Vec<Pos2> = (0..=steps)
            .map(|k| {
                let f = 30.0 * (18000.0f32 / 30.0).powf(k as f32 / steps as f32);
                let db = dsp::response_db(&self.cfg.eq.bands, self.cfg.eq.preamp, f).clamp(-12.0, 12.0);
                egui::pos2(g.left() + 2.0 * t + (g.width() - 4.0 * t) * k as f32 / steps as f32, g.center().y - db / 12.0 * (g.height() / 2.0 - 2.0 * t))
            })
            .collect();
        p.add(Shape::line(pts, Stroke::new(t, if self.cfg.eq.on { acc } else { ui::with_alpha(acc, 0.35) })));

        // sliders: preamp, then ten bands
        let on = self.cfg.eq.on;
        let f = FontId::monospace(fnt(s) - 3.0);
        let lbl = LBL;
        if wa_vslider(ui, &p, w, "pre", w.r(21.0, 38.0, 14.0, 63.0), &mut self.cfg.eq.preamp, acc, on) {
            changed = true;
        }
        p.text(w.o + vec2(28.0, 106.0) * s, Align2::CENTER_CENTER, "PRE", f.clone(), lbl);
        for (i, name) in ["60", "170", "310", "600", "1K", "3K", "6K", "12K", "14K", "16K"].iter().enumerate() {
            let x = 78.0 + 18.0 * i as f32;
            if wa_vslider(ui, &p, w, &format!("b{i}"), w.r(x, 38.0, 14.0, 63.0), &mut self.cfg.eq.bands[i], acc, on) {
                changed = true;
                moved = true;
            }
            p.text(w.o + vec2(x + 7.0, 106.0) * s, Align2::CENTER_CENTER, *name, f.clone(), lbl);
        }
        for (y, txt) in [(40.0, "+12"), (69.0, "0"), (98.0, "-12")] {
            p.text(w.o + vec2(53.0, y) * s, Align2::CENTER_CENTER, txt, f.clone(), ui::with_alpha(lbl, 0.7));
        }
        if moved {
            self.cfg.eq.preset = "Custom".to_string();
        }
        if changed {
            self.push_dsp();
            self.dirty = true;
        }
    }

    // ───────────────────────── playlist window ─────────────────────────
    fn wa_remove_selected(&mut self) {
        let mut sel = std::mem::take(&mut self.wa_sel);
        sel.sort_unstable();
        sel.dedup();
        for &row in sel.iter().rev() {
            if row >= self.cfg.queue.len() {
                continue;
            }
            self.cfg.queue.remove(row);
            if let Some(c) = self.cfg.queue_idx {
                if row < c {
                    self.cfg.queue_idx = Some(c - 1);
                } else if row == c {
                    self.cfg.queue_idx = None;
                }
            }
        }
        self.wa_anchor = None;
        self.dirty = true;
    }

    fn wa_playlist(&mut self, ui: &mut egui::Ui, s: f32, h: f32) {
        let ctx = ui.ctx().clone();
        let acc = col(self.accent_rgb());
        let shaded = self.cfg.wa_shade & 4 != 0;
        let hh = if shaded { 14.0 * s } else { h };
        let (rect, _) = ui.allocate_exact_size(vec2(275.0 * s, hh), Sense::hover());
        let w = Win { o: rect.min, s };
        let t = w.px();
        let p = ui.painter().with_clip_rect(rect);
        ui::grad_rect(&p, rect, FACE_TOP, FACE_BOT);
        bevel(&p, rect, true, t);
        let tb = title_bar(ui, &p, w, 275.0, "PLAYLIST EDITOR", "pl", [false, true, true]);
        if tb[1] {
            self.cfg.wa_shade ^= 4;
            self.dirty = true;
        }
        if tb[2] {
            self.cfg.wa_pl = false;
            self.dirty = true;
        }
        if shaded {
            return;
        }
        let h1 = hh / s;
        let n = self.cfg.queue.len();
        self.wa_sel.retain(|&i| i < n);

        // the list and its scrollbar share one sunken frame
        let list = w.r(12.0, 20.0, 243.0, h1 - 58.0);
        let sb = w.r(257.0, 20.0, 8.0, h1 - 58.0);
        let frame_r = Rect::from_min_max(list.min - vec2(2.0 * t, 2.0 * t), sb.max + vec2(2.0 * t, 2.0 * t));
        fill(&p, frame_r, LED_BG);
        bevel(&p, frame_r, false, t);

        let font = FontId::monospace(fnt(s));
        let row_h = fnt(s) * 1.4;
        let vis = ((list.height() / row_h).floor() as usize).max(1);
        let max_scroll = n.saturating_sub(vis) as f32;
        // follow the playing song when it changes
        if self.wa_last_idx != self.cfg.queue_idx {
            self.wa_last_idx = self.cfg.queue_idx;
            if let Some(i) = self.cfg.queue_idx {
                if (i as f32) < self.wa_scroll || (i as f32) >= self.wa_scroll + vis as f32 {
                    self.wa_scroll = (i as f32 - vis as f32 / 2.0).max(0.0);
                }
            }
        }
        let hover = ui.interact(list, egui::Id::unique("wa_plist"), Sense::hover());
        if hover.hovered() {
            let d = ui.input(|i| i.smooth_scroll_delta.y);
            if d != 0.0 {
                self.wa_scroll -= d / row_h;
            }
        }
        self.wa_scroll = self.wa_scroll.clamp(0.0, max_scroll);
        let first = self.wa_scroll.floor() as usize;

        let lp = p.with_clip_rect(list);
        let mut play: Option<usize> = None;
        let mut clicked: Option<(usize, bool, bool)> = None;
        for k in 0..vis.min(n.saturating_sub(first)) {
            let i = first + k;
            let rr = Rect::from_min_size(egui::pos2(list.left(), list.top() + k as f32 * row_h), vec2(list.width(), row_h));
            let resp = ui.interact(rr, egui::Id::unique(("wa_row", i)), Sense::click());
            let selected = self.wa_sel.contains(&i);
            if selected {
                fill(&lp, rr, SEL_BLUE);
            } else if resp.hovered() {
                fill(&lp, rr, Color32::from_rgb(0x00, 0x00, 0x50));
            }
            let tr = &self.cfg.queue[i];
            let name = if tr.artist.is_empty() { tr.title.clone() } else { format!("{} - {}", tr.artist, tr.title) };
            let ink = if self.cfg.queue_idx == Some(i) { Color32::WHITE } else { acc };
            let dur = library::fmt_time(tr.duration);
            let dur_w = lp.layout_no_wrap(dur.clone(), font.clone(), ink).size().x;
            let text_clip = lp.with_clip_rect(Rect::from_min_max(rr.min, egui::pos2(rr.right() - dur_w - 6.0 * t, rr.bottom())));
            text_clip.text(egui::pos2(rr.left() + 2.0 * t, rr.center().y), Align2::LEFT_CENTER, format!("{}. {}", i + 1, name), font.clone(), ink);
            lp.text(egui::pos2(rr.right() - 2.0 * t, rr.center().y), Align2::RIGHT_CENTER, dur, font.clone(), ink);
            if resp.double_clicked() {
                play = Some(i);
            } else if resp.clicked() {
                let m = ui.input(|i| i.modifiers);
                clicked = Some((i, m.command, m.shift));
            }
        }
        if n == 0 {
            lp.text(list.center(), Align2::CENTER_CENTER, "playlist is empty", font.clone(), ui::with_alpha(acc, 0.5));
        }
        if let Some((i, ctrl, shift)) = clicked {
            if shift {
                let a = self.wa_anchor.unwrap_or(i);
                self.wa_sel = (a.min(i)..=a.max(i)).collect();
            } else if ctrl {
                if let Some(at) = self.wa_sel.iter().position(|&x| x == i) {
                    self.wa_sel.remove(at);
                } else {
                    self.wa_sel.push(i);
                }
                self.wa_anchor = Some(i);
            } else {
                self.wa_sel = vec![i];
                self.wa_anchor = Some(i);
            }
        }

        // the scrollbar
        fill(&p, sb, LED_BG);
        if max_scroll > 0.0 {
            let th_h = (sb.height() * vis as f32 / n as f32).max(14.0 * s).min(sb.height());
            let travel = (sb.height() - th_h).max(1.0);
            let sresp = ui.interact(sb, egui::Id::unique("wa_psb"), Sense::click_and_drag());
            if sresp.dragged() || sresp.clicked() {
                if let Some(pp) = sresp.interact_pointer_pos() {
                    self.wa_scroll = (((pp.y - sb.top() - th_h / 2.0) / travel).clamp(0.0, 1.0)) * max_scroll;
                }
            }
            let thumb = Rect::from_min_size(egui::pos2(sb.left(), sb.top() + travel * (self.wa_scroll / max_scroll)), vec2(sb.width(), th_h));
            ui::grad_rect(&p, thumb, FACE_TOP, FACE_BOT);
            bevel(&p, thumb, true, t);
        }

        // bottom buttons and the time display
        let by = h1 - 30.0;
        let mut act = 0u8;
        for (k, (label, x)) in [("+ADD", 11.0), ("-REM", 40.0), ("SEL", 69.0), ("MISC", 98.0)].iter().enumerate() {
            let r = w.r(*x, by, 25.0, 18.0);
            let resp = text_btn(ui, &p, w, &format!("pl{k}"), r, label, false, acc);
            if resp.clicked() {
                act = k as u8 + 1;
                if k == 3 {
                    self.wa_menu = 2;
                    self.wa_menu_pos = r.left_top() - vec2(0.0, 118.0);
                    self.wa_menu_t0 = Instant::now();
                }
            }
        }
        let led = w.r(132.0, by, 131.0, 18.0);
        fill(&p, led, LED_BG);
        bevel(&p, led, false, t);
        let total: f32 = self.cfg.queue.iter().map(|t| t.duration).sum();
        p.text(egui::pos2(led.right() - 3.0 * t, led.center().y), Align2::RIGHT_CENTER, format!("{} / {}", library::fmt_time(self.display_pos()), library::fmt_time(total)), FontId::monospace(fnt(s) - 1.0), acc);

        match act {
            1 => {
                self.wa_np = false;
                self.tab = Tab::Library;
                self.cfg.wa_ml = true;
            }
            2 => self.wa_remove_selected(),
            3 => {
                if self.wa_sel.is_empty() {
                    self.wa_sel = (0..n).collect();
                } else {
                    self.wa_sel.clear();
                }
            }
            _ => {}
        }
        if !ctx.egui_wants_keyboard_input() {
            if ui.input(|i| i.key_pressed(Key::Delete)) {
                self.wa_remove_selected();
            }
            if ui.input(|i| i.key_pressed(Key::Enter)) && play.is_none() {
                play = self.wa_sel.first().copied();
            }
        }
        if let Some(i) = play {
            self.start_index(i);
        }
    }

    /// The pop-up menus (equaliser presets, playlist menu): a plain list under / over the button that opened it.
    pub(super) fn wa_menu(&mut self, ctx: &egui::Context) {
        if self.wa_menu == 0 {
            return;
        }
        let mut close = false;
        let area = egui::Area::new(egui::Id::unique("wa_menu")).fixed_pos(self.wa_menu_pos).order(egui::Order::Foreground).show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(150.0);
                if self.wa_menu == 1 {
                    for (name, g) in super::sound::PRESETS {
                        if ui.button(name).clicked() {
                            self.cfg.eq.bands = g;
                            self.cfg.eq.preset = name.to_string();
                            self.cfg.eq.on = true;
                            self.push_dsp();
                            self.dirty = true;
                            close = true;
                        }
                    }
                } else {
                    let total = self.cfg.queue.len();
                    let base = self.cfg.queue_idx.unwrap_or(0).min(total.saturating_sub(1));
                    if ui.button("Clear playlist").clicked() {
                        self.cfg.queue.clear();
                        self.cfg.queue_idx = None;
                        self.history.clear();
                        self.wa_sel.clear();
                        self.dirty = true;
                        close = true;
                    }
                    if ui.button("Shuffle what comes next").clicked() && total > base + 2 {
                        for i in ((base + 2)..total).rev() {
                            let j = base + 1 + (self.rand() % (i as u64 - base as u64)) as usize;
                            self.cfg.queue.swap(i, j);
                        }
                        self.dirty = true;
                        close = true;
                    }
                    if ui.button("Save as a playlist").clicked() && total > 0 {
                        let name = format!("Queue {}", self.cfg.playlists.len() + 1);
                        self.cfg.playlists.push(Playlist { name: name.clone(), tracks: self.cfg.queue.clone() });
                        self.dirty = true;
                        self.toast(format!("Saved as {name}"));
                        close = true;
                    }
                    let ap = if self.cfg.autoplay { "Autoplay: on" } else { "Autoplay: off" };
                    if ui.button(ap).clicked() {
                        self.cfg.autoplay = !self.cfg.autoplay;
                        self.dirty = true;
                        if self.cfg.autoplay {
                            self.maybe_radio();
                        }
                        close = true;
                    }
                }
            });
        });
        if ctx.input(|i| i.pointer.any_pressed()) && self.wa_menu_t0.elapsed() > Duration::from_millis(200) {
            if let Some(pp) = ctx.pointer_interact_pos() {
                if !area.response.rect.contains(pp) {
                    close = true;
                }
            }
        }
        if close {
            self.wa_menu = 0;
        }
    }

    // ───────────────────────── library window ─────────────────────────
    fn wa_library(&mut self, ui: &mut egui::Ui, s: f32) {
        let th = self.cfg.theme.clone();
        let acc = col(self.accent_rgb());
        // the panel's margins make `max_rect` the inside of the window's black well
        let content = ui.max_rect();
        let rect = Rect::from_min_max(content.min - vec2(12.0 * s, 22.0 * s), content.max + vec2(12.0 * s, 12.0 * s));
        let w = Win { o: rect.min, s };
        let t = w.px();
        let p = ui.painter().with_clip_rect(rect);
        ui::grad_rect(&p, rect, FACE_TOP, FACE_BOT);
        bevel(&p, rect, true, t);
        let title = if self.wa_np {
            "NOW PLAYING"
        } else if self.tab == Tab::Settings {
            "PREFERENCES"
        } else {
            "MEDIA LIBRARY"
        };
        let tb = title_bar(ui, &p, w, rect.width() / s, title, "ml", [false, false, true]);
        if tb[2] {
            self.cfg.wa_ml = false;
            self.dirty = true;
        }
        let well = content.expand(5.0 * s);
        fill(&p, well, LED_BG);
        bevel(&p, well, false, t);

        let tree_w = (88.0 * s).min(content.width() * 0.3);
        let row_h = fnt(s) * 1.9;
        let size = content.size();
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Min), |ui| {
            // the tree on the left
            ui.allocate_ui_with_layout(vec2(tree_w, size.y), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let items: [(&str, Option<Tab>); 7] = [
                    ("Now Playing", None),
                    ("Library", Some(Tab::Library)),
                    ("Albums", Some(Tab::Albums)),
                    ("Artists", Some(Tab::Artists)),
                    ("YouTube", Some(Tab::YouTube)),
                    ("Playlists", Some(Tab::Playlists)),
                    ("Preferences", Some(Tab::Settings)),
                ];
                for (name, tab) in items {
                    let sel = match tab {
                        None => self.wa_np,
                        Some(t) => !self.wa_np && self.tab == t,
                    };
                    let (rr, resp) = ui.allocate_exact_size(vec2(tree_w, row_h), Sense::click());
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if sel {
                        fill(ui.painter(), rr, SEL_BLUE);
                    } else if resp.hovered() {
                        fill(ui.painter(), rr, Color32::from_rgb(0x00, 0x00, 0x50));
                    }
                    ui.painter().text(rr.left_center() + vec2(4.0 * s, 0.0), Align2::LEFT_CENTER, name, FontId::monospace(fnt(s)), if sel { Color32::WHITE } else { acc });
                    if resp.clicked() {
                        match tab {
                            None => self.wa_np = true,
                            Some(t) => {
                                self.wa_np = false;
                                self.tab = t;
                            }
                        }
                    }
                }
            });
            // a thin divider, then the page
            let (dv, _) = ui.allocate_exact_size(vec2(6.0 * s, size.y), Sense::hover());
            fill(ui.painter(), Rect::from_center_size(dv.center(), vec2(t, dv.height())), ui::with_alpha(LBL, 0.35));
            ui.allocate_ui_with_layout(vec2((size.x - tree_w - 6.0 * s).max(100.0), size.y), Layout::top_down(Align::Min), |ui| {
                if self.wa_np {
                    self.wa_now_playing(ui, &th, acc);
                    return;
                }
                match self.tab {
                    Tab::Library | Tab::Queue | Tab::Sound => self.ui_library(ui),
                    Tab::Albums => self.ui_albums(ui),
                    Tab::Artists => self.ui_artists(ui),
                    Tab::YouTube => self.ui_youtube(ui),
                    Tab::Playlists => self.ui_playlists(ui),
                    Tab::Settings => self.ui_settings(ui),
                }
            });
        });
    }

    /// The "now playing" page of the library window: cover art, title, a couple of buttons and the lyrics.
    fn wa_now_playing(&mut self, ui: &mut egui::Ui, th: &Theme, acc: Color32) {
        let cur = self.current.clone();
        let tex = cur.as_ref().and_then(|t| self.thumbs.get(t));
        let side = (ui.available_width() * 0.4).clamp(150.0, 280.0);
        let mut like = false;
        let mut full = false;
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
            draw_art(&ui.painter_at(r), th, r, tex.as_ref(), cur.as_ref());
            bevel(ui.painter(), r.expand(2.0), false, 2.0);
            ui.add_space(12.0);
            ui.vertical(|ui| {
                match &cur {
                    Some(c) => {
                        ui.label(RichText::new(&c.title).font(FontId::monospace(18.0 * th.font_scale)).color(Color32::WHITE));
                        ui.label(RichText::new(&c.artist).font(FontId::monospace(14.0 * th.font_scale)).color(acc));
                        if !c.album.is_empty() && !c.is_yt() {
                            ui.label(RichText::new(&c.album).font(FontId::monospace(12.0 * th.font_scale)).color(col(th.muted)));
                        }
                    }
                    None => {
                        ui.label(RichText::new("Nothing playing").font(FontId::monospace(16.0 * th.font_scale)).color(col(th.muted)));
                    }
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Like").clicked() {
                        like = true;
                    }
                    if ui.button("Visualizer").clicked() {
                        full = true;
                    }
                });
            });
        });
        ui.add_space(10.0);
        self.want_lyrics(); // starts the lookup (once per song); the old right panel used to do this
        self.np_lyrics(ui, th, acc);
        if like {
            self.toggle_like();
        }
        if full {
            let ctx = self.ctx.clone();
            self.set_fullscreen_viz(&ctx, true);
        }
    }
}

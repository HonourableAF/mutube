//! Extra visualizer styles that need more than the FFT bars: oscilloscope waveform and beat-driven particles.
//! State lives in a UI-thread local so the existing `spectrum()` call sites do not need new parameters.

use eframe::egui;
use eframe::egui::{epaint::PathStroke, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};
use std::cell::RefCell;

pub const STYLE_NAMES: &[&str] = &["Spectrum", "Bars", "Mirror", "LED", "Glow", "Circle", "Waveform", "Particles"];

struct P {
    pos: Pos2,
    vel: egui::Vec2,
    life: f32,
    size: f32,
    mixv: f32,
}

#[derive(Default)]
struct St {
    wave: Vec<f32>,
    beat: f32,
    second: Option<Color32>,
    parts: Vec<P>,
    rng: u64,
}

thread_local! {
    static ST: RefCell<St> = RefCell::new(St { rng: 0x2545F4914F6CDD1D, ..Default::default() });
}

/// Call once per frame with the latest mono samples and the current beat pulse (0..1).
pub fn feed(wave: &[f32], beat: f32, second: Color32) {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.beat = beat;
        s.second = Some(second);
        s.wave.clear();
        let n = wave.len();
        s.wave.extend_from_slice(&wave[n.saturating_sub(768)..]);
    });
}

/// Secondary (cover-derived) colour set by the app each frame.
pub fn second(acc: Color32) -> Color32 {
    ST.with(|s| s.borrow().second.unwrap_or(acc))
}

fn mixc(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}
fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Smoothed oscilloscope line with a soft glow, mirrored fill towards the centre line.
pub fn waveform(p: &Painter, area: Rect, acc: Color32, second: Color32) {
    ST.with(|s| {
        let s = s.borrow();
        let n = s.wave.len();
        if n < 32 {
            p.line_segment([area.left_center(), area.right_center()], Stroke::new(2.0, alpha(acc, 0.6)));
            return;
        }
        let pts = 180usize;
        let step = (n as f32 / pts as f32).max(1.0);
        let mid = area.center().y;
        let amp = area.height() * 0.46 * (1.0 + s.beat * 0.25);
        let mut v: Vec<Pos2> = Vec::with_capacity(pts);
        let mut prev = 0.0;
        for i in 0..pts {
            let a = (i as f32 * step) as usize;
            let b = (((i + 1) as f32 * step) as usize).min(n);
            let mean = if b > a { s.wave[a..b].iter().sum::<f32>() / (b - a) as f32 } else { 0.0 };
            let mean = if mean.is_finite() { mean } else { 0.0 };
            prev = prev * 0.45 + mean * 0.55; // light smoothing
            let edge = (i as f32 / (pts - 1) as f32 * std::f32::consts::PI).sin().max(0.0).powf(0.6);
            let y = mid - (prev * 1.8).clamp(-1.0, 1.0) * amp * edge;
            v.push(Pos2::new(area.left() + area.width() * i as f32 / (pts - 1) as f32, y));
        }
        for (w, a) in [(14.0, 0.07), (8.0, 0.14), (4.0, 0.3)] {
            p.add(Shape::line(v.clone(), Stroke::new(w, alpha(acc, a))));
        }
        p.add(Shape::line(
            v.clone(),
            PathStroke::new_uv(2.2, move |_r, pos| {
                let t = ((pos.x - area.left()) / area.width().max(1.0)).clamp(0.0, 1.0);
                mixc(acc, second, t)
            }),
        ));
        // faint centre line
        p.line_segment([area.left_center(), area.right_center()], Stroke::new(1.0, alpha(acc, 0.12)));
    });
}

/// Particles that rise from the bottom; bass spawns them, beats burst a bunch at once.
pub fn particles(p: &Painter, area: Rect, acc: Color32, second: Color32, bars: &[f32]) {
    let dt = p.ctx().input(|i| i.stable_dt).clamp(0.001, 0.05);
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let bass = if bars.len() >= 4 { bars[..4].iter().sum::<f32>() / 4.0 } else { 0.0 };
        let mid = if bars.len() >= 16 { bars[bars.len() / 3..bars.len() / 3 + 6].iter().sum::<f32>() / 6.0 } else { 0.0 };
        let rnd = |st: &mut St| {
            st.rng ^= st.rng << 13;
            st.rng ^= st.rng >> 7;
            st.rng ^= st.rng << 17;
            (st.rng >> 40) as f32 / (1u64 << 24) as f32
        };
        let want = (bass * 130.0 + mid * 80.0 + 9.0) * dt + if s.beat > 0.92 { 14.0 } else { 0.0 };
        let mut spawn = want as usize + if rnd(&mut s) < want.fract() { 1 } else { 0 };
        while spawn > 0 && s.parts.len() < 260 {
            spawn -= 1;
            let x = area.left() + area.width() * rnd(&mut s);
            let up = area.height() * (0.35 + 0.9 * rnd(&mut s) * (0.4 + bass));
            let vx = (rnd(&mut s) - 0.5) * 40.0;
            let size = 1.2 + rnd(&mut s) * 3.2 * (0.6 + bass);
            let mixv = rnd(&mut s);
            s.parts.push(P { pos: Pos2::new(x, area.bottom()), vel: vec2(vx, -up), life: 1.0, size, mixv });
        }
        for q in s.parts.iter_mut() {
            q.pos += q.vel * dt;
            q.vel.y *= 1.0 - 0.6 * dt;
            q.vel.x += (q.pos.y * 0.07).sin() * 12.0 * dt;
            q.life -= dt * 0.7;
        }
        s.parts.retain(|q| q.life > 0.0 && area.expand(8.0).contains(q.pos));
        for q in &s.parts {
            let c = mixc(acc, second, q.mixv);
            let a = q.life.clamp(0.0, 1.0);
            p.circle_filled(q.pos, q.size * 3.2, alpha(c, a * 0.07));
            p.circle_filled(q.pos, q.size, alpha(c, a * 0.9));
        }
        // a soft floor glow that breathes with the bass
        let g = Rect::from_min_max(Pos2::new(area.left(), area.bottom() - 10.0 - bass * 26.0), area.right_bottom());
        let n = 6;
        for i in 0..n {
            let t = i as f32 / n as f32;
            let r = Rect::from_min_max(Pos2::new(g.left(), g.top() + g.height() * t), Pos2::new(g.right(), g.top() + g.height() * (t + 1.0 / n as f32)));
            p.rect_filled(r, 0.0, alpha(acc, 0.05 + 0.11 * t * (0.4 + bass)));
        }
    });
}

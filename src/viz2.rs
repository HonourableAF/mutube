//! Extra visualizer style that needs more than the FFT bars: the oscilloscope waveform.
//! State lives in a UI-thread local so the existing `spectrum()` call sites do not need new parameters.

use eframe::egui::{epaint::PathStroke, Color32, Painter, Pos2, Rect, Shape, Stroke};
use std::cell::RefCell;

pub const STYLE_NAMES: &[&str] = &["Spectrum", "Bars", "Mirror", "LED", "Glow", "Circle", "Waveform"];

/// Samples drawn per frame, and how many are kept so a stable trigger point can be found.
const SHOW: usize = 768;
const KEEP: usize = 1536;

#[derive(Default)]
struct St {
    wave: Vec<f32>,
    beat: f32,
    second: Option<Color32>,
    /// Slowly-releasing peak level, so the waveform keeps its size when the volume slider moves.
    peak: f32,
}

thread_local! {
    static ST: RefCell<St> = RefCell::new(St::default());
}

/// Call once per frame with the latest mono samples and the current beat pulse (0..1).
pub fn feed(wave: &[f32], beat: f32, second: Color32) {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.beat = beat;
        s.second = Some(second);
        s.wave.clear();
        let n = wave.len();
        s.wave.extend_from_slice(&wave[n.saturating_sub(KEEP)..]);
        let frame_peak = s.wave.iter().fold(0.0f32, |m, &x| if x.is_finite() { m.max(x.abs()) } else { m });
        s.peak = frame_peak.max(s.peak * 0.995);
    });
}

/// Call each frame while nothing is playing: the line settles to flat like the spectrum bars do,
/// instead of freezing on the last frame.
pub fn decay() {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        for x in s.wave.iter_mut() {
            *x *= 0.8;
        }
        s.peak *= 0.98;
        s.beat = 0.0;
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

/// Where the drawn window starts: the first rising zero crossing that still leaves a full window after it,
/// or the latest window when there is none (silence, DC offset).
fn trigger(w: &[f32]) -> usize {
    let n = w.len();
    if n <= SHOW {
        return 0;
    }
    (1..n - SHOW).find(|&i| w[i - 1] <= 0.0 && w[i] > 0.0).unwrap_or(n - SHOW)
}

/// Oscilloscope line with a soft glow. The window starts at a rising zero crossing (a scope "trigger"), so a
/// steady tone holds still instead of scrolling, and the height is auto-levelled so it ignores the volume slider.
pub fn waveform(p: &Painter, area: Rect, acc: Color32, second: Color32) {
    ST.with(|s| {
        let s = s.borrow();
        let n = s.wave.len();
        if n < SHOW / 2 {
            p.line_segment([area.left_center(), area.right_center()], Stroke::new(2.0, alpha(acc, 0.6)));
            return;
        }
        let start = trigger(&s.wave);
        let w = &s.wave[start..(start + SHOW).min(n)];
        let m = w.len();
        let gain = (0.95 / s.peak.max(0.08)).min(12.0);
        let pts = 180usize;
        let step = (m as f32 / pts as f32).max(1.0);
        let mid = area.center().y;
        let amp = area.height() * 0.46 * (1.0 + s.beat * 0.12);
        let mut v: Vec<Pos2> = Vec::with_capacity(pts);
        let mut prev = 0.0;
        for i in 0..pts {
            let a = ((i as f32 * step) as usize).min(m.saturating_sub(1));
            let b = (((i + 1) as f32 * step) as usize).min(m);
            let mean = if b > a { w[a..b].iter().sum::<f32>() / (b - a) as f32 } else { 0.0 };
            let mean = if mean.is_finite() { mean } else { 0.0 };
            prev = prev * 0.45 + mean * 0.55; // light smoothing
            let edge = (i as f32 / (pts - 1) as f32 * std::f32::consts::PI).sin().max(0.0).powf(0.6);
            let y = mid - (prev * gain).clamp(-1.0, 1.0) * amp * edge;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, phase: f32, n: usize) -> Vec<f32> {
        (0..n).map(|k| 0.5 * (std::f32::consts::TAU * freq * k as f32 / 44100.0 + phase).sin()).collect()
    }

    #[test]
    fn trigger_locks_to_a_rising_zero_crossing_for_any_phase() {
        for p in 0..16 {
            let w = sine(200.0, p as f32 * 0.4, KEEP);
            let s = trigger(&w);
            assert!(s >= 1 && w[s - 1] <= 0.0 && w[s] > 0.0, "phase {p}: start {s} is not a rising crossing");
            assert!(s < 230, "phase {p}: start {s} is more than one period (220 samples) in");
        }
    }

    #[test]
    fn trigger_uses_the_latest_window_when_there_is_no_crossing() {
        assert_eq!(trigger(&vec![0.3; KEEP]), KEEP - SHOW);
        assert_eq!(trigger(&vec![0.0; 100]), 0);
    }

    #[test]
    fn waveform_settles_to_flat_after_playback_stops() {
        feed(&sine(300.0, 0.0, KEEP), 0.5, Color32::WHITE);
        for _ in 0..40 {
            decay();
        }
        ST.with(|s| {
            let s = s.borrow();
            assert!(s.wave.iter().all(|x| x.abs() < 1e-3));
            assert_eq!(s.beat, 0.0);
        });
    }

    #[test]
    fn non_finite_samples_do_not_poison_the_level() {
        let mut w = sine(300.0, 0.0, KEEP);
        w[10] = f32::NAN;
        feed(&w, 0.0, Color32::WHITE);
        ST.with(|s| assert!(s.borrow().peak.is_finite()));
    }
}

//! Visual-effects state: smoothed accent colours, beat pulse, backdrop cross-fade and tab transition.

use crate::theme::Rgb;
use crate::thumbs::Palette;
use eframe::egui::TextureHandle;

pub struct Fx {
    pub acc: Rgb,
    pub second: Rgb,
    pub dark: Rgb,
    inited: bool,
    /// 0..1 pulse, jumps to 1 on a detected beat and decays.
    pub beat: f32,
    bass_avg: f32,
    since_beat: f32,
    /// Backdrop cross-fade between the previous and the current cover.
    pub bd_key: String,
    pub bd_cur: Option<TextureHandle>,
    pub bd_prev: Option<TextureHandle>,
    pub bd_t: f32,
    /// Tab transition 0..1.
    pub tab_t: f32,
    /// Fine animated time in seconds (for shimmer / skeletons).
    pub time: f32,
}

impl Default for Fx {
    fn default() -> Self {
        Self {
            acc: [167, 139, 250],
            second: [96, 165, 250],
            dark: [20, 20, 30],
            inited: false,
            beat: 0.0,
            bass_avg: 0.0,
            since_beat: 1.0,
            bd_key: String::new(),
            bd_cur: None,
            bd_prev: None,
            bd_t: 1.0,
            tab_t: 1.0,
            time: 0.0,
        }
    }
}

fn lerp(a: Rgb, b: Rgb, k: f32) -> Rgb {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

impl Fx {
    /// Returns true while something is still animating (caller keeps repainting).
    pub fn update(&mut self, dt: f32, target: Rgb, pal: Option<Palette>, bars: &[f32], playing: bool) -> bool {
        let dt = dt.clamp(0.0, 0.1);
        self.time += dt;
        let (t2, td) = match pal {
            Some(p) => (p.second, p.dark),
            None => (target, [(target[0] as f32 * 0.2) as u8, (target[1] as f32 * 0.2) as u8, (target[2] as f32 * 0.2) as u8]),
        };
        let mut busy = false;
        if !self.inited {
            self.acc = target;
            self.second = t2;
            self.dark = td;
            self.inited = true;
        } else if self.acc != target || self.second != t2 || self.dark != td {
            let k = 1.0 - (-dt * 5.0).exp();
            let step = |cur: Rgb, tg: Rgb| {
                let n = lerp(cur, tg, k);
                // lerp can stall one unit short because of rounding: snap when close
                if n == cur && cur != tg { tg } else { n }
            };
            self.acc = step(self.acc, target);
            self.second = step(self.second, t2);
            self.dark = step(self.dark, td);
            busy = true;
        }
        // beat detection: bass energy jumps above its slow moving average
        let bass = if bars.len() >= 5 { bars[..5].iter().sum::<f32>() / 5.0 } else { 0.0 };
        self.since_beat += dt;
        if playing {
            if bass > self.bass_avg * 1.22 + 0.05 && self.since_beat > 0.17 {
                self.beat = 1.0;
                self.since_beat = 0.0;
            }
            self.bass_avg += (bass - self.bass_avg) * (1.0 - (-dt * 2.5).exp());
        }
        self.beat *= (-dt * 6.5).exp();
        if self.beat < 0.003 {
            self.beat = 0.0;
        } else {
            busy = true;
        }
        if self.bd_t < 1.0 {
            self.bd_t = (self.bd_t + dt / 0.7).min(1.0);
            busy = true;
        }
        if self.tab_t < 1.0 {
            self.tab_t = (self.tab_t + dt / 0.22).min(1.0);
            busy = true;
        }
        busy
    }

    /// Feed the blurred cover of the current track; starts a cross-fade when it changes.
    pub fn set_backdrop(&mut self, key: &str, tex: Option<TextureHandle>) {
        if tex.is_none() || key == self.bd_key {
            return;
        }
        self.bd_prev = self.bd_cur.take();
        self.bd_cur = tex;
        self.bd_key = key.to_string();
        self.bd_t = if self.bd_prev.is_some() { 0.0 } else { 0.0 };
    }

    pub fn tab_changed(&mut self) {
        self.tab_t = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_glides_to_target_and_settles() {
        let mut f = Fx::default();
        f.update(0.016, [10, 10, 10], None, &[], false);
        assert_eq!(f.acc, [10, 10, 10]); // first value is adopted instantly
        for _ in 0..200 {
            f.update(0.016, [250, 100, 0], None, &[], false);
        }
        assert_eq!(f.acc, [250, 100, 0]);
    }

    #[test]
    fn beat_fires_on_bass_jump_and_decays() {
        let mut f = Fx::default();
        let quiet = [0.05f32; 8];
        for _ in 0..60 {
            f.update(0.016, [1, 2, 3], None, &quiet, true);
        }
        assert_eq!(f.beat, 0.0);
        f.update(0.016, [1, 2, 3], None, &[0.9; 8], true);
        assert!(f.beat > 0.9);
        for _ in 0..120 {
            f.update(0.016, [1, 2, 3], None, &[0.9; 8], true);
        }
        // sustained loud level is not a beat: pulse has decayed
        assert!(f.beat < 0.2, "{}", f.beat);
    }
}

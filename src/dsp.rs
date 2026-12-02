//! Audio processing: 10-band graphic equalizer + automatic volume levelling + soft limiter.
//! Sits between the decoder/stream and the visualizer tap, so everything you see and hear is processed.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

pub const BANDS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const BAND_LABELS: [&str; 10] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
const Q: f32 = 1.41;

/// Target loudness for levelling (RMS, about -16 dBFS).
const TARGET_RMS: f32 = 0.158;

/// Settings shared between the UI and the audio thread (lock-free).
pub struct DspShared {
    pub eq_on: AtomicBool,
    pub level_on: AtomicBool,
    gains: [AtomicU32; 10],
    preamp: AtomicU32,
    /// Current levelling gain in dB (for display).
    gain_db: AtomicU32,
    version: AtomicU32,
    /// Master fade (used by the sleep timer): target gain 0..1 and the ramp time in seconds.
    master_target: AtomicU32,
    master_secs: AtomicU32,
}

fn fl(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Relaxed))
}

impl DspShared {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            eq_on: AtomicBool::new(false),
            level_on: AtomicBool::new(false),
            gains: std::array::from_fn(|_| AtomicU32::new(0f32.to_bits())),
            preamp: AtomicU32::new(0f32.to_bits()),
            gain_db: AtomicU32::new(0f32.to_bits()),
            version: AtomicU32::new(1),
            master_target: AtomicU32::new(1f32.to_bits()),
            master_secs: AtomicU32::new(0f32.to_bits()),
        })
    }

    /// Fade the whole output to `target` (0..1) over `secs` seconds.
    pub fn fade_master(&self, target: f32, secs: f32) {
        self.master_secs.store(secs.max(0.0).to_bits(), Relaxed);
        self.master_target.store(target.clamp(0.0, 1.0).to_bits(), Relaxed);
    }
    #[allow(dead_code)]
    pub fn master_target(&self) -> f32 {
        fl(&self.master_target)
    }

    pub fn set(&self, eq_on: bool, level_on: bool, gains: &[f32; 10], preamp: f32) {
        self.eq_on.store(eq_on, Relaxed);
        self.level_on.store(level_on, Relaxed);
        for (a, g) in self.gains.iter().zip(gains) {
            a.store(g.clamp(-12.0, 12.0).to_bits(), Relaxed);
        }
        self.preamp.store(preamp.clamp(-12.0, 12.0).to_bits(), Relaxed);
        self.version.fetch_add(1, Relaxed);
    }

    pub fn level_gain_db(&self) -> f32 {
        fl(&self.gain_db)
    }
}

#[derive(Clone, Copy)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    identity: bool,
}

impl Biquad {
    const ID: Biquad = Biquad { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, identity: true };

    /// RBJ cookbook peaking EQ.
    fn peaking(fs: f32, f0: f32, q: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.05 || f0 >= fs * 0.46 {
            return Self::ID;
        }
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * f0 / fs;
        let alpha = w0.sin() / (2.0 * q);
        let cw = w0.cos();
        let a0 = 1.0 + alpha / a;
        Biquad {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cw) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cw) / a0,
            a2: (1.0 - alpha / a) / a0,
            identity: false,
        }
    }

    /// Magnitude response in dB at frequency `f`.
    fn mag_db(&self, fs: f32, f: f32) -> f32 {
        let w = 2.0 * std::f32::consts::PI * f / fs;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let (nr, ni) = (self.b0 + self.b1 * c1 + self.b2 * c2, -(self.b1 * s1 + self.b2 * s2));
        let (dr, di) = (1.0 + self.a1 * c1 + self.a2 * c2, -(self.a1 * s1 + self.a2 * s2));
        let num = (nr * nr + ni * ni).max(1e-12);
        let den = (dr * dr + di * di).max(1e-12);
        10.0 * (num / den).log10()
    }
}

#[derive(Clone, Copy, Default)]
struct State {
    z1: f32,
    z2: f32,
}

fn run(b: &Biquad, s: &mut State, x: f32) -> f32 {
    let y = b.b0 * x + s.z1;
    s.z1 = b.b1 * x - b.a1 * y + s.z2;
    s.z2 = b.b2 * x - b.a2 * y;
    y
}

/// Combined EQ curve (dB) at `f` Hz for the UI graph (44.1 kHz reference).
pub fn response_db(gains: &[f32; 10], preamp: f32, f: f32) -> f32 {
    let fs = 44100.0;
    let mut db = preamp;
    for (g, f0) in gains.iter().zip(BANDS) {
        db += Biquad::peaking(fs, f0, Q, *g).mag_db(fs, f);
    }
    db
}

fn soft_clip(y: f32) -> f32 {
    let a = y.abs();
    if a <= 0.92 {
        y
    } else {
        y.signum() * (0.92 + 0.08 * ((a - 0.92) / 0.08).tanh())
    }
}

pub struct Dsp<S: Source> {
    inner: S,
    shared: Arc<DspShared>,
    ch: usize,
    fs: f32,
    filters: [Biquad; 10],
    states: Vec<[State; 10]>,
    eq_active: bool,
    preamp: f32,
    level_on: bool,
    seen: u32,
    // levelling
    pow: f32,
    gain: f32,
    acc: f32,
    frames: u64,
    ch_i: usize,
    master: f32,
}

impl<S: Source> Dsp<S> {
    pub fn new(inner: S, shared: Arc<DspShared>) -> Self {
        let ch = inner.channels().get() as usize;
        let fs = inner.sample_rate().get() as f32;
        let mut d = Dsp {
            inner,
            shared,
            ch: ch.max(1),
            fs,
            filters: [Biquad::ID; 10],
            states: vec![[State::default(); 10]; ch.max(1)],
            eq_active: false,
            preamp: 1.0,
            level_on: false,
            seen: 0,
            pow: 0.0,
            gain: 1.0,
            acc: 0.0,
            frames: 0,
            ch_i: 0,
            master: 1.0,
        };
        d.master = fl(&d.shared.master_target);
        d.refresh();
        d
    }

    fn refresh(&mut self) {
        let v = self.shared.version.load(Relaxed);
        if v == self.seen {
            return;
        }
        self.seen = v;
        self.level_on = self.shared.level_on.load(Relaxed);
        let on = self.shared.eq_on.load(Relaxed);
        let pre = fl(&self.shared.preamp);
        let mut any = pre.abs() > 0.05;
        for i in 0..10 {
            let g = fl(&self.shared.gains[i]);
            self.filters[i] = Biquad::peaking(self.fs, BANDS[i], Q, g);
            any |= !self.filters[i].identity;
        }
        self.eq_active = on && any;
        self.preamp = 10f32.powf(pre / 20.0);
        if !self.level_on {
            self.gain = 1.0;
            self.pow = 0.0;
        }
    }

    fn level_step(&mut self, frame_power: f32) {
        self.frames += 1;
        // time constant grows from 0.3 s to 2.5 s so a new track is judged quickly
        let secs = self.frames as f32 / self.fs;
        let tc = (0.3 + secs * 0.8).min(2.5);
        let alpha = 1.0 / (self.fs * tc);
        self.pow += alpha * (frame_power - self.pow);
        if self.frames % 256 == 0 {
            let rms = self.pow.sqrt();
            if rms > 1e-3 {
                let desired = (TARGET_RMS / rms).clamp(0.3, 4.0);
                let rate = if desired < self.gain { 0.03 } else { 0.004 };
                self.gain += (desired - self.gain) * rate;
            }
            if self.frames % 4096 == 0 {
                self.shared.gain_db.store((20.0 * self.gain.log10()).to_bits(), Relaxed);
            }
        }
    }
}

impl<S: Source> Iterator for Dsp<S> {
    type Item = Sample;
    fn next(&mut self) -> Option<Sample> {
        let x = self.inner.next()?;
        let c = self.ch_i;
        self.ch_i = (c + 1) % self.ch;
        if c == 0 && self.frames % 1024 == 0 {
            self.refresh();
        }
        let mut y = x;
        if self.eq_active {
            y *= self.preamp;
            for b in 0..10 {
                if !self.filters[b].identity {
                    y = run(&self.filters[b], &mut self.states[c][b], y);
                }
            }
        }
        if self.level_on {
            self.acc += y * y;
            if c + 1 == self.ch {
                let p = self.acc / self.ch as f32;
                self.acc = 0.0;
                self.level_step(p);
            }
            y *= self.gain;
        } else if c + 1 == self.ch {
            self.frames += 1;
        }
        let mt = fl(&self.shared.master_target);
        if self.master != mt {
            let secs = fl(&self.shared.master_secs);
            let step = if secs <= 0.0 { 1.0 } else { 1.0 / (secs * self.fs * self.ch as f32) };
            self.master = if self.master < mt { (self.master + step).min(mt) } else { (self.master - step).max(mt) };
        }
        Some(soft_clip(y * self.master))
    }
}

impl<S: Source> Source for Dsp<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }
    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }
    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.states.iter_mut().for_each(|s| *s = [State::default(); 10]);
        self.inner.try_seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sine {
        f: f32,
        amp: f32,
        n: u64,
        len: u64,
    }
    impl Iterator for Sine {
        type Item = Sample;
        fn next(&mut self) -> Option<Sample> {
            if self.n >= self.len * 2 {
                return None;
            }
            let frame = self.n / 2;
            self.n += 1;
            Some(self.amp * (2.0 * std::f32::consts::PI * self.f * frame as f32 / 44100.0).sin())
        }
    }
    impl Source for Sine {
        fn current_span_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> ChannelCount {
            ChannelCount::new(2).unwrap()
        }
        fn sample_rate(&self) -> SampleRate {
            SampleRate::new(44100).unwrap()
        }
        fn total_duration(&self) -> Option<Duration> {
            None
        }
        fn try_seek(&mut self, _: Duration) -> Result<(), SeekError> {
            Err(SeekError::NotSupported { underlying_source: "Sine" })
        }
    }

    fn rms_tail(f: f32, amp: f32, secs: f32, shared: Arc<DspShared>) -> f32 {
        let len = (44100.0 * secs) as u64;
        let out: Vec<f32> = Dsp::new(Sine { f, amp, n: 0, len }, shared).collect();
        let tail = &out[out.len() - 88200..];
        (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt()
    }

    #[test]
    fn flat_eq_is_transparent() {
        let s = DspShared::new();
        s.set(true, false, &[0.0; 10], 0.0);
        let r = rms_tail(1000.0, 0.5, 1.5, s);
        assert!((r - 0.5 / 2f32.sqrt()).abs() < 0.01, "rms {r}");
    }

    #[test]
    fn peaking_band_boosts_its_frequency_only() {
        let s = DspShared::new();
        let mut g = [0.0; 10];
        g[5] = 12.0; // 1 kHz
        s.set(true, false, &g, 0.0);
        let at_1k = rms_tail(1000.0, 0.1, 1.5, s.clone());
        let at_100 = rms_tail(100.0, 0.1, 1.5, s.clone());
        let base = 0.1 / 2f32.sqrt();
        assert!((at_1k / base - 3.98).abs() < 0.35, "1k gain {}", at_1k / base); // +12 dB = x3.98
        assert!((at_100 / base - 1.0).abs() < 0.1, "100 Hz gain {}", at_100 / base);
        // the UI curve agrees
        assert!((response_db(&g, 0.0, 1000.0) - 12.0).abs() < 0.5);
        assert!(response_db(&g, 0.0, 60.0).abs() < 1.0);
    }

    #[test]
    fn levelling_pulls_quiet_up_and_loud_down() {
        let s = DspShared::new();
        s.set(false, true, &[0.0; 10], 0.0);
        let target = TARGET_RMS;
        let quiet = rms_tail(440.0, 0.1, 14.0, s.clone());
        let loud = rms_tail(440.0, 0.5, 14.0, s.clone());
        assert!((quiet / target - 1.0).abs() < 0.2, "quiet -> {quiet}");
        assert!((loud / target - 1.0).abs() < 0.2, "loud -> {loud}");
        // and it never clips
        let hot = rms_tail(440.0, 1.4, 6.0, s);
        assert!(hot < 0.93);
    }
}

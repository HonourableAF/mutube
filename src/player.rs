//! Audio engine: rodio sinks + a sample tap that feeds the visualizer.
//!
//! * **Gapless**: the next track is appended to the *same* sink before the current one ends, so rodio's
//!   queue switches sources with no gap (and `len()` dropping tells us the switch happened).
//! * **Crossfade**: the next track starts on a *second* sink with a fade-in while the old sink fades out.
//! * Every source passes through a per-source `Gain` ramp (click-free starts, crossfades, fades).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rodio::source::SeekError;
use rodio::{ChannelCount, Decoder, DeviceSinkBuilder, MixerDeviceSink, Player as RPlayer, Sample, SampleRate, Source};

use crate::pcm::PcmStream;

pub const TAP_LEN: usize = 2048;

/// Something ready to be played, prepared off the UI thread.
pub enum Prepared {
    File(PathBuf),
    Pcm(PcmStream),
}

// ───────────────────────── gain ramp ─────────────────────────

/// Shared control for one source's gain ramp.
pub struct GainCtl {
    target: AtomicU32,
    secs: AtomicU32,
}

impl GainCtl {
    pub fn new(target: f32) -> Arc<Self> {
        Arc::new(Self { target: AtomicU32::new(target.to_bits()), secs: AtomicU32::new(0f32.to_bits()) })
    }
    /// Ramp to `target` over `secs` (0 = jump).
    pub fn fade_to(&self, target: f32, secs: f32) {
        self.secs.store(secs.max(0.0).to_bits(), Ordering::Relaxed);
        self.target.store(target.to_bits(), Ordering::Relaxed);
    }
}

struct Gain<S: Source> {
    inner: S,
    ctl: Arc<GainCtl>,
    cur: f32,
    tgt: f32,
    step: f32,
    rate: f32,
}

impl<S: Source> Gain<S> {
    /// `init` is the gain of the very first sample (0 for a fade-in, 1 for a normal start).
    fn new(inner: S, ctl: Arc<GainCtl>, init: f32) -> Self {
        let rate = inner.sample_rate().get() as f32 * inner.channels().get() as f32;
        Self { inner, ctl, cur: init, tgt: init, step: 1.0, rate }
    }
}

impl<S: Source> Iterator for Gain<S> {
    type Item = Sample;
    #[inline]
    fn next(&mut self) -> Option<Sample> {
        let s = self.inner.next()?;
        let t = f32::from_bits(self.ctl.target.load(Ordering::Relaxed));
        if t != self.tgt {
            self.tgt = t;
            let secs = f32::from_bits(self.ctl.secs.load(Ordering::Relaxed));
            self.step = if secs <= 0.0 { f32::INFINITY } else { 1.0 / (secs * self.rate) };
        }
        if self.cur != self.tgt {
            self.cur = if self.cur < self.tgt { (self.cur + self.step).min(self.tgt) } else { (self.cur - self.step).max(self.tgt) };
        }
        Some(s * self.cur)
    }
}

impl<S: Source> Source for Gain<S> {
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
        self.inner.try_seek(pos)
    }
}

// ───────────────────────── visualizer tap ─────────────────────────

struct Tap<S: Source> {
    inner: S,
    buf: Arc<Mutex<Vec<f32>>>,
    local: Vec<f32>,
    ch: usize,
    n: usize,
}

impl<S: Source> Tap<S> {
    fn new(inner: S, buf: Arc<Mutex<Vec<f32>>>, rate: &AtomicU32) -> Self {
        let ch = inner.channels().get() as usize;
        rate.store(inner.sample_rate().get(), Ordering::Relaxed);
        Self { inner, buf, local: Vec::with_capacity(256), ch: ch.max(1), n: 0 }
    }
}

impl<S: Source> Iterator for Tap<S> {
    type Item = Sample;
    fn next(&mut self) -> Option<Sample> {
        let s = self.inner.next()?;
        if self.n % self.ch == 0 {
            self.local.push(s);
            if self.local.len() >= 256 {
                if let Ok(mut b) = self.buf.lock() {
                    b.extend_from_slice(&self.local);
                    let len = b.len();
                    if len > TAP_LEN {
                        b.drain(0..len - TAP_LEN);
                    }
                }
                self.local.clear();
            }
        }
        self.n = self.n.wrapping_add(1);
        Some(s)
    }
}

impl<S: Source> Source for Tap<S> {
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
        self.inner.try_seek(pos)
    }
}

// ───────────────────────── player ─────────────────────────

pub struct Player {
    stream: MixerDeviceSink,
    sink: RPlayer,
    /// Old sinks that are fading out after a crossfade (dropped once silent).
    fading: RefCell<Vec<(RPlayer, Instant)>>,
    buf: Arc<Mutex<Vec<f32>>>,
    tap_rate: Arc<AtomicU32>,
    volume: f32,
    /// Seconds into the track at which the *playing* source began (non-zero after a seek restart).
    base: Cell<f32>,
    dsp: Arc<crate::dsp::DspShared>,
    /// One ramp control per source in `sink` (front = the one playing).
    ctls: RefCell<VecDeque<Arc<GainCtl>>>,
    /// A next source has been appended behind the playing one (gapless).
    queued: Cell<bool>,
    /// Set when the sink moved on to the appended source; consumed by `take_advanced`.
    advanced: Cell<bool>,
    buffering: RefCell<Option<Arc<AtomicBool>>>,
    paused: Cell<bool>,
}

fn open_decoder(path: &Path, start: f32) -> Result<(Decoder<std::io::BufReader<File>>, f32), String> {
    let open = || -> Result<Decoder<std::io::BufReader<File>>, String> {
        let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Decoder::try_from(file).map_err(|e| format!("cannot decode: {e}"))
    };
    let mut dec = open()?;
    if start > 0.05 {
        if dec.try_seek(Duration::from_secs_f32(start)).is_ok() {
            return Ok((dec, start));
        }
        // some formats can't seek: play from the start rather than hang at a wrong position
        dec = open()?;
    }
    Ok((dec, 0.0))
}

impl Player {
    pub fn new(volume: f32) -> Result<Self, String> {
        let mut stream = DeviceSinkBuilder::open_default_sink().map_err(|e| format!("audio output: {e}"))?;
        stream.log_on_drop(false);
        let sink = RPlayer::connect_new(stream.mixer());
        sink.set_volume(volume);
        Ok(Self {
            stream,
            sink,
            fading: RefCell::new(Vec::new()),
            buf: Arc::new(Mutex::new(Vec::new())),
            tap_rate: Arc::new(AtomicU32::new(44100)),
            volume,
            base: Cell::new(0.0),
            dsp: crate::dsp::DspShared::new(),
            ctls: RefCell::new(VecDeque::new()),
            queued: Cell::new(false),
            advanced: Cell::new(false),
            buffering: RefCell::new(None),
            paused: Cell::new(false),
        })
    }

    fn wrap<S: Source + Send + 'static>(&self, src: S, ctl: Arc<GainCtl>, init: f32) -> impl Source + Send + 'static {
        Tap::new(Gain::new(crate::dsp::Dsp::new(src, self.dsp.clone()), ctl, init), self.buf.clone(), &self.tap_rate)
    }

    fn fresh_sink(&mut self) {
        self.sink = RPlayer::connect_new(self.stream.mixer());
        self.sink.set_volume(self.volume);
        if !self.paused.get() {
            self.sink.play();
        }
    }

    fn silence_old(&mut self) {
        self.sink.stop();
        for (s, _) in self.fading.borrow_mut().drain(..) {
            s.stop();
        }
        self.ctls.borrow_mut().clear();
        self.queued.set(false);
        self.advanced.set(false);
    }

    /// Start `p` right now (replacing whatever plays). `start` = offset into the track, `fade_in` seconds (0 = none).
    pub fn start_prepared(&mut self, p: Prepared, start: f32, fade_in: f32) -> Result<(), String> {
        match p {
            Prepared::File(path) => {
                let (dec, base) = open_decoder(&path, start)?;
                self.start_source(dec, base, fade_in);
            }
            Prepared::Pcm(s) => {
                *self.buffering.borrow_mut() = Some(s.buffering.clone());
                self.start_source(s, start, fade_in);
            }
        }
        Ok(())
    }

    fn start_source<S: Source + Send + 'static>(&mut self, src: S, base: f32, fade_in: f32) {
        self.silence_old();
        self.paused.set(false);
        self.fresh_sink();
        if let Ok(mut b) = self.buf.lock() {
            b.clear();
        }
        let ctl = GainCtl::new(1.0);
        let init = if fade_in > 0.0 {
            ctl.fade_to(1.0, fade_in);
            0.0
        } else {
            1.0
        };
        self.sink.append(self.wrap(src, ctl.clone(), init));
        self.ctls.borrow_mut().push_back(ctl);
        self.base.set(base);
    }

    pub fn play_file(&mut self, path: &Path) -> Result<(), String> {
        self.start_prepared(Prepared::File(path.to_path_buf()), 0.0, 0.0)
    }

    /// Open a local file and start playback at `start` seconds (seek = re-open + decoder seek).
    pub fn play_file_at(&mut self, path: &Path, start: f32) -> Result<(), String> {
        self.start_prepared(Prepared::File(path.to_path_buf()), start, 0.0)
    }

    /// Play an ffmpeg PCM stream that begins `base` seconds into the track.
    pub fn play_pcm(&mut self, stream: PcmStream, base: f32, fade_in: f32) {
        let _ = self.start_prepared(Prepared::Pcm(stream), base, fade_in);
    }

    /// Gapless: queue `p` behind the playing source on the same sink. Returns false if it could not be queued.
    pub fn append_next(&mut self, p: Prepared) -> bool {
        if self.queued.get() || self.sink.empty() {
            return false;
        }
        let ctl = GainCtl::new(1.0);
        match p {
            Prepared::File(path) => match open_decoder(&path, 0.0) {
                Ok((dec, _)) => self.sink.append(self.wrap(dec, ctl.clone(), 1.0)),
                Err(_) => return false,
            },
            Prepared::Pcm(s) => {
                *self.buffering.borrow_mut() = Some(s.buffering.clone());
                self.sink.append(self.wrap(s, ctl.clone(), 1.0));
            }
        }
        self.ctls.borrow_mut().push_back(ctl);
        self.queued.set(true);
        true
    }

    /// Crossfade: fade the playing source out while `p` fades in on a second sink.
    pub fn crossfade_to(&mut self, p: Prepared, secs: f32) -> bool {
        let secs = secs.max(0.2);
        let (src_file, src_pcm) = match p {
            Prepared::File(path) => match open_decoder(&path, 0.0) {
                Ok((d, _)) => (Some(d), None),
                Err(_) => return false,
            },
            Prepared::Pcm(s) => (None, Some(s)),
        };
        if let Some(c) = self.ctls.borrow().front() {
            c.fade_to(0.0, secs);
        }
        let old = std::mem::replace(&mut self.sink, RPlayer::connect_new(self.stream.mixer()));
        self.fading.borrow_mut().push((old, Instant::now() + Duration::from_secs_f32(secs + 0.4)));
        self.sink.set_volume(self.volume);
        self.sink.play();
        self.ctls.borrow_mut().clear();
        self.queued.set(false);
        let ctl = GainCtl::new(1.0);
        ctl.fade_to(1.0, secs);
        if let Some(d) = src_file {
            self.sink.append(self.wrap(d, ctl.clone(), 0.0));
        }
        if let Some(s) = src_pcm {
            *self.buffering.borrow_mut() = Some(s.buffering.clone());
            self.sink.append(self.wrap(s, ctl.clone(), 0.0));
        }
        self.ctls.borrow_mut().push_back(ctl);
        self.base.set(0.0);
        self.advanced.set(true);
        true
    }

    /// Detect the gapless hand-over and retire faded-out sinks. Cheap; called from `pos()`.
    pub fn poll(&self) {
        if self.queued.get() && self.sink.len() <= 1 {
            self.queued.set(false);
            self.base.set(0.0);
            self.ctls.borrow_mut().pop_front();
            self.advanced.set(true);
        }
        let now = Instant::now();
        self.fading.borrow_mut().retain(|(s, t)| {
            if *t <= now {
                s.stop();
                false
            } else {
                true
            }
        });
    }

    /// True once after the player moved on to the next track by itself (gapless or crossfade).
    pub fn take_advanced(&self) -> bool {
        self.poll();
        self.advanced.replace(false)
    }

    pub fn has_queued_next(&self) -> bool {
        self.queued.get()
    }

    /// Equalizer / levelling / master-fade settings shared with the audio thread.
    pub fn dsp(&self) -> Arc<crate::dsp::DspShared> {
        self.dsp.clone()
    }

    pub fn stop(&mut self) {
        self.silence_old();
        self.fresh_sink();
        self.base.set(0.0);
    }

    pub fn pause(&self) {
        self.paused.set(true);
        self.sink.pause();
        for (s, _) in self.fading.borrow().iter() {
            s.pause();
        }
    }
    pub fn resume(&self) {
        self.paused.set(false);
        self.sink.play();
        for (s, _) in self.fading.borrow().iter() {
            s.play();
        }
    }
    /// The sink has nothing left to play.
    pub fn finished(&self) -> bool {
        self.sink.empty()
    }
    pub fn pos(&self) -> f32 {
        self.poll();
        self.base.get() + self.sink.get_pos().as_secs_f32()
    }
    /// True while a network stream is starved of data.
    pub fn buffering(&self) -> bool {
        self.buffering.borrow().as_ref().map(|b| b.load(Ordering::Relaxed)).unwrap_or(false)
    }
    /// Prefer play_file_at for local seeks. Kept for any residual callers.
    pub fn seek(&self, secs: f32) {
        let _ = self.sink.try_seek(Duration::from_secs_f32(secs.max(0.0)));
    }
    pub fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 1.5);
        self.sink.set_volume(self.volume);
        for (s, _) in self.fading.borrow().iter() {
            s.set_volume(self.volume);
        }
    }
    /// Latest mono samples (up to TAP_LEN) and their sample rate, for the visualizer.
    pub fn snapshot(&self) -> (Vec<f32>, f32) {
        let v = self.buf.lock().map(|b| b.clone()).unwrap_or_default();
        (v, self.tap_rate.load(Ordering::Relaxed) as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Const {
        left: usize,
        v: f32,
    }
    impl Iterator for Const {
        type Item = Sample;
        fn next(&mut self) -> Option<Sample> {
            if self.left == 0 {
                return None;
            }
            self.left -= 1;
            Some(self.v)
        }
    }
    impl Source for Const {
        fn current_span_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> ChannelCount {
            ChannelCount::new(1).unwrap()
        }
        fn sample_rate(&self) -> SampleRate {
            SampleRate::new(1000).unwrap()
        }
        fn total_duration(&self) -> Option<Duration> {
            None
        }
        fn try_seek(&mut self, _: Duration) -> Result<(), SeekError> {
            Err(SeekError::NotSupported { underlying_source: "Const" })
        }
    }

    #[test]
    fn gain_ramps_linearly_and_jumps() {
        // 1 kHz mono, 1 s ramp => 1000 samples from 0 to 1
        let ctl = GainCtl::new(1.0);
        ctl.fade_to(1.0, 1.0);
        let g = Gain::new(Const { left: 2000, v: 1.0 }, ctl, 0.0);
        let v: Vec<f32> = g.collect();
        assert!(v[0] < 0.01 && (v[500] - 0.5).abs() < 0.02, "mid {}", v[500]);
        assert!((v[1500] - 1.0).abs() < 1e-6);
        // fade out then silent
        let ctl = GainCtl::new(1.0);
        let mut g = Gain::new(Const { left: 3000, v: 1.0 }, ctl.clone(), 1.0);
        for _ in 0..100 {
            g.next();
        }
        ctl.fade_to(0.0, 0.5);
        let rest: Vec<f32> = g.collect();
        assert!(rest[10] > 0.9 && rest[250] > 0.4 && rest[250] < 0.6 && rest[900].abs() < 1e-6);
    }

    /// The gapless design relies on rodio dropping len() when the queue advances.
    #[test]
    fn rodio_queue_hands_over_without_gap() {
        let (player, mut out) = RPlayer::new();
        player.append(Const { left: 600, v: 0.5 });
        player.append(Const { left: 600, v: -0.5 });
        assert_eq!(player.len(), 2);
        let mut got = Vec::new();
        for _ in 0..1200 {
            got.push(out.next().unwrap());
        }
        assert!(got.iter().all(|&s| s.abs() > 0.4), "gap in playback");
        let first_neg = got.iter().position(|&s| s < 0.0).unwrap();
        assert!((595..=605).contains(&first_neg), "switch at {first_neg}");
        assert_eq!(player.len(), 1, "len drops when the second source starts");
    }
}

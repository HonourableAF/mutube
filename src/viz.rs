//! Tiny FFT spectrum analyzer for the visualizer (no extra deps).

/// FFT size = the player's sample tap length (TAP_LEN), ~21 Hz per bin at 44.1 kHz.
const N: usize = 2048;

pub struct Analyzer {
    pub bars: Vec<f32>,
    /// Slowly falling peak caps drawn above the bars.
    pub peaks: Vec<f32>,
    hold: Vec<u8>,
    /// Slowly-releasing loudness reference (auto gain) so loud songs don't clip into flat tops.
    level: f32,
}

impl Analyzer {
    pub fn new(n_bars: usize) -> Self {
        Self { bars: vec![0.0; n_bars], peaks: vec![0.0; n_bars], hold: vec![0; n_bars], level: 0.0 }
    }

    pub fn decay(&mut self) {
        for b in &mut self.bars {
            *b *= 0.88;
        }
        self.step_peaks();
    }

    fn step_peaks(&mut self) {
        for i in 0..self.bars.len() {
            if self.bars[i] >= self.peaks[i] {
                self.peaks[i] = self.bars[i];
                self.hold[i] = 16;
            } else if self.hold[i] > 0 {
                self.hold[i] -= 1;
            } else {
                self.peaks[i] = (self.peaks[i] - 0.02).max(self.bars[i]);
            }
        }
    }

    pub fn update(&mut self, samples: &[f32], sr: f32) {
        if samples.len() < N {
            self.decay();
            return;
        }
        let s = &samples[samples.len() - N..];
        let mut re = vec![0f32; N];
        let mut im = vec![0f32; N];
        for i in 0..N {
            let w = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (N as f32 - 1.0)).cos();
            re[i] = s[i] * w;
        }
        fft(&mut re, &mut im);

        let n_bars = self.bars.len();
        let (f_lo, f_hi) = (40.0f32, 14000.0f32);
        let sr = sr.max(8000.0);
        let bin_hz = sr / N as f32;
        let mag = |k: usize| {
            let k = k.clamp(1, N / 2 - 1);
            (re[k] * re[k] + im[k] * im[k]).sqrt()
        };
        // Bars are spaced on the mel scale: nearly log like hearing, but it flattens out below ~500 Hz. A purely
        // logarithmic scale squeezes a dozen bars into the lowest one or two FFT bins, so they all got the same
        // height and the bass showed up as flat steps.
        let mel = |f: f32| 2595.0 * (1.0 + f / 700.0).log10();
        let inv_mel = |m: f32| 700.0 * (10f32.powf(m / 2595.0) - 1.0);
        let (m_lo, m_hi) = (mel(f_lo), mel(f_hi));
        let edge = |i: usize| inv_mel(m_lo + (m_hi - m_lo) * i as f32 / n_bars as f32);
        let mut raw = vec![0f32; n_bars];
        for i in 0..n_bars {
            let (a, b) = (edge(i), edge(i + 1));
            let (ba, bb) = (a / bin_hz, b / bin_hz);
            let m = if bb - ba < 1.0 {
                // narrower than one FFT bin: interpolate between the two nearest bins instead of repeating one
                let c = 0.5 * (ba + bb);
                let k = c.floor();
                let fr = c - k;
                mag(k as usize) * (1.0 - fr) + mag(k as usize + 1) * fr
            } else {
                // rounded (not floor/ceil) edges: neighbouring bars never share a bin, so one strong bin can't
                // paint two or three bars the same height
                let lo = (ba.round() as usize).clamp(1, N / 2 - 1);
                let hi = (bb.round() as usize).clamp(lo + 1, N / 2);
                (lo..hi).map(mag).fold(0.0, f32::max)
            };
            let v = m / (N as f32 / 4.0);
            let mut db = 20.0 * (v + 1e-6).log10();
            // music falls off ~3 dB/octave: tilt so highs are visible and bass doesn't dominate
            db += 2.5 * ((a * b).sqrt() / 1000.0).log2();
            raw[i] = ((db + 66.0) / 58.0).max(0.0);
        }
        let fmax = raw.iter().cloned().fold(0.0, f32::max);
        self.level = fmax.max(self.level * 0.996);
        let scale = 0.94 / self.level.max(0.5);
        for i in 0..n_bars {
            let target = (raw[i] * scale).clamp(0.0, 1.0);
            let old = self.bars[i];
            self.bars[i] = if target > old { target * 0.6 + old * 0.4 } else { old * 0.86 };
        }
        self.step_peaks();
    }
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let ncr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = ncr;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_lands_in_expected_bar() {
        let sr = 44100.0f32;
        let samples: Vec<f32> =
            (0..2048).map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / sr).sin() * 0.8).collect();
        let mut a = Analyzer::new(40);
        for _ in 0..10 {
            a.update(&samples, 44100.0);
        }
        let (peak, _) = a.bars.iter().enumerate().max_by(|x, y| x.1.total_cmp(y.1)).unwrap();
        // 1 kHz on the mel scale 40Hz..14kHz over 40 bars => bar ~ 40 * (1000 - 62.6) / (3431 - 62.6) = ~11
        assert!((10..=12).contains(&peak), "peak bar was {peak}");
        assert!(a.bars[peak] > 0.5);
    }

    #[test]
    fn low_bars_are_not_flat_steps() {
        // broadband noise: every FFT bin differs, so neighbouring bars must too (the old log scale gave runs of equal bars)
        let mut x = 0x2545F4914F6CDD1Du64;
        let samples: Vec<f32> = (0..N)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                ((x >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 0.6
            })
            .collect();
        let mut a = Analyzer::new(64);
        a.update(&samples, 44100.0);
        // "differ" = by more than 2% of the bar range; sharing one FFT bin only leaves a ~0.5% tilt difference
        let distinct = a.bars[..16].windows(2).filter(|w| (w[0] - w[1]).abs() > 0.02).count();
        assert!(distinct >= 9, "only {distinct} of 15 neighbouring low bars differ: {:?}", &a.bars[..16]);
    }
}

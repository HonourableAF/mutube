//! Tiny FFT spectrum analyzer for the visualizer (no extra deps).

const N: usize = 1024;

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
        let mut raw = vec![0f32; n_bars];
        for i in 0..n_bars {
            let a = f_lo * (f_hi / f_lo).powf(i as f32 / n_bars as f32);
            let b = f_lo * (f_hi / f_lo).powf((i + 1) as f32 / n_bars as f32);
            let lo = ((a / bin_hz) as usize).clamp(1, N / 2 - 1);
            let hi = ((b / bin_hz).ceil() as usize).clamp(lo + 1, N / 2);
            let mut m = 0f32;
            for k in lo..hi {
                m = m.max((re[k] * re[k] + im[k] * im[k]).sqrt());
            }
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
        // 1 kHz on a log scale 40Hz..14kHz over 40 bars => bar ~ 40 * ln(25)/ln(350) = ~22
        assert!((20..=24).contains(&peak), "peak bar was {peak}");
        assert!(a.bars[peak] > 0.5);
    }
}

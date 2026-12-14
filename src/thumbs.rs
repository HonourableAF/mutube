//! Background thumbnail loader: YouTube thumbnails over HTTP + embedded cover art for local files.
//! Textures are cached with simple LRU eviction so scrolling huge libraries stays cheap.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};

use crate::library::{cover_bytes, Source, Track};
use crate::theme::Rgb;
use crate::youtube;

enum Src {
    /// Candidate URLs, best first.
    Url(Vec<String>),
    Cover(PathBuf),
}
struct Req {
    key: String,
    src: Src,
}
struct Res {
    key: String,
    img: Option<Decoded>,
}

fn covers_dir() -> PathBuf {
    let d = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("mutube").join("covers");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn cover_stem(key: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn save_cover(key: &str, bytes: &[u8]) {
    let ext = if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.len() > 12 && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        "jpg"
    };
    let p = covers_dir().join(format!("{}.{ext}", cover_stem(key)));
    if !p.exists() {
        let _ = std::fs::write(p, bytes);
    }
}

/// Colours pulled from a cover: a punchy accent, a contrasting second colour and a dark base for gradients.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Palette {
    pub accent: Rgb,
    pub second: Rgb,
    pub dark: Rgb,
}

pub struct Decoded {
    img: ColorImage,
    blur: ColorImage,
    pal: Palette,
}

pub enum Thumb {
    Loading,
    Ready { tex: TextureHandle, blur: TextureHandle, pal: Palette, used: u64 },
    Failed,
}

pub struct Thumbs {
    map: HashMap<String, Thumb>,
    /// When and how often a download failed, so a network hiccup is retried instead of leaving the cover blank.
    fails: HashMap<String, (Instant, u8)>,
    /// Saved artwork paths already found (looked up every frame for MPRIS / the feed).
    found: std::cell::RefCell<HashMap<String, PathBuf>>,
    tx: Sender<Req>,
    rx: Receiver<Res>,
    ctx: Context,
    frame: u64,
}

impl Thumbs {
    pub fn new(ctx: &Context) -> Self {
        let (req_tx, req_rx) = channel::<Req>();
        let (res_tx, res_rx) = channel::<Res>();
        let req_rx = Arc::new(Mutex::new(req_rx));
        for _ in 0..4 {
            let rx = req_rx.clone();
            let tx = res_tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                // a short connect timeout, so an unreachable address fails over quickly; the second agent only uses IPv4,
                // for networks where IPv6 is advertised but does not work
                let agent: ureq::Agent = ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(20)))
                    .timeout_connect(Some(Duration::from_secs(6)))
                    .build()
                    .into();
                let agent_v4: ureq::Agent = ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(20)))
                    .timeout_connect(Some(Duration::from_secs(6)))
                    .ip_family(ureq::config::IpFamily::Ipv4Only)
                    .build()
                    .into();
                loop {
                    let job = match rx.lock() {
                        Ok(g) => g.recv(),
                        Err(_) => break,
                    };
                    let Ok(job) = job else { break };
                    let (bytes, img) = match &job.src {
                        Src::Url(urls) => match fetch_decode(&agent, urls).or_else(|| fetch_decode(&agent_v4, urls)) {
                            Some((b, d)) => (Some(b), Some(d)),
                            None => (None, None),
                        },
                        Src::Cover(p) => {
                            let b = cover_bytes(p);
                            let d = b.as_deref().and_then(decode);
                            (b, d)
                        }
                    };
                    if let (Some(b), Some(_)) = (&bytes, &img) {
                        save_cover(&job.key, b); // only real images: the saved file is also what MPRIS shows
                    }
                    let _ = tx.send(Res { key: job.key, img });
                    ctx.request_repaint();
                }
            });
        }
        Self { map: HashMap::new(), fails: HashMap::new(), found: Default::default(), tx: req_tx, rx: res_rx, ctx: ctx.clone(), frame: 0 }
    }

    /// Call once per frame: uploads finished textures, evicts old ones.
    pub fn poll(&mut self) {
        self.frame += 1;
        while let Ok(r) = self.rx.try_recv() {
            let t = match r.img {
                Some(d) => Thumb::Ready {
                    tex: self.ctx.load_texture(&r.key, d.img, TextureOptions::LINEAR),
                    blur: self.ctx.load_texture(format!("{}#blur", r.key), d.blur, TextureOptions::LINEAR),
                    pal: d.pal,
                    used: self.frame,
                },
                None => Thumb::Failed,
            };
            if matches!(t, Thumb::Failed) {
                let n = self.fails.get(&r.key).map(|f| f.1).unwrap_or(0) + 1;
                self.fails.insert(r.key.clone(), (Instant::now(), n));
            } else {
                self.fails.remove(&r.key);
            }
            self.map.insert(r.key, t);
        }
        let ready = self.map.values().filter(|t| matches!(t, Thumb::Ready { .. })).count();
        if ready > 320 {
            let mut used: Vec<(String, u64)> = self
                .map
                .iter()
                .filter_map(|(k, t)| match t {
                    Thumb::Ready { used, .. } => Some((k.clone(), *used)),
                    _ => None,
                })
                .collect();
            used.sort_by_key(|x| x.1);
            for (k, _) in used.into_iter().take(ready - 200) {
                self.map.remove(&k);
            }
        }
    }

    /// Texture for a track (None while loading / when it has no art). Queues the load on first ask.
    pub fn get(&mut self, t: &Track) -> Option<TextureHandle> {
        let key = t.thumb_key();
        if let Some(Thumb::Ready { tex, used, .. }) = self.map.get_mut(&key) {
            *used = self.frame;
            return Some(tex.clone());
        }
        match self.map.get(&key).map(|th| matches!(th, Thumb::Failed)) {
            Some(true) => {
                // a network hiccup must not leave a cover blank for the whole session: retry a few times, backing off
                let retry = matches!(t.source, Source::Youtube(_))
                    && self.fails.get(&key).map(|(at, n)| *n < 4 && at.elapsed() >= Duration::from_secs(10 * *n as u64)).unwrap_or(false);
                if retry {
                    self.map.insert(key.clone(), Thumb::Loading);
                    self.queue(key, t);
                }
                None
            }
            Some(false) => None,
            None => {
                self.map.insert(key.clone(), Thumb::Loading);
                self.queue(key, t);
                None
            }
        }
    }

    fn queue(&self, key: String, t: &Track) {
        let src = match &t.source {
            Source::Youtube(id) => Src::Url(youtube::thumb_urls(id)),
            Source::Local(p) => Src::Cover(p.clone()),
        };
        let _ = self.tx.send(Req { key, src });
    }

    /// Path of the saved artwork file for this track (once it has been loaded), for MPRIS / the feed.
    pub fn cover_file(&self, t: &Track) -> Option<PathBuf> {
        let key = t.thumb_key();
        // the file is written before a cover counts as loaded, so until then there is nothing to look for
        if !matches!(self.map.get(&key), Some(Thumb::Ready { .. })) {
            return None;
        }
        if let Some(p) = self.found.borrow().get(&key) {
            return Some(p.clone());
        }
        let stem = cover_stem(&key);
        let p = ["jpg", "png", "webp"].iter().map(|e| covers_dir().join(format!("{stem}.{e}"))).find(|p| p.exists())?;
        self.found.borrow_mut().insert(key, p.clone());
        Some(p)
    }

    pub fn accent(&self, t: &Track) -> Option<Rgb> {
        self.palette(t).map(|p| p.accent)
    }

    pub fn palette(&self, t: &Track) -> Option<Palette> {
        match self.map.get(&t.thumb_key()) {
            Some(Thumb::Ready { pal, .. }) => Some(*pal),
            _ => None,
        }
    }

    /// A pre-blurred 48x48 copy of the cover: stretched over a panel it becomes a soft, vivid backdrop.
    pub fn blur(&self, t: &Track) -> Option<TextureHandle> {
        match self.map.get(&t.thumb_key()) {
            Some(Thumb::Ready { blur, .. }) => Some(blur.clone()),
            _ => None,
        }
    }
}

fn hsv(c: [f32; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (c[0] / 255.0, c[1] / 255.0, c[2] / 255.0);
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let d = mx - mn;
    let h = if d == 0.0 {
        0.0
    } else if mx == r {
        60.0 * (((g - b) / d) % 6.0)
    } else if mx == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (if h < 0.0 { h + 360.0 } else { h }, if mx > 0.0 { d / mx } else { 0.0 }, mx)
}

fn lift(mut c: [f32; 3], min_max: f32) -> Rgb {
    let mx = c[0].max(c[1]).max(c[2]).max(1.0);
    if mx < min_max {
        let k = min_max / mx;
        for v in &mut c {
            *v = (*v * k).min(255.0);
        }
    }
    [c[0] as u8, c[1] as u8, c[2] as u8]
}

/// Dominant colours by hue histogram: 24 hue buckets weighted by saturation * brightness * pixel count, so a
/// small vivid object beats a big grey background, then a second colour from a distant hue.
pub fn extract_palette(pixels: &[[u8; 4]]) -> Palette {
    #[derive(Clone, Copy, Default)]
    struct B {
        w: f32,
        c: [f32; 3],
    }
    let mut buckets = [B::default(); 24];
    let mut avg = [0f32; 3];
    let mut n = 0f32;
    for px in pixels.iter().step_by(5) {
        let c = [px[0] as f32, px[1] as f32, px[2] as f32];
        avg[0] += c[0];
        avg[1] += c[1];
        avg[2] += c[2];
        n += 1.0;
        let (h, s, v) = hsv(c);
        if s < 0.18 || v < 0.18 {
            continue; // grey / near-black pixels carry no accent information
        }
        let wt = s * s * v;
        let b = &mut buckets[((h / 15.0) as usize).min(23)];
        b.w += wt;
        for i in 0..3 {
            b.c[i] += c[i] * wt;
        }
    }
    let n = n.max(1.0);
    let avg = [avg[0] / n, avg[1] / n, avg[2] / n];
    let dark = [(avg[0] * 0.22) as u8, (avg[1] * 0.22) as u8, (avg[2] * 0.22) as u8];
    // smooth neighbouring buckets so one hue split across a bucket edge still wins
    let smooth = |i: usize| buckets[i].w + 0.5 * (buckets[(i + 23) % 24].w + buckets[(i + 1) % 24].w);
    let best = (0..24).max_by(|&a, &b| smooth(a).partial_cmp(&smooth(b)).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(0);
    if buckets[best].w <= 0.0 {
        // a monochrome cover: fall back to a lifted average
        let a = lift(avg, 170.0);
        return Palette { accent: a, second: lift([avg[0] * 0.7, avg[1] * 0.7, avg[2] * 0.7], 120.0), dark };
    }
    let mut c = [0f32; 3];
    let mut w = 0f32;
    for k in [(best + 23) % 24, best, (best + 1) % 24] {
        let b = buckets[k];
        for i in 0..3 {
            c[i] += b.c[i];
        }
        w += b.w;
    }
    let accent = lift([c[0] / w, c[1] / w, c[2] / w], 190.0);
    // second colour: best bucket at least 4 buckets (60 degrees) away
    let dist = |a: usize, b: usize| {
        let d = (a as i32 - b as i32).abs();
        d.min(24 - d)
    };
    let sec = (0..24).filter(|&i| dist(i, best) >= 4 && buckets[i].w > smooth(best) * 0.12).max_by(|&a, &b| buckets[a].w.partial_cmp(&buckets[b].w).unwrap_or(std::cmp::Ordering::Equal));
    let second = match sec {
        Some(i) => lift([buckets[i].c[0] / buckets[i].w, buckets[i].c[1] / buckets[i].w, buckets[i].c[2] / buckets[i].w], 150.0),
        None => [(accent[0] as f32 * 0.55) as u8, (accent[1] as f32 * 0.55) as u8, (accent[2] as f32 * 0.55) as u8],
    };
    Palette { accent, second, dark }
}

/// Download the first candidate URL that answers with a decodable image.
fn fetch_decode(agent: &ureq::Agent, urls: &[String]) -> Option<(Vec<u8>, Decoded)> {
    urls.iter().find_map(|u| {
        let b = agent.get(u).call().ok().and_then(|mut r| r.body_mut().read_to_vec().ok())?;
        let d = decode(&b)?;
        Some((b, d))
    })
}

/// Decode + downscale, extract the palette and build the blurred backdrop copy.
fn decode(bytes: &[u8]) -> Option<Decoded> {
    let img = image::load_from_memory(bytes).ok()?;
    // Only ever shrink (thumbnail() would also upscale small images).
    let img = if img.width() > 320 || img.height() > 320 { img.thumbnail(320, 320) } else { img };
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    let px: Vec<[u8; 4]> = rgba.pixels().map(|p| p.0).collect();
    let pal = extract_palette(&px);
    let small = image::imageops::resize(&rgba, 48, 48, image::imageops::FilterType::Triangle);
    let small = image::imageops::blur(&small, 3.0);
    Some(Decoded {
        img: ColorImage::from_rgba_unmultiplied([w, h], rgba.as_raw()),
        blur: ColorImage::from_rgba_unmultiplied([48, 48], small.as_raw()),
        pal,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_picks_saturated_accent() {
        let mut img = image::RgbaImage::new(64, 36);
        for (x, _y, p) in img.enumerate_pixels_mut() {
            *p = if x < 56 { image::Rgba([20, 20, 20, 255]) } else { image::Rgba([230, 40, 60, 255]) };
        }
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let d = decode(&png).unwrap();
        let acc = d.pal.accent;
        assert_eq!(d.img.size, [64, 36]);
        assert_eq!(d.blur.size, [48, 48]);
        assert!(acc[0] > 150 && acc[1] < 120, "accent was {acc:?}");
    }

    #[test]
    fn small_vivid_object_beats_big_grey_background_and_second_is_distant() {
        // 70% grey, 20% teal, 10% orange
        let mut px = vec![[110u8, 110, 112, 255]; 700];
        px.extend(vec![[20u8, 190, 200, 255]; 200]);
        px.extend(vec![[240u8, 120, 20, 255]; 100]);
        let p = extract_palette(&px);
        assert!(p.accent[2] > p.accent[0], "accent should be teal-ish: {:?}", p.accent);
        assert!(p.second[0] > p.second[2], "second should be orange-ish: {:?}", p.second);
        // monochrome cover doesn't panic and still gives a bright accent
        let m = extract_palette(&vec![[90u8, 90, 90, 255]; 100]);
        assert!(m.accent[0] >= 170);
    }
}

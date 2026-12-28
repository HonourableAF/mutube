//! Streaming audio through ffmpeg: ffmpeg fetches + decodes any YouTube format and we play the
//! raw PCM it pipes out. No download, instant start, any codec (opus/webm included).

use std::io::{Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{channel, sync_channel, Receiver, RecvTimeoutError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

pub const RATE: u32 = 44100;
const BLOCK: usize = 4096; // samples per block (~46 ms stereo)

/// Where the audio comes from.
pub enum Input {
    /// A local file ffmpeg can open directly (a kept / cached YouTube copy).
    Path(String),
    /// A YouTube video id: yt-dlp fetches it (it handles YouTube's access rules) and pipes it to ffmpeg.
    Youtube(String),
    /// A direct HTTP audio URL (Invidious / Piped / `yt-dlp -g`): ffmpeg seeks with range requests, so seeking is fast.
    Url(String),
}

pub fn ffmpeg_available() -> bool {
    Command::new("ffmpeg").arg("-version").output().map(|o| o.status.success()).unwrap_or(false)
}

pub struct PcmStream {
    /// True while the audio thread is starved (network too slow) - the UI shows a buffering indicator.
    pub buffering: Arc<AtomicBool>,
    rx: Receiver<Vec<f32>>,
    cur: Vec<f32>,
    idx: usize,
    children: Vec<Child>,
}

fn collect_stderr(mut err: impl Read + Send + 'static, buf: Arc<Mutex<String>>) {
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        if let Ok(mut g) = buf.lock() {
            g.push_str(&s);
            g.push('\n');
        }
    });
}

/// Feed yt-dlp's output to ffmpeg at full download speed AND save it to the cache. Once the whole
/// file has arrived it becomes `<id>.stream`, so seeking in an already-played track is instant.
fn tee_to_cache(id: String, mut yt: Child, mut src: ChildStdout, mut ff_in: ChildStdin) {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let dir = crate::youtube::cache_dir();
    let part = dir.join(format!("{id}.{nanos}.part"));
    let (tx, rx) = channel::<Vec<u8>>();
    // ffmpeg side: slow consumer, so it gets its own thread + an unbounded queue (a song is a few MB)
    std::thread::spawn(move || {
        for chunk in rx {
            if ff_in.write_all(&chunk).is_err() {
                break;
            }
        }
    });
    std::thread::spawn(move || {
        let mut file = std::fs::File::create(&part).ok();
        let mut buf = vec![0u8; 64 * 1024];
        let mut ok = true;
        loop {
            match src.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Some(f) = file.as_mut() {
                        if f.write_all(&buf[..n]).is_err() {
                            file = None;
                        }
                    }
                    if tx.send(buf[..n].to_vec()).is_err() {
                        ok = false; // ffmpeg went away (track skipped / seek) -> abandon
                        break;
                    }
                }
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        drop(tx);
        if !ok {
            let _ = yt.kill();
        }
        let success = yt.wait().map(|s| s.success()).unwrap_or(false);
        let complete = ok && success && file.is_some();
        drop(file);
        if complete && crate::youtube::cached_any(&id).is_none() {
            let _ = std::fs::rename(&part, dir.join(format!("{id}.stream")));
        } else {
            let _ = std::fs::remove_file(&part);
        }
    });
}

impl PcmStream {
    /// Start streaming and wait until the first audio arrives (so playback starts without a gap).
    /// On failure the error contains the tool's own message.
    pub fn start(input: &Input, start_secs: f32) -> Result<Self, String> {
        let errbuf = Arc::new(Mutex::new(String::new()));
        let mut children = Vec::new();
        let mut tee: Option<(String, Child, ChildStdout)> = None;

        let mut ff = Command::new("ffmpeg");
        ff.args(["-nostdin", "-loglevel", "error"]);
        if start_secs > 0.5 {
            ff.arg("-ss").arg(format!("{start_secs:.2}"));
        }
        match input {
            Input::Path(p) => {
                ff.args(["-i", p]);
            }
            Input::Url(u) => {
                ff.args(["-reconnect", "1", "-reconnect_streamed", "1", "-reconnect_delay_max", "4"]);
                ff.args(["-user_agent", "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0"]);
                ff.args(["-i", u]);
            }
            Input::Youtube(id) => {
                let mut yt = crate::youtube::ytdlp_command();
                yt.args(["-f", crate::youtube::format_selector(), "--no-playlist", "--no-warnings", "-q", "--no-progress", "-o", "-"])
                    .arg(crate::youtube::watch_url(id))
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                let mut y = yt.spawn().map_err(|e| format!("could not run yt-dlp ({e}) - sudo pacman -S yt-dlp"))?;
                let out = y.stdout.take().ok_or("no yt-dlp stdout")?;
                if let Some(e) = y.stderr.take() {
                    collect_stderr(e, errbuf.clone());
                }
                ff.args(["-i", "pipe:0"]);
                ff.stdin(Stdio::piped());
                tee = Some((id.clone(), y, out));
            }
        }
        ff.args(["-vn", "-f", "f32le", "-ar", &RATE.to_string(), "-ac", "2", "-"]);
        ff.stdout(Stdio::piped()).stderr(Stdio::piped());
        if matches!(input, Input::Path(_) | Input::Url(_)) {
            ff.stdin(Stdio::null());
        }
        let mut f = ff.spawn().map_err(|e| format!("could not run ffmpeg ({e}) - sudo pacman -S ffmpeg"))?;
        let mut out = f.stdout.take().ok_or("no ffmpeg stdout")?;
        if let Some(e) = f.stderr.take() {
            collect_stderr(e, errbuf.clone());
        }
        if let (Some((id, yt, src)), Some(stdin)) = (tee, f.stdin.take()) {
            tee_to_cache(id, yt, src, stdin);
        }
        children.push(f);

        // ~12 s of decoded audio buffered ahead (back-pressure keeps memory small)
        let (tx, rx) = sync_channel::<Vec<f32>>(260);
        std::thread::spawn(move || {
            let mut bytes = vec![0u8; BLOCK * 4];
            loop {
                let mut filled = 0;
                while filled < bytes.len() {
                    match out.read(&mut bytes[filled..]) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => filled += n,
                    }
                }
                if filled == 0 {
                    break;
                }
                let n = filled / 4;
                let block: Vec<f32> =
                    bytes[..n * 4].chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
                if tx.send(block).is_err() || filled < bytes.len() {
                    break;
                }
            }
        });

        let mut s = PcmStream { buffering: Arc::new(AtomicBool::new(false)), rx, cur: Vec::new(), idx: 0, children };
        let wait = if matches!(input, Input::Url(_)) { 15 } else { 40 };
        match s.rx.recv_timeout(Duration::from_secs(wait)) {
            Ok(b) => {
                s.cur = b;
                Ok(s)
            }
            Err(e) => {
                std::thread::sleep(Duration::from_millis(400));
                // prefer yt-dlp's own "ERROR:" line: ffmpeg's follow-up ("Error opening input files") hides the real cause
                let msg = errbuf
                    .lock()
                    .map(|g| {
                        g.lines()
                            .find(|l| l.contains("ERROR:"))
                            .or_else(|| g.lines().filter(|l| !l.trim().is_empty()).last())
                            .unwrap_or("")
                            .to_string()
                    })
                    .unwrap_or_default();
                Err(if !msg.is_empty() {
                    msg
                } else if matches!(e, RecvTimeoutError::Timeout) {
                    "stream timed out".into()
                } else {
                    "stream ended immediately".into()
                })
            }
        }
    }
}

impl Drop for PcmStream {
    fn drop(&mut self) {
        for c in &mut self.children {
            let _ = c.kill();
        }
        for c in &mut self.children {
            let _ = c.wait();
        }
    }
}

impl Iterator for PcmStream {
    type Item = Sample;
    fn next(&mut self) -> Option<Sample> {
        if self.idx >= self.cur.len() {
            self.cur = match self.rx.try_recv() {
                Ok(b) => b,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.buffering.store(true, Ordering::Relaxed);
                    let b = self.rx.recv().ok();
                    self.buffering.store(false, Ordering::Relaxed);
                    b?
                }
                Err(_) => return None,
            };
            self.idx = 0;
            if self.cur.is_empty() {
                return None;
            }
        }
        let s = self.cur[self.idx];
        self.idx += 1;
        Some(s)
    }
}

impl Source for PcmStream {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).unwrap()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
    fn try_seek(&mut self, _pos: Duration) -> Result<(), SeekError> {
        Err(SeekError::NotSupported { underlying_source: "PcmStream" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_pcm_from_ffmpeg() {
        if !ffmpeg_available() {
            return;
        }
        let path = std::env::temp_dir().join("mutube_pcm_test.wav");
        // 2 s mono 8 kHz sine, 16-bit
        let mut data = Vec::new();
        for n in 0..16000 {
            let v = (8000.0 * (2.0 * std::f32::consts::PI * 440.0 * n as f32 / 8000.0).sin()) as i16;
            data.extend_from_slice(&v.to_le_bytes());
        }
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&8000u32.to_le_bytes());
        w.extend_from_slice(&16000u32.to_le_bytes());
        w.extend_from_slice(&2u16.to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&(data.len() as u32).to_le_bytes());
        w.extend_from_slice(&data);
        std::fs::write(&path, w).unwrap();

        let src = Input::Path(path.display().to_string());
        let full: usize = PcmStream::start(&src, 0.0).unwrap().count();
        // 2 s * 44100 Hz * 2 channels
        assert!((full as i64 - 176400).abs() < 4096, "got {full}");
        let half: usize = PcmStream::start(&src, 1.0).unwrap().count();
        assert!((half as i64 - 88200).abs() < 4096, "got {half}");
        assert!(PcmStream::start(&Input::Path("/nonexistent.wav".into()), 0.0).is_err());
    }

    #[test]
    fn pipes_yt_dlp_stdout_into_ffmpeg() {
        use std::os::unix::fs::PermissionsExt;
        if !ffmpeg_available() {
            return;
        }
        // a fake `yt-dlp` that writes a 2 s wav to stdout (like `yt-dlp -o -`)
        let dir = std::env::temp_dir().join("mutube_fake_ytdlp");
        let _ = std::fs::create_dir_all(&dir);
        let wav = std::env::temp_dir().join("mutube_pcm_ytdlp_test.wav");
        if !wav.exists() {
            // self-sufficient: tests run in parallel, so do not rely on a sibling test having written it
            let ok = Command::new("ffmpeg")
                .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=2:sample_rate=44100", "-ac", "2"])
                .arg(&wav)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            assert!(ok, "could not generate test wav");
        }
        let script = format!("#!/bin/sh\ncat {}\n", wav.display());
        let bin = dir.join("yt-dlp");
        std::fs::write(&bin, script).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("XDG_CACHE_HOME", std::env::temp_dir().join("mutube_test_cache"));
        let old = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("{}:{old}", dir.display()));
        std::env::set_var("MUTUBE_YTDLP", &bin);
        let n = PcmStream::start(&Input::Youtube("abcdefghijk".into()), 0.0).map(|s| s.count());
        std::env::remove_var("MUTUBE_YTDLP");
        std::env::set_var("PATH", old);
        let n = n.unwrap();
        assert!((n as i64 - 176400).abs() < 4096, "got {n}");
        // the stream was tee'd into the cache; once finished it is a seekable local file
        let mut found = None;
        for _ in 0..50 {
            found = crate::youtube::cached_any("abcdefghijk");
            if found.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let cached = found.expect("stream was not saved to the cache");
        assert_eq!(std::fs::metadata(&cached).unwrap().len(), std::fs::metadata(&wav).unwrap().len());
        let half = PcmStream::start(&Input::Path(cached.display().to_string()), 1.0).unwrap().count();
        assert!((half as i64 - 88200).abs() < 4096, "seek from cache got {half}");
        let _ = std::fs::remove_file(cached);
    }
}

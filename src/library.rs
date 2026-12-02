//! Track model + local library scanning (lofty for tags / embedded cover art).

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::prelude::*;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Source {
    Local(PathBuf),
    Youtube(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Seconds (0 = unknown).
    pub duration: f32,
    pub source: Source,
    /// Track / disc number from the tags (0 = unknown). Old cached libraries lack these: rescan.
    #[serde(default)]
    pub no: u32,
    #[serde(default)]
    pub disc: u32,
    /// File modification time (unix secs) - lets a rescan skip files that did not change.
    #[serde(default)]
    pub mtime: u64,
}

impl Track {
    /// The YouTube video id, if this is a YouTube track.
    pub fn yt_id(&self) -> Option<&str> {
        match &self.source {
            Source::Youtube(id) => Some(id),
            _ => None,
        }
    }
    pub fn is_yt(&self) -> bool {
        matches!(self.source, Source::Youtube(_))
    }
    /// Unique per-track id.
    pub fn uid(&self) -> String {
        match &self.source {
            Source::Local(p) => format!("loc:{}", p.display()),
            Source::Youtube(id) => format!("yt:{id}"),
        }
    }
    /// Thumbnail cache key. Local tracks share art per album folder.
    pub fn thumb_key(&self) -> String {
        match &self.source {
            Source::Local(p) => format!(
                "cov:{}|{}",
                p.parent().map(|x| x.display().to_string()).unwrap_or_default(),
                self.album
            ),
            Source::Youtube(id) => format!("yt:{id}"),
        }
    }
    pub fn same(&self, other: &Track) -> bool {
        self.source == other.source
    }
}

pub fn fmt_time(secs: f32) -> String {
    if secs <= 0.0 || !secs.is_finite() {
        return "--:--".into();
    }
    let s = secs as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

const EXTS: &[&str] = &["mp3", "flac", "ogg", "oga", "wav", "m4a", "aac", "mp4", "alac"];

fn is_audio(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn read_track(path: &Path) -> Track {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Unknown").to_string();
    let mut t = Track {
        title: stem,
        artist: "Unknown Artist".into(),
        album: "Unknown Album".into(),
        duration: 0.0,
        source: Source::Local(path.to_path_buf()),
        no: 0,
        disc: 0,
        mtime: 0,
    };
    if let Ok(tagged) = lofty::read_from_path(path) {
        t.duration = tagged.properties().duration().as_secs_f32();
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            if let Some(x) = tag.title() {
                if !x.trim().is_empty() {
                    t.title = x.to_string();
                }
            }
            if let Some(x) = tag.artist() {
                if !x.trim().is_empty() {
                    t.artist = x.to_string();
                }
            }
            if let Some(x) = tag.album() {
                if !x.trim().is_empty() {
                    t.album = x.to_string();
                }
            }
            t.no = tag.track().unwrap_or(0);
            t.disc = tag.disk().unwrap_or(0);
        }
    }
    t
}

/// Live scan progress for the loading UI.
#[derive(Default)]
pub struct ScanProgress {
    pub total: std::sync::atomic::AtomicUsize,
    pub done: std::sync::atomic::AtomicUsize,
}

fn mtime_of(p: &Path) -> u64 {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Walk the directories, read tags on several threads (reusing unchanged files from `old`) and send the
/// finished library once.
pub fn scan(dirs: Vec<PathBuf>, old: Vec<Track>, prog: std::sync::Arc<ScanProgress>, tx: Sender<Vec<Track>>) {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut paths: Vec<PathBuf> = Vec::new();
    for d in dirs {
        for e in WalkDir::new(d).follow_links(true).into_iter().filter_map(|e| e.ok()) {
            if e.file_type().is_file() && is_audio(e.path()) {
                paths.push(e.path().to_path_buf());
            }
        }
    }
    prog.total.store(paths.len(), Ordering::Relaxed);
    prog.done.store(0, Ordering::Relaxed);
    let known: HashMap<PathBuf, Track> = old
        .into_iter()
        .filter_map(|t| match &t.source {
            Source::Local(p) => Some((p.clone(), t)),
            _ => None,
        })
        .collect();
    let next = AtomicUsize::new(0);
    let out: std::sync::Mutex<Vec<(usize, Track)>> = std::sync::Mutex::new(Vec::with_capacity(paths.len()));
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 8);
    std::thread::scope(|sc| {
        for _ in 0..workers {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(p) = paths.get(i) else { break };
                let m = mtime_of(p);
                let t = match known.get(p) {
                    Some(t) if t.mtime == m && m != 0 => t.clone(),
                    _ => {
                        let mut t = read_track(p);
                        t.mtime = m;
                        t
                    }
                };
                if let Ok(mut o) = out.lock() {
                    o.push((i, t));
                }
                prog.done.fetch_add(1, Ordering::Relaxed);
            });
        }
    });
    let mut v = out.into_inner().unwrap_or_default();
    v.sort_by_key(|x| x.0);
    let _ = tx.send(v.into_iter().map(|x| x.1).collect());
}

/// Embedded cover art bytes (first picture) for a local file.
pub fn cover_bytes(path: &Path) -> Option<Vec<u8>> {
    let tagged = lofty::read_from_path(path).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    tag.pictures().first().map(|p| p.data().to_vec())
}

pub fn config_dir() -> PathBuf {
    let d = dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("mutube");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn load_library() -> Vec<Track> {
    std::fs::read_to_string(config_dir().join("library.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_library(lib: &[Track]) {
    if let Ok(s) = serde_json::to_string(lib) {
        let _ = std::fs::write(config_dir().join("library.json"), s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_wav_and_formats_time() {
        let dir = std::env::temp_dir().join("mutube_scan_test");
        let _ = std::fs::create_dir_all(&dir);
        // 1 second 8-bit mono 8kHz WAV
        let mut w = Vec::new();
        let data = vec![128u8; 8000];
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&8000u32.to_le_bytes());
        w.extend_from_slice(&8000u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&8u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&(data.len() as u32).to_le_bytes());
        w.extend_from_slice(&data);
        std::fs::write(dir.join("hello world.wav"), w).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        scan(vec![dir], vec![], Default::default(), tx);
        let v = rx.recv().unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].title, "hello world");
        assert!((v[0].duration - 1.0).abs() < 0.1);
        assert_eq!(fmt_time(65.0), "1:05");
        assert_eq!(fmt_time(3725.0), "1:02:05");
        assert_eq!(fmt_time(0.0), "--:--");
    }
}

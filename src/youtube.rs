//! YouTube support via `yt-dlp` (search / playlists / audio download) + thumbnail URLs.

use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

use crate::library::{Source, Track};

/// Which service resolves searches / radio / streams.
#[derive(Clone, Default, PartialEq)]
pub struct Backend {
    /// 0 = yt-dlp, 1 = Invidious, 2 = Piped
    pub kind: u8,
    pub instance: String,
}

static BACKEND: std::sync::Mutex<Option<Backend>> = std::sync::Mutex::new(None);

pub fn set_backend(b: Backend) {
    if let Ok(mut g) = BACKEND.lock() {
        *g = Some(b);
    }
}

fn backend() -> Backend {
    BACKEND.lock().ok().and_then(|g| g.clone()).unwrap_or_default()
}

fn api_backend() -> Option<(bool, String)> {
    let b = backend();
    (b.kind > 0 && !b.instance.trim().is_empty()).then(|| (b.kind == 2, b.instance))
}

pub fn ytdlp_present() -> bool {
    Command::new("yt-dlp").arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
}

/// Is *some* backend usable (yt-dlp installed, or an Invidious/Piped instance configured)?
pub fn available() -> bool {
    api_backend().is_some() || ytdlp_present()
}

/// Ordered ways to open a stream for `id` starting at `start` seconds: the first that works wins.
/// Seeking prefers a direct URL (ffmpeg range requests = fast); playback from 0 pipes yt-dlp so it is cached.
pub fn stream_inputs(id: &str, start: f32) -> Vec<crate::pcm::Input> {
    use crate::pcm::Input;
    let mut v = Vec::new();
    if let Some(p) = cached_any(id) {
        v.push(Input::Path(p.display().to_string()));
        return v;
    }
    let have_ytdlp = ytdlp_present_cached();
    if start > 0.5 || !have_ytdlp {
        if let Ok(u) = direct_audio_url(id) {
            v.push(Input::Url(u));
        }
    }
    if have_ytdlp {
        v.push(Input::Youtube(id.to_string()));
    }
    v
}

pub fn ytdlp_present_pub() -> bool {
    ytdlp_present_cached()
}

fn ytdlp_present_cached() -> bool {
    static P: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *P.get_or_init(ytdlp_present)
}

type UrlCache = std::collections::HashMap<(String, u8), (String, std::time::Instant)>;
static URLS: std::sync::Mutex<Option<UrlCache>> = std::sync::Mutex::new(None);

/// Direct audio URL (valid for a few hours; cached). Via the API backend if configured, else `yt-dlp -g`.
pub fn direct_audio_url(id: &str) -> Result<String, String> {
    let q = QUALITY.load(std::sync::atomic::Ordering::Relaxed);
    let key = (id.to_string(), q);
    if let Ok(g) = URLS.lock() {
        if let Some((u, at)) = g.as_ref().and_then(|m| m.get(&key)) {
            if at.elapsed() < std::time::Duration::from_secs(3 * 3600) {
                return Ok(u.clone());
            }
        }
    }
    let url = match api_backend() {
        Some((piped, inst)) => crate::ytapi::audio_url(piped, &inst, id, q).or_else(|e| if ytdlp_present_cached() { ytdlp_url(id) } else { Err(e) })?,
        None => ytdlp_url(id)?,
    };
    if let Ok(mut g) = URLS.lock() {
        g.get_or_insert_with(Default::default).insert(key, (url.clone(), std::time::Instant::now()));
    }
    Ok(url)
}

fn ytdlp_url(id: &str) -> Result<String, String> {
    let out = Command::new("yt-dlp").args(cookie_args()).args(["-g", "-f", format_selector(), "--no-playlist", "--no-warnings"]).arg(watch_url(id)).output().map_err(|e| e.to_string())?;
    let s = String::from_utf8_lossy(&out.stdout);
    s.lines().next().filter(|l| l.starts_with("http")).map(|l| l.to_string()).ok_or_else(|| "yt-dlp gave no URL".into())
}

/// yt-dlp `-f` selector for the chosen audio quality.
pub fn format_selector() -> &'static str {
    match QUALITY.load(std::sync::atomic::Ordering::Relaxed) {
        2 => "worstaudio/worst",
        1 => "bestaudio[abr<=128]/bestaudio[abr<=160]/bestaudio/best",
        _ => "bestaudio/best",
    }
}

/// Cookie source for yt-dlp: "" (none), a browser spec like `brave` / `firefox` / `brave:/path/to/profile`,
/// or `file:/path/cookies.txt`. Fixes YouTube's "Sign in to confirm you're not a bot".
static COOKIES: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn set_cookies(spec: &str) {
    if let Ok(mut g) = COOKIES.lock() {
        *g = spec.trim().to_string();
    }
}

/// Extra yt-dlp arguments for the configured cookie source.
pub fn cookie_args() -> Vec<String> {
    let s = COOKIES.lock().map(|g| g.clone()).unwrap_or_default();
    if s.is_empty() {
        vec![]
    } else if let Some(f) = s.strip_prefix("file:") {
        vec!["--cookies".into(), f.to_string()]
    } else {
        // expand a leading ~ in a browser profile path (yt-dlp does not do it for us)
        let s = match (s.split_once(":~"), dirs::home_dir()) {
            (Some((b, rest)), Some(h)) => format!("{b}:{}{rest}", h.display()),
            _ => s,
        };
        vec!["--cookies-from-browser".into(), s]
    }
}

/// Turn a raw yt-dlp / ffmpeg error into one short, actionable sentence.
pub fn friendly_error(e: &str) -> String {
    let l = e.to_lowercase();
    let msg = if l.contains("not a bot") || l.contains("sign in to confirm") {
        "YouTube wants a login check. Settings > YouTube: choose your browser for cookies, and update yt-dlp.".to_string()
    } else if l.contains("could not run yt-dlp") {
        "yt-dlp is not installed: sudo pacman -S yt-dlp".to_string()
    } else if l.contains("video unavailable") || l.contains("private video") {
        "This video is unavailable.".to_string()
    } else if l.contains("http error 403") {
        "YouTube refused the request (403). Update yt-dlp.".to_string()
    } else if l.contains("cookies") && l.contains("could not") {
        "Could not read browser cookies. Close the browser or pick another one in Settings.".to_string()
    } else {
        let first = e.lines().find(|l| !l.trim().is_empty()).unwrap_or(e).trim();
        let first = first.strip_prefix("ERROR: ").unwrap_or(first);
        let mut s: String = first.chars().take(140).collect();
        if first.chars().count() > 140 {
            s.push('…');
        }
        s
    };
    msg
}

/// 0 = best, 1 = balanced (~128 kbit), 2 = data saver.
pub static QUALITY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn watch_url(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

pub fn thumb_url(id: &str) -> String {
    // mqdefault is a true 16:9 320x180 (hqdefault has letterbox bars).
    format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg")
}

pub fn cache_dir() -> PathBuf {
    let d = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("mutube").join("audio");
    let _ = std::fs::create_dir_all(&d);
    d
}

const DECODABLE: &[&str] = &["m4a", "mp4", "aac", "mp3", "ogg", "wav", "flac"];

/// Already-downloaded audio file for a video id.
pub fn cached(id: &str) -> Option<PathBuf> {
    for e in std::fs::read_dir(cache_dir()).ok()?.flatten() {
        let p = e.path();
        let stem_ok = p.file_stem().and_then(|s| s.to_str()) == Some(id);
        let ext_ok = p
            .extension()
            .and_then(|s| s.to_str())
            .map(|x| DECODABLE.contains(&x))
            .unwrap_or(false);
        if stem_ok && ext_ok {
            return Some(p);
        }
    }
    None
}

/// Any finished file for this id (including the `.stream` copy saved while streaming), for ffmpeg playback.
pub fn cached_any(id: &str) -> Option<PathBuf> {
    for e in std::fs::read_dir(cache_dir()).ok()?.flatten() {
        let p = e.path();
        let stem_ok = p.file_stem().and_then(|s| s.to_str()) == Some(id);
        let is_part = p.extension().and_then(|s| s.to_str()) == Some("part");
        if stem_ok && !is_part {
            return Some(p);
        }
    }
    None
}

pub fn cache_size() -> u64 {
    std::fs::read_dir(cache_dir())
        .map(|rd| rd.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum())
        .unwrap_or(0)
}

/// Delete cached audio for every video id except the ones in `keep` (ids are the part of the
/// file name before the first dot: `<id>.m4a`, `<id>.stream`, `<id>.<nanos>.part`).
pub fn clear_cache_except(keep: &[String]) {
    if let Ok(rd) = std::fs::read_dir(cache_dir()) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let id = name.split('.').next().unwrap_or("");
            if keep.iter().any(|k| k == id) {
                continue;
            }
            let _ = std::fs::remove_file(e.path());
        }
    }
}

pub fn clear_cache() {
    if let Ok(rd) = std::fs::read_dir(cache_dir()) {
        for e in rd.flatten() {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn parse_line(line: &str) -> Option<Track> {
    let v: Value = serde_json::from_str(line).ok()?;
    let id = v.get("id")?.as_str()?.to_string();
    if id.len() != 11 {
        return None; // skip channels / playlists nested inside results
    }
    let title = v.get("title")?.as_str()?.to_string();
    let artist = v
        .get("channel")
        .and_then(|x| x.as_str())
        .or_else(|| v.get("uploader").and_then(|x| x.as_str()))
        .unwrap_or("YouTube")
        .to_string();
    let duration = v.get("duration").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
    Some(Track { title, artist, album: "YouTube".into(), duration, source: Source::Youtube(id), no: 0, disc: 0, mtime: 0 })
}

fn run_flat(target: &str) -> Result<Vec<Track>, String> {
    let out = Command::new("yt-dlp")
        .args(cookie_args())
        .args(["--flat-playlist", "--playlist-end", "40", "--dump-json", "--no-warnings", "--ignore-errors", target])
        .output()
        .map_err(|e| format!("could not run yt-dlp ({e}) - install it: sudo pacman -S yt-dlp"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let tracks: Vec<Track> = text.lines().filter_map(parse_line).collect();
    if tracks.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = err.lines().last().unwrap_or("no results").to_string();
        return Err(msg);
    }
    Ok(tracks)
}

/// YouTube's own "Mix" for a video: the related songs YouTube Music would queue up next.
pub fn radio(id: &str) -> Result<Vec<Track>, String> {
    if let Some((piped, inst)) = api_backend() {
        match crate::ytapi::related(piped, &inst, id) {
            Ok(t) => return Ok(t),
            Err(e) if !ytdlp_present_cached() => return Err(e),
            Err(_) => {}
        }
    }
    run_flat(&format!("https://www.youtube.com/watch?v={id}&list=RD{id}"))
}

/// Search text or resolve a pasted video / playlist URL.
pub fn search_or_resolve(query: &str, n: usize) -> Result<Vec<Track>, String> {
    let q = query.trim();
    if let Some((piped, inst)) = api_backend() {
        if !q.starts_with("http") {
            match crate::ytapi::search(piped, &inst, q) {
                Ok(t) => return Ok(t),
                Err(e) if !ytdlp_present_cached() => return Err(e),
                Err(_) => {}
            }
        }
    }
    if q.starts_with("http://") || q.starts_with("https://") {
        run_flat(q)
    } else {
        run_flat(&format!("ytsearch{n}:{q}"))
    }
}

/// Download best m4a audio into the cache and return its path.
pub fn download(id: &str) -> Result<PathBuf, String> {
    download_to(id, &cache_dir(), None)
}

/// Download audio into `dir`, reporting 0..1 progress into `progress` (shown in the UI).
pub fn download_to(id: &str, dir: &std::path::Path, progress: Option<&std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, f32>>>>) -> Result<PathBuf, String> {
    use std::io::{BufRead, BufReader};
    let find = |d: &std::path::Path| -> Option<PathBuf> {
        std::fs::read_dir(d).ok()?.flatten().map(|e| e.path()).find(|p| p.file_stem().and_then(|s| s.to_str()) == Some(id) && p.extension().map(|e| e != "part" && e != "ytdl").unwrap_or(false))
    };
    if let Some(p) = find(dir) {
        return Ok(p);
    }
    let _ = std::fs::create_dir_all(dir);
    let tmpl = dir.join("%(id)s.%(ext)s");
    let mut child = Command::new("yt-dlp")
        .args(cookie_args())
        .args(["-f", "bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]/bestaudio", "--no-playlist", "--no-warnings", "--newline", "--progress-template", "download:PROG %(progress._percent_str)s", "-o"])
        .arg(tmpl)
        .arg(watch_url(id))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not run yt-dlp ({e})"))?;
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(p) = parse_progress(&line) {
                if let Some(m) = progress {
                    if let Ok(mut m) = m.lock() {
                        m.insert(id.to_string(), p);
                    }
                }
            }
        }
    }
    let st = child.wait().map_err(|e| e.to_string())?;
    if let Some(m) = progress {
        if let Ok(mut m) = m.lock() {
            m.remove(id);
        }
    }
    if !st.success() {
        return Err("download failed".into());
    }
    find(dir).ok_or_else(|| "download finished but the file was not found".into())
}

/// "PROG  42.5%" -> 0.425
pub fn parse_progress(line: &str) -> Option<f32> {
    let rest = line.trim().strip_prefix("PROG")?.trim();
    let n: f32 = rest.trim_end_matches('%').trim().parse().ok()?;
    Some((n / 100.0).clamp(0.0, 1.0))
}

/// Delete the oldest cached files until the cache is under `cap_mb` (0 = unlimited). Kept tracks live elsewhere.
pub fn enforce_cache_cap(cap_mb: u32, protect: &[String]) {
    enforce_cache_cap_in(&cache_dir(), cap_mb, protect);
}

pub fn enforce_cache_cap_in(dir: &std::path::Path, cap_mb: u32, protect: &[String]) {
    if cap_mb == 0 {
        return;
    }
    let cap = cap_mb as u64 * 1024 * 1024;
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file().then(|| (m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.0);
    for (_, len, p) in files {
        if total <= cap {
            break;
        }
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if protect.iter().any(|k| k == stem) {
            continue;
        }
        if std::fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Folder for tracks the user chose to keep permanently (never touched by cache clearing).
pub fn kept_dir() -> PathBuf {
    let d = dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("mutube").join("kept");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// A permanently kept copy of this video's audio, if any.
pub fn kept(id: &str) -> Option<PathBuf> {
    std::fs::read_dir(kept_dir()).ok()?.flatten().map(|e| e.path()).find(|p| p.file_stem().and_then(|s| s.to_str()) == Some(id))
}

#[cfg(test)]
mod qol_tests {
    use super::*;

    #[test]
    fn parses_download_progress_lines() {
        assert_eq!(parse_progress("PROG  42.5%"), Some(0.425));
        assert_eq!(parse_progress("PROG 100.0%"), Some(1.0));
        assert_eq!(parse_progress("[download] something else"), None);
    }

    #[test]
    fn cache_cap_evicts_oldest_but_protects_listed_ids() {
        let dir = std::env::temp_dir().join(format!("mutube_cap_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (i, name) in ["aaaaaaaaaaa.m4a", "bbbbbbbbbbb.m4a", "ccccccccccc.m4a"].iter().enumerate() {
            std::fs::write(dir.join(name), vec![0u8; 900_000]).unwrap();
            let t = std::time::SystemTime::now() - std::time::Duration::from_secs(1000 - i as u64 * 100);
            let _ = std::fs::File::options().write(true).open(dir.join(name)).and_then(|f| f.set_modified(t));
        }
        enforce_cache_cap_in(&dir, 2, &["aaaaaaaaaaa".to_string()]); // cap 2 MB, total 2.7 MB
        assert!(dir.join("aaaaaaaaaaa.m4a").exists(), "protected file must stay");
        assert!(!dir.join("bbbbbbbbbbb.m4a").exists(), "oldest unprotected goes first");
        assert!(dir.join("ccccccccccc.m4a").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod cookie_tests {
    use super::*;

    #[test]
    fn friendly_errors_are_short_and_actionable() {
        let raw = "ERROR: [youtube] uB2rhjulY4Q: Sign in to confirm you’re not a bot. Use --cookies-from-browser or --cookies for the authentication. See https://github.com/yt-dlp/yt-dlp/wiki/FAQ";
        let f = friendly_error(raw);
        assert!(f.contains("cookies") && f.len() < 130, "{f}");
        let long = format!("ERROR: {}", "x".repeat(500));
        assert!(friendly_error(&long).chars().count() <= 141);
        assert!(friendly_error("could not run yt-dlp (No such file)").contains("pacman"));
    }

    #[test]
    fn cookie_args_cover_browser_and_file_forms() {
        set_cookies("");
        assert!(cookie_args().is_empty());
        set_cookies("firefox");
        assert_eq!(cookie_args(), vec!["--cookies-from-browser", "firefox"]);
        set_cookies("file:/tmp/c.txt");
        assert_eq!(cookie_args(), vec!["--cookies", "/tmp/c.txt"]);
        set_cookies("brave:~/.config/BraveSoftware/Brave-Origin");
        let a = cookie_args();
        assert_eq!(a[0], "--cookies-from-browser");
        assert!(!a[1].contains('~'), "{}", a[1]);
        set_cookies("");
    }
}

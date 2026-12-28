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

// ───────────────────────── yt-dlp: the one place that knows how to launch it ─────────────────────────

/// User options for yt-dlp (Settings > YouTube): extra command-line arguments and "force IPv4".
static YT_EXTRA: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static YT_IPV4: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn set_ytdlp_options(extra: &str, force_ipv4: bool) {
    if let Ok(mut g) = YT_EXTRA.lock() {
        *g = extra.trim().to_string();
    }
    YT_IPV4.store(force_ipv4, std::sync::atomic::Ordering::Relaxed);
}

/// Where Mutube keeps its own, up-to-date copy of yt-dlp (downloaded from the official releases, no root needed).
pub fn managed_ytdlp() -> PathBuf {
    dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("mutube").join("bin").join("yt-dlp")
}

/// How old the downloaded yt-dlp is (None = there is none).
pub fn managed_ytdlp_age() -> Option<std::time::Duration> {
    std::fs::metadata(managed_ytdlp()).ok()?.modified().ok()?.elapsed().ok()
}

/// The yt-dlp to run: `$MUTUBE_YTDLP` (tests, odd setups), else the downloaded copy, else the system one.
pub fn ytdlp_bin() -> std::ffi::OsString {
    if let Some(p) = std::env::var_os("MUTUBE_YTDLP") {
        return p;
    }
    let m = managed_ytdlp();
    if m.is_file() {
        m.into_os_string()
    } else {
        "yt-dlp".into()
    }
}

/// The JavaScript runtime yt-dlp can use to solve YouTube's challenges: deno first, then node, quickjs, bun.
/// Without one YouTube answers with "Sign in to confirm you're not a bot".
pub fn js_runtime() -> Option<&'static str> {
    static RT: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
    *RT.get_or_init(|| {
        let path = std::env::var_os("PATH")?;
        let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
        [("deno", "deno"), ("node", "node"), ("quickjs", "qjs"), ("bun", "bun")]
            .into_iter()
            .find(|(_, bin)| dirs.iter().any(|d| d.join(bin).is_file()))
            .map(|(name, _)| name)
    })
}

/// `None` = not probed yet, `Some(None)` = yt-dlp not found, `Some(Some(v))` = version `v`.
static YT_VERSION: std::sync::Mutex<Option<Option<String>>> = std::sync::Mutex::new(None);

/// The installed yt-dlp's version (probed once, then cached; `refresh_ytdlp` forgets it).
pub fn ytdlp_version() -> Option<String> {
    let mut g = YT_VERSION.lock().ok()?;
    if g.is_none() {
        let probed = Command::new(ytdlp_bin())
            .arg("--version")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        *g = Some(probed);
    }
    g.clone().flatten()
}

pub fn refresh_ytdlp() {
    if let Ok(mut g) = YT_VERSION.lock() {
        *g = None;
    }
}

pub fn ytdlp_present() -> bool {
    ytdlp_version().is_some()
}

/// Is *some* backend usable (yt-dlp installed, or an Invidious/Piped instance configured)?
pub fn available() -> bool {
    if api_backend().is_some() {
        return true;
    }
    if !ytdlp_present() {
        refresh_ytdlp(); // it may have been installed since the last look
    }
    ytdlp_present()
}

/// `--js-runtimes` / `--remote-components` arrived in yt-dlp 2025.11; older builds reject unknown options.
fn ytdlp_knows_js_flags() -> bool {
    ytdlp_version().map(|v| v.as_str() >= "2025.11.12").unwrap_or(false)
}

/// Split a command-line style string: spaces separate, quotes group, a backslash escapes the next character.
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                started = true;
            }
            (None, '\\') => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                    started = true;
                }
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            (None, c) => {
                cur.push(c);
                started = true;
            }
        }
    }
    if started {
        out.push(cur);
    }
    out
}

/// Arguments every yt-dlp call gets: the JavaScript runtime + solver scripts YouTube now requires, IPv4 (YouTube
/// distrusts many IPv6 addresses), and whatever the user typed into Settings.
pub fn ytdlp_args() -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    if ytdlp_knows_js_flags() {
        // yt-dlp only switches deno on by itself: enable whichever runtime is installed
        if let Some(rt) = js_runtime().filter(|r| *r != "deno") {
            a.push("--js-runtimes".into());
            a.push(rt.into());
        }
        // let it fetch its challenge-solver scripts when the packaged copy has none
        a.push("--remote-components".into());
        a.push("ejs:github".into());
    }
    if YT_IPV4.load(std::sync::atomic::Ordering::Relaxed) {
        a.push("--force-ipv4".into());
    }
    let extra = YT_EXTRA.lock().map(|g| g.clone()).unwrap_or_default();
    a.extend(split_args(&extra));
    a
}

/// A `yt-dlp` command with the common arguments already applied.
pub fn ytdlp_command() -> Command {
    let mut c = Command::new(ytdlp_bin());
    c.args(ytdlp_args());
    c
}

const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp";

/// Download the official yt-dlp release (it bundles the YouTube challenge solver) into Mutube's own folder and use
/// it from then on. Returns the new version. Blocking: run it on a thread.
pub fn update_ytdlp() -> Result<String, String> {
    use std::os::unix::fs::PermissionsExt;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(180)))
        .timeout_connect(Some(std::time::Duration::from_secs(15)))
        .build()
        .into();
    let mut resp = agent.get(YTDLP_URL).call().map_err(|e| format!("download failed: {e}"))?;
    let bytes = resp.body_mut().read_to_vec().map_err(|e| format!("download failed: {e}"))?;
    if bytes.len() < 100_000 || !bytes.starts_with(b"#!") {
        return Err("the download did not look like yt-dlp".into());
    }
    let dest = managed_ytdlp();
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("new");
    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    refresh_ytdlp();
    ytdlp_version().ok_or_else(|| "the downloaded yt-dlp does not run (it needs python: sudo pacman -S python)".to_string())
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
    let have_ytdlp = ytdlp_present();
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
        Some((piped, inst)) => crate::ytapi::audio_url(piped, &inst, id, q).or_else(|e| if ytdlp_present() { ytdlp_url(id) } else { Err(e) })?,
        None => ytdlp_url(id)?,
    };
    if let Ok(mut g) = URLS.lock() {
        g.get_or_insert_with(Default::default).insert(key, (url.clone(), std::time::Instant::now()));
    }
    Ok(url)
}

fn ytdlp_url(id: &str) -> Result<String, String> {
    let out = ytdlp_command().args(["-g", "-f", format_selector(), "--no-playlist", "--no-warnings"]).arg(watch_url(id)).output().map_err(|e| e.to_string())?;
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

/// Turn a raw yt-dlp / ffmpeg error into one short, actionable sentence.
pub fn friendly_error(e: &str) -> String {
    let l = e.to_lowercase();
    let msg = if l.contains("not a bot") || l.contains("sign in to confirm") {
        if js_runtime().is_none() {
            "YouTube login check. Install a JS runtime (sudo pacman -S deno), then update yt-dlp in Settings.".to_string()
        } else {
            "YouTube login check. Update yt-dlp and keep Force IPv4 on (Settings > YouTube).".to_string()
        }
    } else if l.contains("javascript runtime") || l.contains("js runtime") {
        "yt-dlp needs a JavaScript runtime: sudo pacman -S deno".to_string()
    } else if l.contains("could not run yt-dlp") {
        "yt-dlp is not installed: sudo pacman -S yt-dlp (or use Update yt-dlp in Settings)".to_string()
    } else if l.contains("video unavailable") || l.contains("private video") {
        "This video is unavailable.".to_string()
    } else if l.contains("http error 403") {
        "YouTube refused the request (403). Update yt-dlp in Settings.".to_string()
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

/// Candidate thumbnail URLs, best first (a second host, in case the first is blocked or slow for someone).
pub fn thumb_urls(id: &str) -> Vec<String> {
    vec![thumb_url(id), format!("https://img.youtube.com/vi/{id}/mqdefault.jpg")]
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
    Some(Track { title, artist, album: "YouTube".into(), duration, source: Source::Youtube(id), no: 0, disc: 0, mtime: 0, art: 0, tech: 0 })
}

fn run_flat(target: &str) -> Result<Vec<Track>, String> {
    let out = ytdlp_command()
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
            Err(e) if !ytdlp_present() => return Err(e),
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
                Err(e) if !ytdlp_present() => return Err(e),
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
    let mut child = ytdlp_command()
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
mod ytdlp_tests {
    use super::*;

    #[test]
    fn friendly_errors_are_short_and_actionable() {
        let raw = "ERROR: [youtube] uB2rhjulY4Q: Sign in to confirm you’re not a bot. Use --cookies-from-browser or --cookies for the authentication. See https://github.com/yt-dlp/yt-dlp/wiki/FAQ";
        let f = friendly_error(raw);
        assert!(f.contains("yt-dlp") && f.len() < 130, "{f}");
        let long = format!("ERROR: {}", "x".repeat(500));
        assert!(friendly_error(&long).chars().count() <= 141);
        assert!(friendly_error("could not run yt-dlp (No such file)").contains("pacman"));
        assert!(friendly_error("WARNING: No supported JavaScript runtime could be found").contains("deno"));
    }

    #[test]
    fn splits_user_arguments_like_a_shell() {
        assert_eq!(split_args(""), Vec::<String>::new());
        assert_eq!(split_args("  -v   --no-warnings "), vec!["-v", "--no-warnings"]);
        assert_eq!(
            split_args(r#"--extractor-args "youtube:player_client=tv,mweb" --cookies '/tmp/my cookies.txt'"#),
            vec!["--extractor-args", "youtube:player_client=tv,mweb", "--cookies", "/tmp/my cookies.txt"]
        );
        assert_eq!(split_args(r"a\ b c"), vec!["a b", "c"]);
    }

    #[test]
    fn thumbnails_have_a_second_host() {
        let u = thumb_urls("abc");
        assert_eq!(u.len(), 2);
        assert!(u[0].contains("i.ytimg.com") && u[1].contains("img.youtube.com"));
    }
}

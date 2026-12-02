//! Lyrics from LRCLIB (https://lrclib.net - free, no key). Synced (LRC) lyrics are preferred; plain text is the fallback.
//! Found lyrics are cached on disk so a song is only ever looked up once.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq)]
pub struct Lyrics {
    /// (seconds, line) sorted by time; empty when only plain lyrics exist.
    pub synced: Vec<(f32, String)>,
    pub plain: String,
    pub instrumental: bool,
}

#[derive(Clone)]
pub enum LyState {
    Loading,
    Ready(Lyrics),
    NotFound,
    Failed(String),
}

/// Parse `[mm:ss.xx] text` lines (several timestamps per line allowed).
pub fn parse_lrc(src: &str) -> Vec<(f32, String)> {
    let mut out = Vec::new();
    for line in src.lines() {
        let mut rest = line.trim();
        let mut times = Vec::new();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            let tag = &rest[1..end];
            let mut it = tag.splitn(2, ':');
            let (m, s) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
            match (m.parse::<f32>(), s.parse::<f32>()) {
                (Ok(m), Ok(s)) => times.push(m * 60.0 + s),
                _ => {} // metadata tag like [ar:Artist]
            }
            rest = rest[end + 1..].trim_start();
        }
        for t in times {
            out.push((t, rest.trim().to_string()));
        }
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// Index of the line being sung at `pos` (None before the first line).
pub fn current_line(lines: &[(f32, String)], pos: f32) -> Option<usize> {
    let n = lines.partition_point(|(t, _)| *t <= pos + 0.12);
    n.checked_sub(1)
}

/// Strip YouTube noise so the lookup matches: "(Official Video)", "[HD]", "ft. X", " - Topic" ...
pub fn clean_title(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.trim().trim_end_matches('-').trim().to_string()
}

pub fn clean_artist(s: &str) -> String {
    s.trim_end_matches(" - Topic").trim_end_matches("VEVO").trim().to_string()
}

fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

fn cache_path(artist: &str, title: &str) -> PathBuf {
    let dir = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("mutube").join("lyrics");
    let _ = std::fs::create_dir_all(&dir);
    let key: String = format!("{}__{}", artist.to_lowercase(), title.to_lowercase())
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .take(120)
        .collect();
    dir.join(format!("{key}.json"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hit {
    #[serde(default)]
    synced_lyrics: Option<String>,
    #[serde(default)]
    plain_lyrics: Option<String>,
    #[serde(default)]
    instrumental: bool,
}

fn to_lyrics(h: Hit) -> Option<Lyrics> {
    let synced = h.synced_lyrics.as_deref().map(parse_lrc).unwrap_or_default();
    let plain = h.plain_lyrics.unwrap_or_default();
    if synced.is_empty() && plain.trim().is_empty() && !h.instrumental {
        return None;
    }
    Some(Lyrics { synced, plain, instrumental: h.instrumental })
}

/// Blocking lookup (run on a worker thread). Ok(None) = LRCLIB has nothing for this song.
pub fn fetch(artist: &str, title: &str, album: &str, duration: f32) -> Result<Option<Lyrics>, String> {
    let artist = clean_artist(artist);
    let title = clean_title(title);
    let cp = cache_path(&artist, &title);
    if let Ok(txt) = std::fs::read_to_string(&cp) {
        if let Ok(l) = serde_json::from_str::<Lyrics>(&txt) {
            return Ok(Some(l));
        }
    }
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(12))).http_status_as_error(false).build().into();
    let ua = "mutube/1.0 (https://github.com/HonourableAF)";
    let mut url = format!("https://lrclib.net/api/get?artist_name={}&track_name={}", enc(&artist), enc(&title));
    if !album.is_empty() && album != "YouTube" {
        url.push_str(&format!("&album_name={}", enc(album)));
    }
    if duration > 1.0 {
        url.push_str(&format!("&duration={}", duration.round() as i64));
    }
    let mut found: Option<Lyrics> = None;
    let r = agent.get(&url).header("User-Agent", ua).call().map_err(|e| e.to_string())?;
    if r.status().as_u16() == 200 {
        let body = r.into_body().read_to_string().map_err(|e| e.to_string())?;
        found = serde_json::from_str::<Hit>(&body).ok().and_then(to_lyrics);
    }
    if found.is_none() {
        // fuzzy fallback: the search endpoint tolerates different album / spelling
        let url = format!("https://lrclib.net/api/search?track_name={}&artist_name={}", enc(&title), enc(&artist));
        let r = agent.get(&url).header("User-Agent", ua).call().map_err(|e| e.to_string())?;
        if r.status().as_u16() == 200 {
            let body = r.into_body().read_to_string().map_err(|e| e.to_string())?;
            if let Ok(list) = serde_json::from_str::<Vec<Hit>>(&body) {
                // prefer a synced result
                let mut all: Vec<Lyrics> = list.into_iter().filter_map(to_lyrics).collect();
                all.sort_by_key(|l| l.synced.is_empty());
                found = all.into_iter().next();
            }
        }
    }
    if let Some(l) = &found {
        if let Ok(s) = serde_json::to_string(l) {
            let _ = std::fs::write(cp, s);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lrc_with_metadata_and_multi_stamps() {
        let l = parse_lrc("[ar:X]\n[00:12.50] second\n[00:01.00][00:30.00]chorus\n[01:02.5]last");
        assert_eq!(l.len(), 4);
        assert_eq!(l[0], (1.0, "chorus".into()));
        assert_eq!(l[1].1, "second");
        assert!((l[3].0 - 62.5).abs() < 1e-3 || (l[2].0 - 62.5).abs() < 1e-3);
    }

    #[test]
    fn finds_current_line() {
        let l = parse_lrc("[00:05.00]a\n[00:10.00]b\n[00:20.00]c");
        assert_eq!(current_line(&l, 1.0), None);
        assert_eq!(current_line(&l, 5.0), Some(0));
        assert_eq!(current_line(&l, 15.0), Some(1));
        assert_eq!(current_line(&l, 99.0), Some(2));
    }

    #[test]
    fn cleans_youtube_titles() {
        assert_eq!(clean_title("Nightcall (Official Video) [HD]"), "Nightcall");
        assert_eq!(clean_artist("Kavinsky - Topic"), "Kavinsky");
        assert_eq!(enc("a b&c"), "a%20b%26c");
    }
}

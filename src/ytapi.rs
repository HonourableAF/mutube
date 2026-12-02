//! Optional Invidious / Piped backends: search, "related" radio and direct audio URLs without yt-dlp.
//! (ffmpeg is still needed to decode the audio.) Public instances come and go: the user chooses one in Settings.

use std::time::Duration;

use serde_json::Value;

use crate::library::{Source, Track};

fn get_json(url: &str) -> Result<Value, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).http_status_as_error(false).build().into();
    let r = agent.get(url).header("User-Agent", "mutube/1.0").call().map_err(|e| e.to_string())?;
    let code = r.status().as_u16();
    let body = r.into_body().read_to_string().map_err(|e| e.to_string())?;
    if code >= 400 {
        return Err(format!("instance answered HTTP {code}"));
    }
    serde_json::from_str(&body).map_err(|e| format!("instance sent invalid JSON ({e})"))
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

fn base(inst: &str) -> String {
    inst.trim().trim_end_matches('/').to_string()
}

fn mk(id: &str, title: &str, artist: &str, dur: f64) -> Option<Track> {
    if id.len() != 11 || title.is_empty() {
        return None;
    }
    Some(Track { title: title.into(), artist: artist.trim_end_matches(" - Topic").into(), album: "YouTube".into(), duration: dur as f32, source: Source::Youtube(id.into()), no: 0, disc: 0, mtime: 0 })
}

pub fn parse_invidious_list(v: &Value) -> Vec<Track> {
    v.as_array()
        .map(|a| a.iter().filter(|x| x["type"].as_str().map(|t| t == "video").unwrap_or(true)).filter_map(|x| mk(x["videoId"].as_str()?, x["title"].as_str()?, x["author"].as_str().unwrap_or("YouTube"), x["lengthSeconds"].as_f64().unwrap_or(0.0))).collect())
        .unwrap_or_default()
}

pub fn parse_piped_items(v: &Value) -> Vec<Track> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    let url = x["url"].as_str()?;
                    let id = url.split("v=").nth(1)?.split('&').next()?;
                    mk(id, x["title"].as_str()?, x["uploaderName"].as_str().unwrap_or("YouTube"), x["duration"].as_f64().unwrap_or(0.0))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// quality: 0 = best, 1 = balanced (<= ~160 kbit), 2 = smallest. `formats` = (bitrate bps, url).
fn pick_by_quality(mut formats: Vec<(u64, String)>, quality: u8) -> Option<String> {
    formats.sort_by_key(|f| f.0);
    match quality {
        2 => formats.first().map(|f| f.1.clone()),
        1 => formats.iter().rev().find(|f| f.0 <= 165_000).or(formats.first()).map(|f| f.1.clone()),
        _ => formats.last().map(|f| f.1.clone()),
    }
}

pub fn pick_invidious_audio(v: &Value, quality: u8) -> Option<String> {
    let f: Vec<(u64, String)> = v["adaptiveFormats"]
        .as_array()?
        .iter()
        .filter(|x| x["type"].as_str().map(|t| t.starts_with("audio/")).unwrap_or(false))
        .filter_map(|x| Some((x["bitrate"].as_str().and_then(|b| b.parse().ok()).or_else(|| x["bitrate"].as_u64())?, x["url"].as_str()?.to_string())))
        .collect();
    pick_by_quality(f, quality)
}

pub fn pick_piped_audio(v: &Value, quality: u8) -> Option<String> {
    let f: Vec<(u64, String)> = v["audioStreams"].as_array()?.iter().filter_map(|x| Some((x["bitrate"].as_u64()?, x["url"].as_str()?.to_string()))).collect();
    pick_by_quality(f, quality)
}

// ───────────────────────── network ─────────────────────────

pub fn search(piped: bool, inst: &str, q: &str) -> Result<Vec<Track>, String> {
    let b = base(inst);
    let t = if piped {
        parse_piped_items(&get_json(&format!("{b}/search?q={}&filter=videos", enc(q)))?["items"])
    } else {
        parse_invidious_list(&get_json(&format!("{b}/api/v1/search?q={}&type=video", enc(q)))?)
    };
    if t.is_empty() { Err("no results".into()) } else { Ok(t) }
}

pub fn related(piped: bool, inst: &str, id: &str) -> Result<Vec<Track>, String> {
    let b = base(inst);
    let t = if piped {
        parse_piped_items(&get_json(&format!("{b}/streams/{id}"))?["relatedStreams"])
    } else {
        parse_invidious_list(&get_json(&format!("{b}/api/v1/videos/{id}"))?["recommendedVideos"])
    };
    if t.is_empty() { Err("no related videos".into()) } else { Ok(t) }
}

pub fn audio_url(piped: bool, inst: &str, id: &str, quality: u8) -> Result<String, String> {
    let b = base(inst);
    let v = get_json(&if piped { format!("{b}/streams/{id}") } else { format!("{b}/api/v1/videos/{id}") })?;
    (if piped { pick_piped_audio(&v, quality) } else { pick_invidious_audio(&v, quality) }).ok_or_else(|| "instance returned no audio stream".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_invidious_search_and_related() {
        let v = json!([
            {"type":"video","videoId":"dQw4w9WgXcQ","title":"Never Gonna Give You Up","author":"Rick Astley - Topic","lengthSeconds":213},
            {"type":"channel","author":"x"},
            {"type":"video","videoId":"short","title":"bad id","author":"y","lengthSeconds":1}
        ]);
        let t = parse_invidious_list(&v);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].artist, "Rick Astley");
        assert_eq!(t[0].yt_id(), Some("dQw4w9WgXcQ"));
        assert_eq!(t[0].duration, 213.0);
    }

    #[test]
    fn parses_piped_items() {
        let v = json!([{"url":"/watch?v=dQw4w9WgXcQ","title":"Song","uploaderName":"Chan","duration":200}, {"url":"/channel/abc","title":"c"}]);
        let t = parse_piped_items(&v);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].yt_id(), Some("dQw4w9WgXcQ"));
    }

    #[test]
    fn picks_audio_by_quality() {
        let inv = json!({"adaptiveFormats":[
            {"type":"video/mp4","bitrate":"9000000","url":"v"},
            {"type":"audio/mp4","bitrate":"130000","url":"a130"},
            {"type":"audio/webm","bitrate":"160000","url":"a160"},
            {"type":"audio/webm","bitrate":"50000","url":"a50"}]});
        assert_eq!(pick_invidious_audio(&inv, 0).as_deref(), Some("a160"));
        assert_eq!(pick_invidious_audio(&inv, 1).as_deref(), Some("a160"));
        assert_eq!(pick_invidious_audio(&inv, 2).as_deref(), Some("a50"));
        let piped = json!({"audioStreams":[{"bitrate":128000,"url":"p128"},{"bitrate":251000,"url":"p251"}]});
        assert_eq!(pick_piped_audio(&piped, 0).as_deref(), Some("p251"));
        assert_eq!(pick_piped_audio(&piped, 1).as_deref(), Some("p128"));
    }
}

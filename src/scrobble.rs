//! Scrobbling to ListenBrainz (user token) and Last.fm (api key + secret + login).
//! Rules (same as Last.fm's): track longer than 30 s, scrobbled after half its length or 4 minutes of *playing* time.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ScrobbleCfg {
    pub lb_token: String,
    pub lastfm_key: String,
    pub lastfm_secret: String,
    pub lastfm_session: String,
    pub lastfm_user: String,
}

impl ScrobbleCfg {
    pub fn lb_on(&self) -> bool {
        !self.lb_token.trim().is_empty()
    }
    pub fn lastfm_on(&self) -> bool {
        !self.lastfm_session.is_empty() && !self.lastfm_key.is_empty() && !self.lastfm_secret.is_empty()
    }
    pub fn any(&self) -> bool {
        self.lb_on() || self.lastfm_on()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub artist: String,
    pub title: String,
    pub album: String,
    pub duration: f32,
}

pub fn now_ts() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

// ───────────────────────── when to scrobble ─────────────────────────

/// Tracks real listening time of the current song (seeking does not count).
pub struct Tracker {
    dur: f32,
    played: f32,
    last_pos: f32,
    pub started_at: u64,
    done: bool,
}

impl Tracker {
    pub fn new(dur: f32, now: u64) -> Self {
        Self { dur, played: 0.0, last_pos: 0.0, started_at: now, done: false }
    }
    /// Feed the playback position; returns true exactly once when the song qualifies for a scrobble.
    pub fn update(&mut self, pos: f32, playing: bool) -> bool {
        let d = pos - self.last_pos;
        self.last_pos = pos;
        if playing && (0.0..=2.5).contains(&d) {
            self.played += d; // small forward steps only: a seek is not listening
        }
        if self.done || self.dur < 30.0 {
            return false;
        }
        if self.played >= (self.dur / 2.0).min(240.0) {
            self.done = true;
            return true;
        }
        false
    }
}

// ───────────────────────── Last.fm ─────────────────────────

/// Last.fm request signature: md5 of the sorted `name+value` pairs followed by the shared secret.
pub fn lastfm_sig(params: &[(&str, String)], secret: &str) -> String {
    let mut p: Vec<&(&str, String)> = params.iter().filter(|(k, _)| *k != "format" && *k != "callback").collect();
    p.sort_by(|a, b| a.0.cmp(b.0));
    let mut s = String::new();
    for (k, v) in p {
        s.push_str(k);
        s.push_str(v);
    }
    s.push_str(secret);
    format!("{:x}", md5::compute(s.as_bytes()))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(12))).http_status_as_error(false).build().into()
}

fn lastfm_call(cfg: &ScrobbleCfg, mut params: Vec<(&'static str, String)>) -> Result<String, String> {
    params.push(("api_key", cfg.lastfm_key.clone()));
    params.push(("sk", cfg.lastfm_session.clone()));
    let sig = lastfm_sig(&params, &cfg.lastfm_secret);
    params.push(("api_sig", sig));
    params.push(("format", "json".into()));
    post_form("https://ws.audioscrobbler.com/2.0/", &params)
}

fn post_form(url: &str, params: &[(&str, String)]) -> Result<String, String> {
    let body = params.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&");
    let r = agent().post(url).header("Content-Type", "application/x-www-form-urlencoded").send(body.as_bytes()).map_err(|e| e.to_string())?;
    let code = r.status().as_u16();
    let text = r.into_body().read_to_string().map_err(|e| e.to_string())?;
    if code >= 400 || text.contains("\"error\"") {
        return Err(format!("{code}: {}", text.chars().take(160).collect::<String>()));
    }
    Ok(text)
}

use crate::util::url_enc as enc;

/// One-time login: exchanges username + password for a permanent session key (the password is never stored).
pub fn lastfm_login(key: &str, secret: &str, user: &str, pass: &str) -> Result<String, String> {
    let mut params: Vec<(&str, String)> = vec![("method", "auth.getMobileSession".into()), ("username", user.into()), ("password", pass.into()), ("api_key", key.into())];
    let sig = lastfm_sig(&params, secret);
    params.push(("api_sig", sig));
    params.push(("format", "json".into()));
    let text = post_form("https://ws.audioscrobbler.com/2.0/", &params)?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    v["session"]["key"].as_str().map(|s| s.to_string()).ok_or_else(|| "no session key in reply".into())
}

// ───────────────────────── ListenBrainz ─────────────────────────

pub fn lb_payload(kind: &str, m: &Meta, ts: u64) -> serde_json::Value {
    let mut listen = serde_json::json!({
        "track_metadata": {
            "artist_name": m.artist, "track_name": m.title, "release_name": m.album,
            "additional_info": { "media_player": "mutube", "submission_client": "mutube", "duration_ms": (m.duration * 1000.0) as u64 }
        }
    });
    if kind == "single" {
        listen["listened_at"] = serde_json::json!(ts);
    }
    serde_json::json!({ "listen_type": kind, "payload": [listen] })
}

fn lb_send(cfg: &ScrobbleCfg, kind: &str, m: &Meta, ts: u64) -> Result<(), String> {
    let r = agent()
        .post("https://api.listenbrainz.org/1/submit-listens")
        .header("Authorization", &format!("Token {}", cfg.lb_token.trim()))
        .header("Content-Type", "application/json")
        .send(lb_payload(kind, m, ts).to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    if r.status().as_u16() >= 400 {
        return Err(format!("ListenBrainz HTTP {}", r.status().as_u16()));
    }
    Ok(())
}

// ───────────────────────── worker ─────────────────────────

pub enum Job {
    NowPlaying(Meta),
    Scrobble(Meta, u64),
    Config(ScrobbleCfg),
}

/// Background worker: sends jobs, retrying failed scrobbles every 30 s (e.g. while offline).
#[derive(Clone)]
pub struct Scrobbler {
    tx: Sender<Job>,
}

impl Scrobbler {
    pub fn new(cfg: ScrobbleCfg) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || worker(rx, cfg));
        Self { tx }
    }
    pub fn now_playing(&self, m: Meta) {
        let _ = self.tx.send(Job::NowPlaying(m));
    }
    pub fn scrobble(&self, m: Meta, ts: u64) {
        let _ = self.tx.send(Job::Scrobble(m, ts));
    }
    pub fn set_config(&self, c: ScrobbleCfg) {
        let _ = self.tx.send(Job::Config(c));
    }
}

fn worker(rx: Receiver<Job>, mut cfg: ScrobbleCfg) {
    // (song, start time, attempts, services that already have it: bit 1 = ListenBrainz, bit 2 = Last.fm)
    let mut pending: Vec<(Meta, u64, u8, u8)> = Vec::new();
    let mut last_retry = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Job::Config(c)) => cfg = c,
            Ok(Job::NowPlaying(m)) => {
                if cfg.lb_on() {
                    let _ = lb_send(&cfg, "playing_now", &m, 0);
                }
                if cfg.lastfm_on() {
                    let mut p = vec![("method", "track.updateNowPlaying".to_string()), ("artist", m.artist.clone()), ("track", m.title.clone())];
                    if !m.album.is_empty() {
                        p.push(("album", m.album.clone()));
                    }
                    let _ = lastfm_call(&cfg, p);
                }
            }
            Ok(Job::Scrobble(m, ts)) => pending.push((m, ts, 0, 0)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            Err(_) => {}
        }
        if !pending.is_empty() && (last_retry.elapsed() > Duration::from_secs(30) || pending.iter().any(|p| p.2 == 0)) {
            last_retry = Instant::now();
            pending.retain_mut(|(m, ts, tries, done)| {
                *tries = tries.saturating_add(1);
                // a retry only goes to the service that has not accepted the scrobble yet (no duplicates)
                if cfg.lb_on() && *done & 1 == 0 && lb_send(&cfg, "single", m, *ts).is_ok() {
                    *done |= 1;
                }
                if cfg.lastfm_on() && *done & 2 == 0 {
                    let p = vec![("method", "track.scrobble".to_string()), ("artist", m.artist.clone()), ("track", m.title.clone()), ("timestamp", ts.to_string()), ("album", m.album.clone())];
                    if lastfm_call(&cfg, p).is_ok() {
                        *done |= 2;
                    }
                }
                let ok = (!cfg.lb_on() || *done & 1 != 0) && (!cfg.lastfm_on() || *done & 2 != 0);
                !(ok || *tries > 20) // give up after ~10 minutes of failures
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lastfm_signature_matches_documented_algorithm() {
        // sorted: api_key, method, token ... then secret appended; `format` is excluded
        let p = vec![("method", "auth.getSession".to_string()), ("api_key", "xxx".to_string()), ("token", "yyy".to_string()), ("format", "json".to_string())];
        let expect = format!("{:x}", md5::compute(b"api_keyxxxmethodauth.getSessiontokenyyyZZZ"));
        assert_eq!(lastfm_sig(&p, "ZZZ"), expect);
    }

    #[test]
    fn scrobbles_after_half_the_song_but_not_for_seeks_or_short_tracks() {
        let mut t = Tracker::new(200.0, 0);
        let mut fired = 0;
        let mut pos = 0.0;
        while pos < 150.0 {
            pos += 1.0;
            if t.update(pos, true) {
                fired += 1;
                assert!((99.0..=102.0).contains(&pos), "fired at {pos}");
            }
        }
        assert_eq!(fired, 1);
        // seeking straight to the middle does not count as listening
        let mut t = Tracker::new(200.0, 0);
        assert!(!t.update(0.5, true));
        assert!(!t.update(120.0, true));
        assert!(!t.update(121.0, true));
        // pausing does not count; short tracks never scrobble
        let mut t = Tracker::new(200.0, 0);
        for i in 0..300 {
            assert!(!t.update(i as f32 * 0.0 + 1.0 + (i % 2) as f32 * 0.0, false));
        }
        let mut s = Tracker::new(20.0, 0);
        for i in 0..40 {
            assert!(!s.update(i as f32, true));
        }
        // long tracks are capped at 4 minutes
        let mut l = Tracker::new(1200.0, 0);
        let mut hit = 0.0;
        for i in 1..=300 {
            if l.update(i as f32, true) {
                hit = i as f32;
            }
        }
        assert!((239.0..=241.0).contains(&hit), "{hit}");
    }

    #[test]
    fn listenbrainz_payload_shape() {
        let m = Meta { artist: "A".into(), title: "T".into(), album: "L".into(), duration: 180.0 };
        let v = lb_payload("single", &m, 1700000000);
        assert_eq!(v["listen_type"], "single");
        assert_eq!(v["payload"][0]["listened_at"], 1700000000u64);
        assert_eq!(v["payload"][0]["track_metadata"]["artist_name"], "A");
        let n = lb_payload("playing_now", &m, 0);
        assert!(n["payload"][0].get("listened_at").is_none());
    }
}

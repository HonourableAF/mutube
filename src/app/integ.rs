//! Scrobbling + Discord presence hooks (driven from the UI tick).

use super::*;
use crate::{discord, scrobble};

impl App {
    /// UI-side bookkeeping only (recent songs / radio history). Scrobbling and Discord presence live in the
    /// engine thread (`Live`) so they keep working while the window is hidden and no frames are drawn.
    pub(super) fn tick_integrations2(&mut self) {
        let key = self.current.as_ref().map(|t| t.thumb_key()).unwrap_or_default();
        if key != self.np_key {
            self.np_key = key;
            if let Some(t) = self.current.clone() {
                self.cfg.recent.retain(|x| !x.same(&t));
                self.cfg.recent.insert(0, t);
                self.cfg.recent.truncate(12);
                self.dirty = true;
            }
            // remember what was played (radio never repeats recent songs)
            if let Some(id) = self.current.as_ref().and_then(|t| t.yt_id()) {
                self.recent_ids.push_back(id.to_string());
                while self.recent_ids.len() > 150 {
                    self.recent_ids.pop_front();
                }
            }
        }
    }

    /// (Re)create the Discord worker after the application id changed, and refresh scrobbling flags.
    pub(super) fn restart_discord(&mut self) {
        let worker = (!self.cfg.discord_id.trim().is_empty()).then(|| discord::Worker::new(&self.cfg.discord_id));
        if let Ok(mut l) = self.live.lock() {
            l.discord = worker;
            l.scrobble_on = self.cfg.scrobble.any();
            l.force();
        }
    }

    pub(super) fn sync_live(&mut self) {
        if let Ok(mut l) = self.live.lock() {
            l.scrobble_on = self.cfg.scrobble.any();
        }
    }

    /// Mirror YouTube settings into the global state used by the background threads.
    pub(super) fn apply_yt_settings(&mut self) {
        youtube::QUALITY.store(self.cfg.yt_quality, Ordering::Relaxed);
        youtube::set_ytdlp_options(&self.cfg.yt_args, self.cfg.yt_ipv4);
        youtube::set_backend(youtube::Backend { kind: self.cfg.yt_backend, instance: self.cfg.yt_instance.clone() });
        self.yt_ok = youtube::available();
    }

    pub(super) fn is_kept(&self, id: &str) -> bool {
        self.cfg.kept.iter().any(|k| k == id)
    }

    /// Download the official yt-dlp (it bundles the YouTube challenge solver) in the background and use it from then on.
    pub(super) fn update_ytdlp(&mut self) {
        if self.ytdlp_busy {
            return;
        }
        self.ytdlp_busy = true;
        self.toast("Updating yt-dlp…");
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::YtdlpUpdated(youtube::update_ytdlp()));
            ctx.request_repaint();
        });
    }

    /// After a YouTube "login check" error: refresh yt-dlp once per session (unless it was updated a moment ago).
    pub(super) fn on_stream_error(&mut self, err: &str) {
        let l = err.to_lowercase();
        let login_check = l.contains("not a bot") || l.contains("sign in to confirm");
        let stale = youtube::managed_ytdlp_age().map(|a| a.as_secs() > 6 * 3600).unwrap_or(true);
        if login_check && stale && !self.ytdlp_auto_tried && !self.ytdlp_busy {
            self.ytdlp_auto_tried = true;
            self.update_ytdlp();
        }
    }

    /// Keep this track permanently (downloads it into the kept folder with progress), or release it.
    pub(super) fn toggle_keep(&mut self, id: &str) {
        if self.is_kept(id) {
            self.cfg.kept.retain(|k| k != id);
            if let Some(p) = youtube::kept(id) {
                let _ = std::fs::remove_file(p);
            }
            self.toast("No longer kept offline");
            self.dirty = true;
            return;
        }
        if let Some(c) = youtube::cached(id) {
            // already downloaded: just move the file
            let dest = youtube::kept_dir().join(c.file_name().unwrap_or_default());
            if std::fs::copy(&c, &dest).is_ok() {
                self.cfg.kept.push(id.to_string());
                self.toast("Kept offline");
                self.dirty = true;
                return;
            }
        }
        if !youtube::ytdlp_present() {
            self.toast("Keeping tracks offline needs yt-dlp");
            return;
        }
        self.toast("Downloading to keep…");
        let (tx, ctx, prog, id2) = (self.tx.clone(), self.ctx.clone(), self.dl_progress.clone(), id.to_string());
        std::thread::spawn(move || {
            let r = youtube::download_to(&id2, &youtube::kept_dir(), Some(&prog));
            let _ = tx.send(Msg::Kept(id2, r));
            ctx.request_repaint();
        });
    }
}

/// Scrobbling + Discord presence state, driven by the engine thread every 100 ms.
pub(super) struct Live {
    pub discord: Option<discord::Worker>,
    pub scrobbler: scrobble::Scrobbler,
    pub scrobble_on: bool,
    tracker: Option<scrobble::Tracker>,
    gen: u64,
    key: String,
    playing: bool,
    shown: bool,
    force: bool,
    last_pos: f32,
}

impl Live {
    pub fn new(scrobbler: scrobble::Scrobbler) -> Self {
        Self { discord: None, scrobbler, scrobble_on: false, tracker: None, gen: u64::MAX, key: String::new(), playing: false, shown: false, force: false, last_pos: 0.0 }
    }

    pub fn force(&mut self) {
        self.force = true;
    }

    /// `track` is what the engine believes is current; `playing` = audio is actually running.
    pub fn tick(&mut self, track: Option<&Track>, gen: u64, pos: f32, playing: bool) {
        let key = track.map(|t| t.thumb_key()).unwrap_or_default();
        let mut dirty = std::mem::take(&mut self.force);
        if gen != self.gen || key != self.key {
            self.gen = gen;
            self.key = key;
            self.tracker = track.map(|t| scrobble::Tracker::new(t.duration, scrobble::now_ts()));
            if let (Some(t), true) = (track, self.scrobble_on) {
                self.scrobbler.now_playing(meta(t));
            }
            dirty = true;
        }
        if playing != self.playing {
            self.playing = playing;
            dirty = true;
        }
        // a jump in position (user seeked) changes the progress bar Discord shows
        if playing && (pos - (self.last_pos + 0.1)).abs() > 2.5 {
            dirty = true;
        }
        self.last_pos = pos;
        if self.scrobble_on {
            if let (Some(tr), Some(t)) = (self.tracker.as_mut(), track) {
                if tr.update(pos, playing) {
                    self.scrobbler.scrobble(meta(t), tr.started_at);
                }
            }
        }
        if dirty {
            self.push_presence(track, pos, playing);
        }
    }

    fn push_presence(&mut self, track: Option<&Track>, pos: f32, playing: bool) {
        let Some(w) = &self.discord else { return };
        match track.filter(|_| playing) {
            Some(t) => {
                let start = scrobble::now_ts().saturating_sub(pos as u64);
                w.set(Some(discord::Activity {
                    title: t.title.clone(),
                    artist: t.artist.clone(),
                    start: Some(start),
                    end: (t.duration > 1.0).then(|| start + t.duration as u64),
                    image_url: t.yt_id().map(youtube::thumb_url),
                }));
                self.shown = true;
            }
            None => {
                if self.shown {
                    w.set(None);
                    self.shown = false;
                }
            }
        }
    }
}

fn meta(t: &Track) -> scrobble::Meta {
    scrobble::Meta { artist: t.artist.clone(), title: t.title.clone(), album: t.album.clone(), duration: t.duration }
}

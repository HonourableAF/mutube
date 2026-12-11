//! Desktop integration: MPRIS media keys, the now-playing feed + control socket, spectrum streaming.

use super::*;
use souvlaki::{MediaControlEvent, SeekDirection};

impl App {
    pub(super) fn init_integrations(&mut self, ctx: &egui::Context) {
        let c = ctx.clone();
        let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(move || c.request_repaint());
        // Play / pause / next / previous / stop go through the hub so they still work while the window is hidden
        // on another workspace (and therefore not drawing); everything else takes the normal channels.
        let remote = remote::Remote::new(self.player.clone(), self.auto.clone(), self.tx.clone(), ctx.clone(), self.ffmpeg_ok, self.yt_ok);
        let bg_remote = remote.clone();
        let hub = remote::Hub::new(repaint.clone(), remote);
        self.hub = Some(hub.clone());
        let h = hub.clone();
        let ipc_hook: Arc<dyn Fn(&str) -> bool + Send + Sync> = Arc::new(move |line| match remote::Cmd::from_line(line) {
            Some(c) => {
                h.submit(c);
                true
            }
            None => false,
        });
        self.ipc = Ipc::start(&ipc::runtime_dir(), repaint.clone(), ipc_hook);
        let media_hook: Arc<dyn Fn(&MediaControlEvent) -> bool + Send + Sync> = Arc::new(move |e| match remote::Cmd::from_media(e) {
            Some(c) => {
                hub.submit(c);
                true
            }
            None => false,
        });
        self.media = Media::new(repaint, media_hook);
        if let Some(m) = self.media.as_ref() {
            spawn_media_fallback(bg_remote, m.out(), self.ui_beat.clone(), self.cover_hint.clone());
        }
    }

    fn is_playing(&self) -> bool {
        self.has_audio && !self.paused
    }

    pub(super) fn stop_all(&mut self) {
        self.with_player_mut(|p| p.stop());
        self.play_gen += 1;
        self.has_audio = false;
        self.paused = false;
        self.loading = None;
        self.seeking = false;
        self.seek_ui = None;
        self.media_dirty = true;
        self.sync_auto(false);
    }

    /// Run a transport command the UI claimed from the hub (the background worker handles it when the UI does not).
    fn run_transport(&mut self, c: remote::Cmd) {
        use remote::Cmd;
        match c {
            Cmd::Toggle => self.toggle_play(),
            Cmd::Play if !self.is_playing() => self.toggle_play(),
            Cmd::Pause if self.is_playing() => self.toggle_play(),
            Cmd::Next => self.advance(false),
            Cmd::Prev => self.prev(),
            Cmd::Stop => self.stop_all(),
            Cmd::SeekTo(t) => self.seek_to(t),
            Cmd::SeekBy(d) => self.seek_rel(d),
            _ => {}
        }
    }

    pub(super) fn poll_integrations(&mut self, ctx: &egui::Context) {
        if let Ok(mut b) = self.ui_beat.lock() {
            *b = Instant::now();
        }
        let queued = self.hub.as_ref().map(|h| h.take_all()).unwrap_or_default();
        for c in queued {
            self.run_transport(c);
        }
        let cmds: Vec<String> = self.ipc.as_ref().map(|i| i.rx.try_iter().collect()).unwrap_or_default();
        for c in cmds {
            self.handle_cmd(&c);
        }
        let evs: Vec<MediaControlEvent> = self.media.as_ref().map(|m| m.rx.try_iter().collect()).unwrap_or_default();
        for e in evs {
            self.handle_media(ctx, e);
        }
        self.publish_feed();
        self.sync_media();
        self.stream_bars();
    }

    /// Commands from `mutube --next`, rice scripts, keybinds ...
    fn handle_cmd(&mut self, line: &str) {
        let mut parts = line.split_whitespace();
        let cmd = parts.next().unwrap_or("");
        let arg = parts.next();
        match cmd {
            "toggle" => self.toggle_play(),
            "play" if !self.is_playing() => self.toggle_play(),
            "pause" if self.is_playing() => self.toggle_play(),
            "stop" => self.stop_all(),
            "next" => self.advance(false),
            "prev" => self.prev(),
            "shuffle" => {
                self.cfg.shuffle = !self.cfg.shuffle;
                self.dirty = true;
            }
            "repeat" => {
                self.cfg.repeat = match self.cfg.repeat {
                    Repeat::Off => Repeat::All,
                    Repeat::All => Repeat::One,
                    Repeat::One => Repeat::Off,
                };
                self.dirty = true;
            }
            "viz" => {
                self.cfg.theme.show_viz = !self.cfg.theme.show_viz;
                self.dirty = true;
            }
            "like" => {
                if let Some(t) = self.current.clone() {
                    self.add_to_playlist(0, t);
                }
            }
            "vol" => {
                if let Some(v) = arg.and_then(|a| a.parse::<f32>().ok()) {
                    let rel = arg.map(|a| a.starts_with('+') || a.starts_with('-')).unwrap_or(false);
                    let target = if rel { self.cfg.volume * 100.0 + v } else { v };
                    self.set_volume((target / 100.0).clamp(0.0, 1.0));
                }
            }
            "seek" => {
                if let Some(v) = arg.and_then(|a| a.parse::<f32>().ok()) {
                    if arg.map(|a| a.starts_with('+') || a.starts_with('-')).unwrap_or(false) {
                        self.seek_rel(v);
                    } else {
                        self.seek_to(v);
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_media(&mut self, ctx: &egui::Context, e: MediaControlEvent) {
        match e {
            MediaControlEvent::Play if !self.is_playing() => self.toggle_play(),
            MediaControlEvent::Pause if self.is_playing() => self.toggle_play(),
            MediaControlEvent::Toggle => self.toggle_play(),
            MediaControlEvent::Next => self.advance(false),
            MediaControlEvent::Previous => self.prev(),
            MediaControlEvent::Stop => self.stop_all(),
            MediaControlEvent::Seek(d) => self.seek_rel(if d == SeekDirection::Forward { 5.0 } else { -5.0 }),
            MediaControlEvent::SeekBy(d, by) => {
                let s = by.as_secs_f32();
                self.seek_rel(if d == SeekDirection::Forward { s } else { -s });
            }
            MediaControlEvent::SetPosition(p) => self.seek_to(p.0.as_secs_f32()),
            MediaControlEvent::SetVolume(v) => self.set_volume(v as f32),
            MediaControlEvent::Raise => ctx.send_viewport_cmd(egui::ViewportCommand::Focus),
            MediaControlEvent::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            _ => {}
        }
    }

    fn state_name(&self) -> &'static str {
        match (&self.current, self.has_audio, self.paused) {
            (None, _, _) => "stopped",
            (_, true, false) => "playing",
            (_, true, true) => "paused",
            _ => {
                if self.loading.is_some() {
                    "loading"
                } else {
                    "stopped"
                }
            }
        }
    }

    /// Keep `now.json` and the socket subscribers up to date.
    fn publish_feed(&mut self) {
        if self.ipc.is_none() {
            return;
        }
        let state = self.state_name();
        let cur = self.current.clone();
        let acc = self.accent_rgb();
        let cover = cur.as_ref().and_then(|t| self.thumbs.cover_file(t)).map(|p| p.display().to_string());
        let rep = match self.cfg.repeat {
            Repeat::Off => "off",
            Repeat::All => "all",
            Repeat::One => "one",
        };
        let key = format!(
            "{}|{}|{:.2}|{}|{}|{}|{:?}|{}|{}|{}",
            cur.as_ref().map(|t| t.uid()).unwrap_or_default(),
            state,
            self.cfg.volume,
            self.cfg.shuffle,
            rep,
            self.cfg.queue.len(),
            acc,
            cover.is_some(),
            self.cfg.eq.on,
            self.cfg.eq.level
        );
        let tick = state == "playing" && self.feed_last.elapsed() >= Duration::from_secs(1);
        if key == self.feed_key && !tick {
            return;
        }
        let json = serde_json::json!({
            "event": "state",
            "state": state,
            "title": cur.as_ref().map(|t| t.title.clone()),
            "artist": cur.as_ref().map(|t| t.artist.clone()),
            "album": cur.as_ref().map(|t| t.album.clone()),
            "duration": cur.as_ref().map(|t| t.duration),
            "position": self.display_pos(),
            "source": cur.as_ref().map(|t| if t.is_yt() { "youtube" } else { "local" }),
            "uid": cur.as_ref().map(|t| t.uid()),
            "accent": format!("#{:02x}{:02x}{:02x}", acc[0], acc[1], acc[2]),
            "cover": cover,
            "volume": (self.cfg.volume * 100.0).round() as i32,
            "shuffle": self.cfg.shuffle,
            "repeat": rep,
            "autoplay": self.cfg.autoplay,
            "queue": self.cfg.queue.len(),
            "equalizer": self.cfg.eq.on,
            "levelling": self.cfg.eq.level,
        })
        .to_string();
        if let Some(i) = self.ipc.as_ref() {
            i.publish_state(&json);
        }
        self.feed_key = key;
        self.feed_last = Instant::now();
    }

    /// Spectrum bars for subscribers (radial menus, screen glow, ...), ~30 fps.
    fn stream_bars(&mut self) {
        let Some(i) = self.ipc.as_ref() else { return };
        if !i.has_bar_subscribers() || self.viz_last.elapsed() < Duration::from_millis(33) {
            return;
        }
        let v: Vec<String> = self.analyzer.bars.iter().map(|b| format!("{b:.2}")).collect();
        i.broadcast_bars(&format!("{{\"event\":\"bars\",\"v\":[{}]}}", v.join(",")));
        self.viz_last = Instant::now();
    }

    /// MPRIS: metadata, cover and play state for media keys / the shell's media widget (Noctalia, KDE, ...) / playerctl.
    fn sync_media(&mut self) {
        if self.media.is_none() {
            return;
        }
        let state = match self.state_name() {
            "playing" | "loading" => PlayState::Playing,
            "paused" => PlayState::Paused,
            _ => PlayState::Stopped,
        };
        let cur = self.current.clone();
        let pos = self.display_pos();
        let uid = cur.as_ref().map(|t| t.uid()).unwrap_or_default();
        let cover_now = cur.as_ref().and_then(|t| self.thumbs.cover_file(t));
        let track_changed = uid != self.media_uid || (cover_now.is_some() && !self.media_cover);
        // MPRIS has no position signal: clients poll it, so keep the stored position fresh while playing
        let tick = state == PlayState::Playing && self.media_pos_at.elapsed() >= Duration::from_secs(1);
        let state_changed = Some(state) != self.media_state || self.media_dirty || tick;
        let Some(media) = self.media.as_mut() else { return };
        if track_changed {
            if let Some(t) = &cur {
                let url = cover_now
                    .as_ref()
                    .map(|p| format!("file://{}", p.display()))
                    .or_else(|| if let Source::Youtube(id) = &t.source { Some(youtube::thumb_url(id)) } else { None });
                media.set_track(&t.title, &t.artist, &t.album, url.as_deref(), t.duration);
                if let Some(u) = &url {
                    if let Ok(mut h) = self.cover_hint.lock() {
                        *h = (uid.clone(), u.clone());
                    }
                }
            }
            self.media_uid = uid;
            self.media_cover = cover_now.is_some();
        }
        if state_changed || track_changed {
            media.set_state(state, pos);
            self.media_state = Some(state);
            self.media_dirty = false;
            self.media_pos_at = Instant::now();
        }
    }
}

/// While the window is not being drawn (another workspace, a scratchpad) the UI loop - which normally feeds MPRIS -
/// does not run, so a shell widget would show a stale track, play state and position. This thread takes over then,
/// reading the shared player / queue state, and goes quiet again as soon as the UI draws.
fn spawn_media_fallback(
    remote: remote::Remote,
    out: crate::media::MediaOut,
    beat: Arc<Mutex<Instant>>,
    cover_hint: Arc<Mutex<(String, String)>>,
) {
    let _ = std::thread::Builder::new().name("mpris-fallback".into()).spawn(move || {
        let mut last_uid = String::new();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let ui_alive = beat.lock().map(|t| t.elapsed() < Duration::from_millis(2500)).unwrap_or(true);
            if ui_alive {
                last_uid.clear(); // the UI owns MPRIS again; republish from scratch if we ever take over once more
                continue;
            }
            let snap = remote.auto.lock().ok().map(|s| {
                (s.current_track(), s.has_audio, s.paused)
            });
            let Some((track, has_audio, paused)) = snap else { continue };
            let pos = remote.player.lock().ok().and_then(|g| g.as_ref().map(|p| p.pos())).unwrap_or(0.0);
            let (state, track) = match track {
                Some(t) if has_audio => (if paused { PlayState::Paused } else { PlayState::Playing }, Some(t)),
                _ => (PlayState::Stopped, None),
            };
            if let Some(t) = &track {
                let uid = t.uid();
                if uid != last_uid {
                    let cover = match cover_hint.lock() {
                        Ok(h) if h.0 == uid && !h.1.is_empty() => Some(h.1.clone()),
                        _ => match &t.source {
                            Source::Youtube(id) => Some(youtube::thumb_url(id)),
                            _ => None,
                        },
                    };
                    if !out.set_track(&t.title, &t.artist, &t.album, cover.as_deref(), t.duration) {
                        return;
                    }
                    last_uid = uid;
                }
            }
            if !out.set_state(state, pos) {
                return;
            }
        }
    });
}

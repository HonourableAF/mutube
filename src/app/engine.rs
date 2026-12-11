//! Background playback engine: pre-opens the next track and hands it to the player for gapless playback or a
//! crossfade, detects end-of-track, and still works when the window is on another workspace (no UI frames).

use super::*;
use crate::player::Prepared;

/// Snapshot the engine thread uses so it can start the next track without waiting for the UI event loop.
pub(super) struct AutoState {
    pub queue: Vec<Track>,
    pub idx: Option<usize>,
    pub repeat: Repeat,
    pub shuffle: bool,
    pub rng: u64,
    pub play_gen: u64,
    /// Armed while something is actively playing (not paused, not loading).
    pub armed: bool,
    /// Becomes true once we observe the sink non-empty; prevents a false "end" right after start.
    pub ever_live: bool,
    pub volume: f32,
    /// UI-mirrored transport state, so the background worker can run play / pause / next with the window hidden.
    pub has_audio: bool,
    pub paused: bool,
    /// A track is loading or a seek is in flight (the play button ignores presses meanwhile).
    pub busy: bool,
    /// Length of the playing track (0 = unknown).
    pub cur_dur: f32,
    pub gapless: bool,
    /// Crossfade length in seconds (0 = off).
    pub crossfade: f32,
    /// The track that will follow (queue index) and its pre-opened audio.
    pub next: Option<usize>,
    pub ready: Option<Prepared>,
    pub preparing: bool,
    /// Bumped whenever a prepared next track is invalidated, so late results from helper threads are dropped.
    pub token: u64,
    /// The track the UI is actually playing (it need not be in the queue), and the queue index at that moment.
    pub cur: Option<Track>,
    pub cur_at: Option<usize>,
}

impl AutoState {
    pub fn new(cfg: &Persist) -> Self {
        Self {
            queue: cfg.queue.clone(),
            idx: cfg.queue_idx,
            repeat: cfg.repeat,
            shuffle: cfg.shuffle,
            rng: 0x9E3779B97F4A7C15,
            play_gen: 0,
            armed: false,
            ever_live: false,
            volume: cfg.volume,
            has_audio: false,
            paused: false,
            busy: false,
            cur_dur: 0.0,
            gapless: cfg.gapless,
            crossfade: cfg.crossfade,
            next: None,
            ready: None,
            preparing: false,
            token: 0,
            cur: None,
            cur_at: None,
        }
    }

    /// The playing track: the UI's own if the queue has not moved on since (a track started from search or the
    /// library is not in the queue), else the queue entry (a hidden next / prev changed the index).
    pub fn current_track(&self) -> Option<Track> {
        if self.cur.is_some() && self.idx == self.cur_at {
            return self.cur.clone();
        }
        self.idx.and_then(|i| self.queue.get(i).cloned())
    }

    /// Which queue index follows the current one (same rules as the manual Next button).
    fn pick_next(&mut self) -> Option<usize> {
        let n = self.queue.len();
        if n == 0 {
            return None;
        }
        let cur = self.idx.unwrap_or(0);
        if self.repeat == Repeat::One {
            Some(cur)
        } else if self.shuffle && n > 1 {
            self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let mut j = ((self.rng >> 33) % n as u64) as usize;
            if j == cur {
                j = (j + 1) % n;
            }
            Some(j)
        } else if cur + 1 < n {
            Some(cur + 1)
        } else if self.repeat == Repeat::All {
            Some(0)
        } else {
            None
        }
    }
}

/// Open a track's audio without touching the UI. None = needs a download first.
pub(super) fn prepare(track: &Track, ffmpeg_ok: bool, yt_ok: bool) -> Option<Prepared> {
    match &track.source {
        Source::Local(p) => Some(Prepared::File(p.clone())),
        Source::Youtube(id) => {
            if let Some(k) = youtube::kept(id) {
                return Some(Prepared::File(k));
            }
            if ffmpeg_ok && (yt_ok || youtube::cached_any(id).is_some()) {
                for input in youtube::stream_inputs(id, 0.0) {
                    if let Ok(s) = PcmStream::start(&input, 0.0) {
                        return Some(Prepared::Pcm(s));
                    }
                }
                youtube::cached(id).map(Prepared::File)
            } else {
                youtube::cached(id).map(Prepared::File)
            }
        }
    }
}

pub(super) fn spawn(
    ctx: egui::Context,
    wake: Arc<AtomicBool>,
    auto: Arc<Mutex<AutoState>>,
    player: Arc<Mutex<Option<Player>>>,
    tx: Sender<Msg>,
    live: Arc<Mutex<super::integ::Live>>,
    ffmpeg_ok: bool,
    yt_ok: bool,
) {
    std::thread::spawn(move || {
        let mut tick = 0u32;
        loop {
            std::thread::sleep(Duration::from_millis(100));
            tick = tick.wrapping_add(1);
            if tick % 2 == 0 && wake.load(Ordering::Relaxed) {
                ctx.request_repaint();
            }
            // what is the player doing right now?
            let (advanced, finished, pos) = {
                let Ok(g) = player.lock() else { continue };
                match g.as_ref() {
                    Some(p) => (p.take_advanced(), p.finished(), p.pos()),
                    None => continue,
                }
            };
            let Ok(mut st) = auto.lock() else { continue };
            // scrobbling + Discord presence run here, not in the UI, so they work with the window hidden
            if let Ok(mut l) = live.lock() {
                let track = st.idx.and_then(|i| st.queue.get(i));
                l.tick(track, st.play_gen, pos, st.armed && !finished);
            }
            if !st.armed {
                continue;
            }

            // The player moved on by itself (gapless hand-over or crossfade started): tell the UI.
            if advanced {
                if let Some(j) = st.next.take() {
                    if let Some(track) = st.queue.get(j).cloned() {
                        st.idx = Some(j);
                        st.play_gen += 1;
                        st.cur_dur = track.duration;
                        st.ready = None;
                        st.ever_live = true;
                        let gen = st.play_gen;
                        drop(st);
                        let _ = tx.send(Msg::AutoAdvanced { gen, idx: j, track, back: false });
                        ctx.request_repaint();
                        continue;
                    }
                }
            }

            if !finished {
                st.ever_live = true;
                let remaining = if st.cur_dur > 1.0 { st.cur_dur - pos } else { f32::INFINITY };
                let lead = 28.0f32;
                let want_next = st.gapless || st.crossfade > 0.0;
                // 1. choose + open the next track a little early (YouTube streams need a few seconds)
                if want_next && st.next.is_none() && !st.preparing && remaining < lead {
                    if let Some(j) = st.pick_next() {
                        let track = st.queue[j].clone();
                        st.next = Some(j);
                        st.preparing = true;
                        let token = st.token;
                        let auto2 = auto.clone();
                        std::thread::spawn(move || {
                            let p = prepare(&track, ffmpeg_ok, yt_ok);
                            if let Ok(mut s) = auto2.lock() {
                                s.preparing = false;
                                if s.token == token && s.next.is_some() {
                                    s.ready = p;
                                }
                            }
                        });
                    }
                }
                // 2. commit it as late as possible, so queue edits during the song still take effect
                let commit_at = st.crossfade.max(3.0) + 0.1;
                if st.ready.is_some() && remaining <= commit_at {
                    let secs = st.crossfade;
                    let vol = st.volume;
                    let Some(p) = st.ready.take() else { continue };
                    drop(st); // never hold the state lock while talking to the player
                    let ok = match player.lock() {
                        Ok(mut g) => g
                            .as_mut()
                            .map(|pl| {
                                pl.set_volume(vol);
                                if secs > 0.0 && remaining.is_finite() {
                                    pl.crossfade_to(p, secs)
                                } else {
                                    pl.append_next(p)
                                }
                            })
                            .unwrap_or(false),
                        Err(_) => false,
                    };
                    if !ok {
                        if let Ok(mut s) = auto.lock() {
                            s.next = None; // fall back to the normal end-of-track start
                        }
                    }
                }
                continue;
            }

            // The sink ran dry. Only count it as the end if we heard audio first.
            if !st.ever_live {
                continue;
            }
            if st.queue.is_empty() {
                st.armed = false;
                continue;
            }
            let gen = st.play_gen;
            st.armed = false;
            let next = match st.next.take() {
                Some(j) => Some(j),
                None => st.pick_next(),
            };
            let ready = st.ready.take();
            match next {
                Some(j) => {
                    let track = st.queue[j].clone();
                    st.idx = Some(j);
                    st.play_gen = gen + 1;
                    st.cur_dur = track.duration;
                    st.token += 1;
                    let new_gen = st.play_gen;
                    let vol = st.volume;
                    drop(st); // release before doing IO / locking the player
                    let prepared = ready.or_else(|| prepare(&track, ffmpeg_ok, yt_ok));
                    let started = match prepared {
                        Some(p) => match player.lock() {
                            Ok(mut g) => g
                                .as_mut()
                                .map(|pl| {
                                    pl.set_volume(vol);
                                    pl.start_prepared(p, 0.0, 0.0).is_ok()
                                })
                                .unwrap_or(false),
                            Err(_) => false,
                        },
                        None => false,
                    };
                    if started {
                        if let Ok(mut s) = auto.lock() {
                            if s.play_gen == new_gen {
                                s.armed = true;
                                s.ever_live = false;
                            }
                        }
                        let _ = tx.send(Msg::AutoAdvanced { gen: new_gen, idx: j, track, back: false });
                    } else {
                        let _ = tx.send(Msg::AutoStopped { gen: new_gen });
                    }
                    ctx.request_repaint();
                }
                None => {
                    drop(st);
                    if let Ok(mut g) = player.lock() {
                        if let Some(pl) = g.as_mut() {
                            pl.stop();
                        }
                    }
                    let _ = tx.send(Msg::AutoStopped { gen });
                    ctx.request_repaint();
                }
            }
        }
    });
}

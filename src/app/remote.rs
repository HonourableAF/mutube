//! Transport commands (play / pause / next / previous / stop) that must keep working while the window gets no frames.
//!
//! On Wayland a window on another workspace is never redrawn: winit holds back every redraw until the compositor
//! sends a frame callback, and compositors (KDE, Hyprland, ...) stop sending them to hidden windows - another workspace,
//! a special workspace / scratchpad, a minimised window. `App::update` - where media keys and
//! `mutube --next` used to be read - therefore does not run, and the keys only worked after switching back.
//!
//! Commands now go through a [`Hub`]. The UI claims them on its next frame and runs its normal logic (history,
//! loading state, ...). If nobody has claimed a command after a short grace period, the window is not getting
//! frames and [`Remote`] runs it directly against the player and the background engine's state instead; the UI is
//! brought up to date through messages the next time it draws.

use super::engine::{prepare, AutoState};
use super::*;
use souvlaki::{MediaControlEvent, SeekDirection};
use std::collections::VecDeque;
use std::sync::atomic::AtomicU64;

/// How long the UI gets to claim a command before the background worker takes over.
const GRACE: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmd {
    Toggle,
    Play,
    Pause,
    Next,
    Prev,
    Stop,
    /// Jump to an absolute position (seconds).
    SeekTo(f32),
    /// Jump relative to the current position (seconds, negative = back).
    SeekBy(f32),
}

impl Cmd {
    /// A control-socket line such as `toggle` or `next` (commands with arguments, like `vol +5`, are not transport).
    pub fn from_line(line: &str) -> Option<Cmd> {
        let mut it = line.split_whitespace();
        let first = it.next()?;
        if first == "seek" {
            let arg = it.next()?;
            if it.next().is_some() {
                return None;
            }
            let v: f32 = arg.parse().ok()?;
            return Some(if arg.starts_with('+') || arg.starts_with('-') { Cmd::SeekBy(v) } else { Cmd::SeekTo(v) });
        }
        let cmd = match first {
            "toggle" => Cmd::Toggle,
            "play" => Cmd::Play,
            "pause" => Cmd::Pause,
            "next" => Cmd::Next,
            "prev" => Cmd::Prev,
            "stop" => Cmd::Stop,
            _ => return None,
        };
        it.next().is_none().then_some(cmd)
    }

    pub fn from_media(e: &MediaControlEvent) -> Option<Cmd> {
        Some(match e {
            MediaControlEvent::Play => Cmd::Play,
            MediaControlEvent::Pause => Cmd::Pause,
            MediaControlEvent::Toggle => Cmd::Toggle,
            MediaControlEvent::Next => Cmd::Next,
            MediaControlEvent::Previous => Cmd::Prev,
            MediaControlEvent::Stop => Cmd::Stop,
            MediaControlEvent::SetPosition(p) => Cmd::SeekTo(p.0.as_secs_f32()),
            MediaControlEvent::SeekBy(d, by) => {
                let s = by.as_secs_f32();
                Cmd::SeekBy(if *d == SeekDirection::Forward { s } else { -s })
            }
            MediaControlEvent::Seek(d) => Cmd::SeekBy(if *d == SeekDirection::Forward { 5.0 } else { -5.0 }),
            _ => return None,
        })
    }
}

pub struct Hub {
    queue: Mutex<VecDeque<(u64, Cmd)>>,
    next_id: AtomicU64,
    repaint: Arc<dyn Fn() + Send + Sync>,
    remote: Remote,
    grace: Duration,
}

impl Hub {
    pub fn new(repaint: Arc<dyn Fn() + Send + Sync>, remote: Remote) -> Arc<Self> {
        Self::with_grace(repaint, remote, GRACE)
    }

    fn with_grace(repaint: Arc<dyn Fn() + Send + Sync>, remote: Remote, grace: Duration) -> Arc<Self> {
        Arc::new(Self { queue: Mutex::new(VecDeque::new()), next_id: AtomicU64::new(1), repaint, remote, grace })
    }

    /// Called from the D-Bus (media keys) and control-socket threads.
    pub fn submit(self: &Arc<Self>, cmd: Cmd) {
        crate::debug_log(|| format!("command {cmd:?} received"));
        let id = self.push(cmd);
        (self.repaint)();
        let hub = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(hub.grace);
            // still unclaimed: the window is not drawing (other workspace) - run it from here
            if hub.claim(id) {
                crate::debug_log(|| format!("window is not drawing: running {cmd:?} in the background"));
                hub.remote.run(cmd, &hub);
            }
        });
    }

    fn push(&self, cmd: Cmd) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut q) = self.queue.lock() {
            q.push_back((id, cmd));
        }
        id
    }

    fn claim(&self, id: u64) -> bool {
        let Ok(mut q) = self.queue.lock() else { return false };
        match q.iter().position(|(i, _)| *i == id) {
            Some(p) => {
                q.remove(p);
                true
            }
            None => false,
        }
    }

    /// UI side: everything still waiting, oldest first.
    pub fn take_all(&self) -> Vec<Cmd> {
        self.queue.lock().map(|mut q| q.drain(..).map(|(_, c)| c).collect()).unwrap_or_default()
    }

    /// The background worker cannot do this one (it needs the UI): leave it for the next frame.
    fn defer(&self, cmd: Cmd) {
        self.push(cmd);
        (self.repaint)();
    }
}

#[derive(Clone)]
pub struct Remote {
    pub player: Arc<Mutex<Option<Player>>>,
    pub auto: Arc<Mutex<AutoState>>,
    pub tx: Sender<Msg>,
    pub ctx: egui::Context,
    pub ffmpeg_ok: bool,
    pub yt_ok: bool,
    /// Serialises commands, so two quick key presses run one after the other.
    run: Arc<Mutex<()>>,
    /// Newest-wins: every seek takes a ticket, and only the holder of the latest one actually changes the audio.
    seek_ticket: Arc<AtomicU64>,
}

impl Remote {
    pub fn new(
        player: Arc<Mutex<Option<Player>>>,
        auto: Arc<Mutex<AutoState>>,
        tx: Sender<Msg>,
        ctx: egui::Context,
        ffmpeg_ok: bool,
        yt_ok: bool,
    ) -> Self {
        Self { player, auto, tx, ctx, ffmpeg_ok, yt_ok, run: Arc::new(Mutex::new(())), seek_ticket: Arc::new(AtomicU64::new(0)) }
    }

    fn run(&self, cmd: Cmd, hub: &Hub) {
        // Seeks can take seconds (a YouTube stream has to be reopened), so they must not hold up pause / next, and
        // a newer seek makes an older one pointless.
        if let Cmd::SeekTo(v) | Cmd::SeekBy(v) = cmd {
            let ticket = self.seek_ticket.fetch_add(1, Ordering::SeqCst) + 1;
            if !self.seek(v, matches!(cmd, Cmd::SeekBy(_)), ticket) {
                hub.defer(cmd);
            }
            self.ctx.request_repaint();
            return;
        }
        let _serial = self.run.lock().unwrap_or_else(|e| e.into_inner());
        let (has_audio, paused, busy) = match self.auto.lock() {
            Ok(s) => (s.has_audio, s.paused, s.busy),
            Err(_) => return,
        };
        match cmd {
            Cmd::Pause => {
                if has_audio && !paused {
                    self.set_paused(true);
                }
            }
            Cmd::Play | Cmd::Toggle => {
                if busy {
                    // same as the button: ignored while a track is loading or seeking
                } else if has_audio {
                    if cmd == Cmd::Toggle || paused {
                        self.set_paused(!paused);
                    }
                } else if !self.start_current() {
                    hub.defer(cmd);
                }
            }
            Cmd::Next => {
                if !self.step(true, hub) {
                    hub.defer(cmd);
                }
            }
            Cmd::Prev => {
                if !self.step(false, hub) {
                    hub.defer(cmd);
                }
            }
            Cmd::Stop => self.stop(),
            Cmd::SeekTo(_) | Cmd::SeekBy(_) => {} // handled above
        }
        self.ctx.request_repaint();
    }

    /// Seek the current track without the UI: a file on disk (local, or a finished YouTube download) is re-opened at
    /// the offset, a YouTube stream is restarted there (same inputs as the UI's seek). False = needs the UI.
    fn seek(&self, v: f32, relative: bool, ticket: u64) -> bool {
        let track = match self.auto.lock() {
            Ok(s) if s.has_audio => s.current_track(),
            _ => {
                crate::debug_log(|| "seek: nothing is playing (no audio), ignoring".into());
                return true; // nothing playing: nothing to seek, same as the UI
            }
        };
        let Some(track) = track else {
            crate::debug_log(|| "seek: audio is playing but no current track is known, ignoring".into());
            return true;
        };
        let pos = self.player.lock().ok().and_then(|g| g.as_ref().map(|p| p.pos())).unwrap_or(0.0);
        let mut t = if relative { pos + v } else { v };
        if track.duration > 0.0 {
            t = t.min(track.duration - 1.0);
        }
        let t = t.max(0.0);
        crate::debug_log(|| format!("seek: '{}' -> {t:.1}s (from {pos:.1}s, ticket {ticket})", track.title));
        // A finished, decodable file is re-opened at the offset. `cached_any` is deliberately NOT used: it also finds
        // the half-written ".stream" copy saved while streaming, which the file decoder cannot play.
        let file = match &track.source {
            Source::Local(p) => Some(p.clone()),
            Source::Youtube(id) => youtube::cached(id),
        };
        let mut ok = false;
        if let Some(path) = file {
            let _serial = self.run.lock().unwrap_or_else(|e| e.into_inner());
            if self.seek_ticket.load(Ordering::SeqCst) != ticket {
                return true; // a newer seek arrived
            }
            ok = match self.player.lock() {
                Ok(mut g) => g.as_mut().map(|p| p.play_file_at(&path, t).is_ok()).unwrap_or(false),
                Err(_) => false,
            };
            if !ok {
                crate::debug_log(|| "seek: re-opening the file failed".into());
            }
        }
        if !ok {
            if let Source::Youtube(id) = &track.source {
                // restart the stream at the offset (same inputs as the UI's seek)
                if !self.ffmpeg_ok {
                    crate::debug_log(|| "seek: ffmpeg not found, handing to the UI".into());
                    return false; // the UI's download fallback handles this
                }
                // kept copy > direct URL (fast seeks) > yt-dlp pipe; the first that opens wins. Opening can take a
                // moment, so the player is not locked meanwhile - the old audio keeps playing until the swap.
                let mut inputs: Vec<Input> = Vec::new();
                if let Some(k) = youtube::kept(id) {
                    inputs.push(Input::Path(k.display().to_string()));
                }
                inputs.extend(youtube::stream_inputs(id, t));
                crate::debug_log(|| format!("seek: restarting the stream ({} input(s) to try)", inputs.len()));
                let mut stream = None;
                for input in &inputs {
                    if self.seek_ticket.load(Ordering::SeqCst) != ticket {
                        return true; // superseded while connecting: stop trying
                    }
                    if let Ok(st) = PcmStream::start(input, t) {
                        stream = Some(st);
                        break;
                    }
                }
                let Some(stream) = stream else {
                    crate::debug_log(|| "seek: no stream input opened, handing to the UI".into());
                    return false;
                };
                let _serial = self.run.lock().unwrap_or_else(|e| e.into_inner());
                if self.seek_ticket.load(Ordering::SeqCst) != ticket {
                    return true; // superseded: dropping the stream stops its ffmpeg
                }
                ok = match self.player.lock() {
                    Ok(mut g) => g.as_mut().map(|p| p.play_pcm(stream, t, if t > 0.5 { 0.06 } else { 0.0 })).is_some(),
                    Err(_) => false,
                };
            }
        }
        crate::debug_log(|| format!("seek: {}", if ok { "done in the background" } else { "could not be done in the background, handing to the UI" }));
        if ok {
            if let Ok(mut s) = self.auto.lock() {
                s.has_audio = true;
                s.paused = false;
                s.armed = true;
                s.ever_live = false;
            }
            let _ = self.tx.send(Msg::RemotePaused(false));
        }
        true
    }

    fn set_paused(&self, pause: bool) {
        if let Ok(g) = self.player.lock() {
            if let Some(p) = g.as_ref() {
                if pause {
                    p.pause();
                } else {
                    p.resume();
                }
            }
        }
        if let Ok(mut s) = self.auto.lock() {
            s.paused = pause;
            s.armed = !pause && s.has_audio;
            if !pause {
                s.ever_live = false;
            }
        }
        let _ = self.tx.send(Msg::RemotePaused(pause));
    }

    fn stop(&self) {
        if let Ok(mut g) = self.player.lock() {
            if let Some(p) = g.as_mut() {
                p.stop();
            }
        }
        let gen = match self.auto.lock() {
            Ok(mut s) => {
                s.play_gen += 1;
                s.has_audio = false;
                s.paused = false;
                s.armed = false;
                s.next = None;
                s.ready = None;
                s.preparing = false;
                s.token += 1;
                s.play_gen
            }
            Err(_) => return,
        };
        let _ = self.tx.send(Msg::AutoStopped { gen });
    }

    /// Nothing is loaded: start the queue at its current position (like pressing play on a stopped player).
    fn start_current(&self) -> bool {
        let j = match self.auto.lock() {
            Ok(s) if !s.queue.is_empty() => s.idx.filter(|&i| i < s.queue.len()).unwrap_or(0),
            _ => return false,
        };
        self.start_track(j, false)
    }

    /// Next (`forward`) or previous track, with the same rules as the buttons. False = needs the UI.
    fn step(&self, forward: bool, hub: &Hub) -> bool {
        let _ = hub;
        enum Go {
            To(usize, bool),
            EndOfQueue,
            Nothing,
        }
        let pos = self.player.lock().ok().and_then(|g| g.as_ref().map(|p| p.pos())).unwrap_or(0.0);
        let go = {
            let Ok(mut s) = self.auto.lock() else { return true };
            let n = s.queue.len();
            if n == 0 {
                Go::Nothing
            } else {
                let cur = s.idx.unwrap_or(0).min(n - 1);
                if forward {
                    if s.shuffle && n > 1 {
                        s.rng = s.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        let mut j = ((s.rng >> 33) % n as u64) as usize;
                        if j == cur {
                            j = (j + 1) % n;
                        }
                        Go::To(j, false)
                    } else if cur + 1 < n {
                        Go::To(cur + 1, false)
                    } else if s.repeat == Repeat::All {
                        Go::To(0, false)
                    } else {
                        Go::EndOfQueue
                    }
                } else if pos > 3.0 && s.has_audio {
                    Go::To(cur, true) // more than 3 s in: restart this track
                } else {
                    Go::To(cur.saturating_sub(1), true)
                }
            }
        };
        match go {
            Go::Nothing => true,
            Go::EndOfQueue => {
                self.stop();
                true
            }
            Go::To(j, back) => self.start_track(j, back),
        }
    }

    /// Open and start queue entry `j` without the UI. False when the track first needs a download.
    fn start_track(&self, j: usize, back: bool) -> bool {
        let Some(track) = self.auto.lock().ok().and_then(|s| s.queue.get(j).cloned()) else { return true };
        // open the audio first: if this cannot be done here, nothing has changed yet
        let Some(prepared) = prepare(&track, self.ffmpeg_ok, self.yt_ok) else { return false };
        let (gen, vol) = match self.auto.lock() {
            Ok(mut s) => {
                s.idx = Some(j);
                s.play_gen += 1;
                s.cur_dur = track.duration;
                s.token += 1;
                s.next = None;
                s.ready = None;
                s.preparing = false;
                s.armed = false; // disarmed until the audio is really running
                s.ever_live = false;
                (s.play_gen, s.volume)
            }
            Err(_) => return true,
        };
        let ok = match self.player.lock() {
            Ok(mut g) => g
                .as_mut()
                .map(|pl| {
                    pl.set_volume(vol);
                    pl.start_prepared(prepared, 0.0, 0.0).is_ok()
                })
                .unwrap_or(false),
            Err(_) => false,
        };
        if let Ok(mut s) = self.auto.lock() {
            if s.play_gen == gen {
                s.has_audio = ok;
                s.paused = false;
                s.armed = ok;
            }
        }
        let _ = self.tx.send(if ok { Msg::AutoAdvanced { gen, idx: j, track, back } } else { Msg::AutoStopped { gen } });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    fn rig(queue: usize) -> (Arc<Hub>, std::sync::mpsc::Receiver<Msg>) {
        let (tx, rx) = channel();
        let mut st = AutoState::new(&Persist::default());
        for i in 0..queue {
            st.queue.push(Track {
                title: format!("t{i}"),
                artist: String::new(),
                album: String::new(),
                duration: 100.0,
                source: Source::Local(std::path::PathBuf::from(format!("/nonexistent/{i}.mp3"))),
                no: 0,
                disc: 0,
                mtime: 0,
                art: 1,
                tech: 0,
            });
        }
        st.has_audio = true;
        st.idx = Some(0);
        let remote = Remote::new(Arc::new(Mutex::new(None)), Arc::new(Mutex::new(st)), tx, egui::Context::default(), false, false);
        (Hub::with_grace(Arc::new(|| {}), remote, Duration::from_millis(60)), rx)
    }

    #[test]
    fn parses_transport_lines_and_media_events() {
        assert_eq!(Cmd::from_line("toggle"), Some(Cmd::Toggle));
        assert_eq!(Cmd::from_line("  next  "), Some(Cmd::Next));
        assert_eq!(Cmd::from_line("prev"), Some(Cmd::Prev));
        assert_eq!(Cmd::from_line("vol +5"), None);
        assert_eq!(Cmd::from_line("seek 90"), Some(Cmd::SeekTo(90.0)));
        assert_eq!(Cmd::from_line("seek +10"), Some(Cmd::SeekBy(10.0)));
        assert_eq!(Cmd::from_line("seek -5"), Some(Cmd::SeekBy(-5.0)));
        assert_eq!(Cmd::from_line("seek"), None);
        assert_eq!(Cmd::from_line("seek 1 2"), None);
        assert_eq!(Cmd::from_line("play now"), None);
        assert_eq!(Cmd::from_line("shuffle"), None);
        assert_eq!(Cmd::from_media(&MediaControlEvent::Toggle), Some(Cmd::Toggle));
        assert_eq!(Cmd::from_media(&MediaControlEvent::Previous), Some(Cmd::Prev));
        assert_eq!(Cmd::from_media(&MediaControlEvent::Raise), None);
    }

    #[test]
    fn a_command_the_ui_claims_is_not_run_a_second_time() {
        let (hub, rx) = rig(0);
        hub.submit(Cmd::Stop);
        assert_eq!(hub.take_all(), vec![Cmd::Stop], "the UI sees it first");
        std::thread::sleep(Duration::from_millis(250));
        assert!(rx.try_recv().is_err(), "the background worker must not run a command the UI took");
    }

    #[test]
    fn an_unclaimed_command_is_run_from_the_background() {
        let (hub, rx) = rig(0);
        hub.submit(Cmd::Stop); // window hidden: nobody calls take_all()
        let m = rx.recv_timeout(Duration::from_secs(2)).expect("worker should have run it");
        assert!(matches!(m, Msg::AutoStopped { .. }));
        assert!(hub.take_all().is_empty(), "and it is no longer waiting for the UI");
    }

    #[test]
    fn pause_while_hidden_updates_shared_state_and_tells_the_ui() {
        let (hub, rx) = rig(1);
        hub.submit(Cmd::Pause);
        let m = rx.recv_timeout(Duration::from_secs(2)).expect("pause should be reported");
        assert!(matches!(m, Msg::RemotePaused(true)));
        let st = hub.remote.auto.lock().unwrap();
        assert!(st.paused && !st.armed);
    }

    #[test]
    fn a_track_that_needs_the_ui_is_left_for_it() {
        // a YouTube track with no ffmpeg / yt-dlp / cache cannot be opened from the worker
        let (hub, _rx) = rig(2);
        hub.remote.auto.lock().unwrap().queue[1].source = Source::Youtube("zzzzzzzzzzz".into());
        hub.submit(Cmd::Next);
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(hub.take_all(), vec![Cmd::Next], "deferred to the UI, not dropped");
        assert_eq!(hub.remote.auto.lock().unwrap().idx, Some(0), "queue position untouched");
    }
}

//! MPRIS / desktop media controls (media keys, the shell's media widget, playerctl, waybar ...).
//!
//! The D-Bus side lives on its own thread. Anyone holding a [`MediaOut`] can push metadata and play state to it,
//! from the UI *or* from a background thread - which is what keeps a shell widget (Noctalia, ...) correct while the
//! window is on another workspace and not being drawn.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};

enum Out {
    Track { title: String, artist: String, album: String, cover: Option<String>, duration: f32 },
    State(PlayState, f32),
}

pub struct Media {
    out: MediaOut,
    pub rx: Receiver<MediaControlEvent>,
}

/// Cloneable sender half: publishes metadata / play state to the D-Bus thread.
#[derive(Clone)]
pub struct MediaOut {
    tx: Sender<Out>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PlayState {
    Stopped,
    Playing,
    Paused,
}

impl MediaOut {
    /// False once the D-Bus thread is gone (the app is shutting down).
    pub fn set_track(&self, title: &str, artist: &str, album: &str, cover_url: Option<&str>, duration: f32) -> bool {
        self.tx
            .send(Out::Track {
                title: title.to_string(),
                artist: artist.to_string(),
                album: album.to_string(),
                cover: cover_url.map(|s| s.to_string()),
                duration,
            })
            .is_ok()
    }

    /// Play state plus the current position (clients poll the position; it has to be kept fresh).
    pub fn set_state(&self, state: PlayState, pos: f32) -> bool {
        self.tx.send(Out::State(state, pos)).is_ok()
    }
}

impl Media {
    /// None when there is no D-Bus session (the app then simply runs without desktop media keys).
    /// `intercept` sees every event first; returning true means it was handled and the UI never needs it.
    pub fn new(repaint: Arc<dyn Fn() + Send + Sync>, intercept: Arc<dyn Fn(&MediaControlEvent) -> bool + Send + Sync>) -> Option<Self> {
        // The D-Bus backend panics on a missing session bus; check first and just run without media keys.
        let has_bus = std::env::var("DBUS_SESSION_BUS_ADDRESS").map(|v| !v.is_empty()).unwrap_or(false)
            || std::env::var("XDG_RUNTIME_DIR").map(|d| std::path::Path::new(&d).join("bus").exists()).unwrap_or(false);
        if !has_bus {
            return None;
        }
        let (out_tx, out_rx) = channel::<Out>();
        let (ev_tx, ev_rx) = channel::<MediaControlEvent>();
        let (ready_tx, ready_rx) = channel::<bool>();
        std::thread::Builder::new()
            .name("mpris".into())
            .spawn(move || {
                let cfg = PlatformConfig { dbus_name: "mutube", display_name: "Mutube", hwnd: None };
                let Ok(mut controls) = MediaControls::new(cfg) else {
                    let _ = ready_tx.send(false);
                    return;
                };
                let attached = controls.attach(move |e| {
                    crate::debug_log(|| format!("MPRIS event {e:?}"));
                    if intercept(&e) {
                        return;
                    }
                    let _ = ev_tx.send(e);
                    repaint();
                });
                if attached.is_err() {
                    let _ = ready_tx.send(false);
                    return;
                }
                let _ = ready_tx.send(true);
                // ends when every sender is gone
                for msg in out_rx {
                    match msg {
                        Out::Track { title, artist, album, cover, duration } => {
                            let _ = controls.set_metadata(MediaMetadata {
                                title: Some(title.as_str()),
                                artist: Some(artist.as_str()),
                                album: Some(album.as_str()),
                                cover_url: cover.as_deref(),
                                duration: if duration > 0.0 { Some(Duration::from_secs_f32(duration)) } else { None },
                            });
                        }
                        Out::State(state, pos) => {
                            let progress = Some(MediaPosition(Duration::from_secs_f32(pos.max(0.0))));
                            let _ = controls.set_playback(match state {
                                PlayState::Stopped => MediaPlayback::Stopped,
                                PlayState::Playing => MediaPlayback::Playing { progress },
                                PlayState::Paused => MediaPlayback::Paused { progress },
                            });
                        }
                    }
                }
            })
            .ok()?;
        if !ready_rx.recv_timeout(Duration::from_secs(5)).unwrap_or(false) {
            return None;
        }
        Some(Self { out: MediaOut { tx: out_tx }, rx: ev_rx })
    }

    /// A handle that background threads can publish through.
    pub fn out(&self) -> MediaOut {
        self.out.clone()
    }

    pub fn set_track(&mut self, title: &str, artist: &str, album: &str, cover_url: Option<&str>, duration: f32) {
        self.out.set_track(title, artist, album, cover_url, duration);
    }

    pub fn set_state(&mut self, state: PlayState, pos: f32) {
        self.out.set_state(state, pos);
    }
}

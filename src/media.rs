//! MPRIS / desktop media controls (media keys, KDE media widget, playerctl, waybar ...).

use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;

use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};

pub struct Media {
    controls: MediaControls,
    pub rx: Receiver<MediaControlEvent>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum PlayState {
    Stopped,
    Playing,
    Paused,
}

impl Media {
    /// None when there is no D-Bus session (the app then simply runs without desktop media keys).
    pub fn new(repaint: Arc<dyn Fn() + Send + Sync>) -> Option<Self> {
        // The D-Bus backend panics on a missing session bus; check first and just run without media keys.
        let has_bus = std::env::var("DBUS_SESSION_BUS_ADDRESS").map(|v| !v.is_empty()).unwrap_or(false)
            || std::env::var("XDG_RUNTIME_DIR").map(|d| std::path::Path::new(&d).join("bus").exists()).unwrap_or(false);
        if !has_bus {
            return None;
        }
        let cfg = PlatformConfig { dbus_name: "mutube", display_name: "Mutube", hwnd: None };
        let mut controls = MediaControls::new(cfg).ok()?;
        let (tx, rx) = channel();
        controls
            .attach(move |e| {
                let _ = tx.send(e);
                repaint();
            })
            .ok()?;
        Some(Self { controls, rx })
    }

    pub fn set_track(&mut self, title: &str, artist: &str, album: &str, cover_url: Option<&str>, duration: f32) {
        let _ = self.controls.set_metadata(MediaMetadata {
            title: Some(title),
            artist: Some(artist),
            album: Some(album),
            cover_url,
            duration: if duration > 0.0 { Some(Duration::from_secs_f32(duration)) } else { None },
        });
    }

    pub fn set_state(&mut self, state: PlayState, pos: f32) {
        let progress = Some(MediaPosition(Duration::from_secs_f32(pos.max(0.0))));
        let _ = self.controls.set_playback(match state {
            PlayState::Stopped => MediaPlayback::Stopped,
            PlayState::Playing => MediaPlayback::Playing { progress },
            PlayState::Paused => MediaPlayback::Paused { progress },
        });
    }
}

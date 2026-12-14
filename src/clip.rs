//! Wayland clipboard fallback.
//!
//! egui's built-in clipboard goes through `arboard`, which silently does nothing on some Wayland setups (copy and
//! paste then fail in both directions). `wl-clipboard` (`wl-copy` / `wl-paste`) is the reliable route: everything
//! egui copies is also sent through `wl-copy`, and the system clipboard is mirrored into egui's own whenever the
//! window gains focus, so a plain Ctrl+V pastes what was copied in another app.

use eframe::egui;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Only on Wayland, and not on GNOME: its compositor has no data-control protocol, so `wl-copy` / `wl-paste` would
/// have to flash a window to work, and egui's own clipboard is the better choice there. On X11 egui's own clipboard
/// works. `MUTUBE_NO_WL_CLIPBOARD=1` switches the fallback off.
pub fn enabled() -> bool {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() || std::env::var_os("MUTUBE_NO_WL_CLIPBOARD").is_some() {
        return false;
    }
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    !(desktop.contains("gnome") || desktop.contains("ubuntu"))
}

/// Put `text` on the clipboard with `wl-copy` (it forks into the background to serve the selection).
pub fn copy(text: &str) {
    if !enabled() || text.is_empty() {
        return;
    }
    let spawned = Command::new("wl-copy")
        .args(["--type", "text/plain"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = spawned else {
        crate::debug_log(|| "clipboard: wl-copy not found (install the wl-clipboard package)".into());
        return;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
    } // stdin closes here, which tells wl-copy the text is complete
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

/// Current clipboard text via `wl-paste`, or None (empty, not text, tool missing, or no answer within 400 ms).
pub fn paste() -> Option<String> {
    if !enabled() {
        return None;
    }
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        // no --type: wl-paste picks a text type itself (apps name theirs differently); a non-text clipboard fails
        // the UTF-8 check below
        let out = Command::new("wl-paste").arg("--no-newline").stdin(Stdio::null()).output();
        let _ = tx.send(out);
    });
    match rx.recv_timeout(Duration::from_millis(400)) {
        Ok(Ok(o)) if o.status.success() => {
            let text = String::from_utf8(o.stdout).ok().filter(|s| !s.is_empty());
            if text.is_none() {
                crate::debug_log(|| "clipboard: wl-paste gave empty or non-text data".into());
            }
            text
        }
        Ok(Ok(o)) => {
            crate::debug_log(|| format!("clipboard: wl-paste failed ({}): {}", o.status, String::from_utf8_lossy(&o.stderr).trim()));
            None
        }
        Ok(Err(_)) => {
            crate::debug_log(|| "clipboard: wl-paste not found (install the wl-clipboard package)".into());
            None
        }
        Err(_) => {
            crate::debug_log(|| "clipboard: wl-paste did not answer within 400 ms".into());
            None
        }
    }
}

/// Sees everything egui copies, at the very end of each frame (selected-label copies are only recorded after the
/// UI function has returned, so a hook inside it misses them), and forwards it to the system clipboard.
pub struct CopyOut {
    /// The text last synced in either direction; skips echoes of text that just came *from* the system clipboard.
    pub last: Arc<Mutex<String>>,
}

impl egui::Plugin for CopyOut {
    fn debug_name(&self) -> &'static str {
        "mutube-clipboard-out"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        for cmd in &output.platform_output.commands {
            let egui::OutputCommand::CopyText(text) = cmd else { continue };
            if text.is_empty() {
                continue;
            }
            let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
            if *last == *text {
                continue;
            }
            *last = text.clone();
            crate::debug_log(|| format!("clipboard: copying {} bytes through wl-copy", text.len()));
            copy(text);
        }
    }
}

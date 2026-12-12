//! Wayland clipboard fallback.
//!
//! egui's built-in clipboard goes through `arboard`, which silently does nothing on some Wayland setups (copy and
//! paste then fail in both directions). `wl-clipboard` (`wl-copy` / `wl-paste`) is the reliable route, so the UI
//! also copies through it, and pastes through it when Ctrl+V did not bring any text.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::time::Duration;

fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// Put `text` on the clipboard with `wl-copy` (it forks into the background to serve the selection).
pub fn copy(text: &str) {
    if !wayland() || text.is_empty() {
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
    if !wayland() {
        return None;
    }
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let out = Command::new("wl-paste")
            .args(["--no-newline", "--type", "text/plain"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        let _ = tx.send(out);
    });
    match rx.recv_timeout(Duration::from_millis(400)) {
        Ok(Ok(o)) if o.status.success() => String::from_utf8(o.stdout).ok().filter(|s| !s.is_empty()),
        Ok(Err(_)) => {
            crate::debug_log(|| "clipboard: wl-paste not found (install the wl-clipboard package)".into());
            None
        }
        _ => None,
    }
}

//! Discord Rich Presence over Discord's local IPC socket (no extra dependencies).
//! Needs a Discord *application id* (free: discord.com/developers/applications -> New Application, name it "Mutube").

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

pub struct Activity {
    pub title: String,
    pub artist: String,
    /// Unix start time and (optional) end time so Discord shows a progress bar.
    pub start: Option<u64>,
    pub end: Option<u64>,
    pub image_url: Option<String>,
}

pub struct Presence {
    client_id: String,
    sock: Option<UnixStream>,
    nonce: u64,
}

/// Frame = opcode u32 LE, length u32 LE, JSON payload.
pub fn frame(op: u32, json: &str) -> Vec<u8> {
    let mut v = Vec::with_capacity(8 + json.len());
    v.extend_from_slice(&op.to_le_bytes());
    v.extend_from_slice(&(json.len() as u32).to_le_bytes());
    v.extend_from_slice(json.as_bytes());
    v
}

pub fn activity_json(a: &Activity, pid: u32, nonce: u64) -> String {
    let mut act = serde_json::json!({
        "type": 2, // "Listening to"
        "details": trunc(&a.title),
        "state": trunc(&format!("by {}", a.artist)),
    });
    if let Some(s) = a.start {
        let mut ts = serde_json::json!({ "start": s });
        if let Some(e) = a.end {
            ts["end"] = serde_json::json!(e);
        }
        act["timestamps"] = ts;
    }
    if let Some(u) = &a.image_url {
        act["assets"] = serde_json::json!({ "large_image": u, "large_text": "Mutube" });
    }
    serde_json::json!({ "cmd": "SET_ACTIVITY", "args": { "pid": pid, "activity": act }, "nonce": nonce.to_string() }).to_string()
}

fn trunc(s: &str) -> String {
    // Discord requires 2..=128 characters
    let mut t: String = s.chars().take(120).collect();
    while t.chars().count() < 2 {
        t.push(' ');
    }
    t
}

fn socket_paths() -> Vec<PathBuf> {
    let mut bases: Vec<PathBuf> = Vec::new();
    for var in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
        if let Ok(d) = std::env::var(var) {
            bases.push(PathBuf::from(d));
        }
    }
    bases.push(PathBuf::from("/tmp"));
    let mut out = Vec::new();
    for b in bases {
        for sub in ["", "snap.discord", "app/com.discordapp.Discord", "app/com.discordapp.DiscordCanary"] {
            for i in 0..10 {
                out.push(b.join(sub).join(format!("discord-ipc-{i}")));
            }
        }
    }
    out
}

impl Presence {
    pub fn new(client_id: &str) -> Self {
        Self { client_id: client_id.trim().to_string(), sock: None, nonce: 0 }
    }

    pub fn enabled(&self) -> bool {
        !self.client_id.is_empty()
    }

    fn connect_to(&mut self, path: &std::path::Path) -> bool {
        let Ok(mut s) = UnixStream::connect(path) else { return false };
        let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(2)));
        let _ = s.set_write_timeout(Some(std::time::Duration::from_secs(2)));
        let hs = serde_json::json!({ "v": 1, "client_id": self.client_id }).to_string();
        if s.write_all(&frame(0, &hs)).is_err() {
            return false;
        }
        let mut head = [0u8; 8];
        if s.read_exact(&mut head).is_err() {
            return false;
        }
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let mut body = vec![0u8; len.min(1 << 16)];
        if s.read_exact(&mut body).is_err() {
            return false;
        }
        self.sock = Some(s);
        true
    }

    fn connect(&mut self) -> bool {
        for p in socket_paths() {
            if p.exists() && self.connect_to(&p) {
                return true;
            }
        }
        false
    }

    /// Show / update the activity (None clears it). Returns false when Discord is not reachable.
    pub fn set(&mut self, a: Option<&Activity>) -> bool {
        if !self.enabled() {
            return false;
        }
        if self.sock.is_none() && !self.connect() {
            return false;
        }
        self.nonce += 1;
        let json = match a {
            Some(a) => activity_json(a, std::process::id(), self.nonce),
            None => serde_json::json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id() }, "nonce": self.nonce.to_string() }).to_string(),
        };
        let ok = self.sock.as_mut().map(|s| s.write_all(&frame(1, &json)).is_ok()).unwrap_or(false);
        if let Some(s) = self.sock.as_mut() {
            // drain the reply so the socket buffer never fills
            let mut head = [0u8; 8];
            if s.read_exact(&mut head).is_ok() {
                let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
                let mut b = vec![0u8; len.min(1 << 16)];
                let _ = s.read_exact(&mut b);
            }
        }
        if !ok {
            self.sock = None;
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn handshake_and_set_activity_framing() {
        let dir = std::env::temp_dir().join(format!("mutube-discord-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("discord-ipc-0");
        let _ = std::fs::remove_file(&path);
        let l = UnixListener::bind(&path).unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut got = Vec::new();
            for _ in 0..2 {
                let mut head = [0u8; 8];
                s.read_exact(&mut head).unwrap();
                let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
                let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
                let mut body = vec![0u8; len];
                s.read_exact(&mut body).unwrap();
                got.push((op, String::from_utf8(body).unwrap()));
                s.write_all(&frame(1, "{\"cmd\":\"DISPATCH\"}")).unwrap();
            }
            got
        });
        let mut p = Presence::new("123456789");
        assert!(p.connect_to(&path));
        let act = Activity { title: "Nightcall".into(), artist: "Kavinsky".into(), start: Some(100), end: Some(400), image_url: None };
        assert!(p.set(Some(&act)));
        let got = server.join().unwrap();
        assert_eq!(got[0].0, 0);
        assert!(got[0].1.contains("\"client_id\":\"123456789\""));
        assert_eq!(got[1].0, 1);
        let v: serde_json::Value = serde_json::from_str(&got[1].1).unwrap();
        assert_eq!(v["cmd"], "SET_ACTIVITY");
        assert_eq!(v["args"]["activity"]["details"], "Nightcall");
        assert_eq!(v["args"]["activity"]["timestamps"]["end"], 400);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn short_fields_are_padded_to_discords_minimum() {
        assert_eq!(trunc("a").chars().count(), 2);
        assert_eq!(trunc(&"x".repeat(300)).chars().count(), 120);
    }
}

/// Runs the (blocking) IPC on its own thread so the UI never waits for Discord.
#[derive(Clone)]
pub struct Worker {
    tx: std::sync::mpsc::Sender<Option<Activity>>,
}

impl Worker {
    pub fn new(client_id: &str) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<Option<Activity>>();
        let id = client_id.to_string();
        std::thread::spawn(move || {
            let mut p = Presence::new(&id);
            while let Ok(mut msg) = rx.recv() {
                while let Ok(newer) = rx.try_recv() {
                    msg = newer; // only the latest state matters
                }
                if !p.set(msg.as_ref()) {
                    // Discord not running (yet): back off a little so we do not spin
                    std::thread::sleep(std::time::Duration::from_secs(3));
                }
            }
        });
        Self { tx }
    }
    pub fn set(&self, a: Option<Activity>) {
        let _ = self.tx.send(a);
    }
}

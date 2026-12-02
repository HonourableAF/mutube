//! Integration with the rest of your desktop ("rice"):
//!   * `now.json`   - always-fresh now-playing state (title, artist, accent colour, cover path, ...)
//!   * `ctl.sock`   - Unix socket: send commands (`next`, `vol +5` ...), `status`, or `subscribe` for a live
//!                    event stream (state changes + spectrum bars at ~30 fps)
//!   * `mutube --next`, `mutube --status --format "{artist} - {title}"`, `mutube --watch` ... (the client)

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub fn runtime_dir() -> PathBuf {
    match std::env::var("XDG_RUNTIME_DIR") {
        Ok(d) if !d.is_empty() => PathBuf::from(d).join("mutube"),
        _ => std::env::temp_dir().join(format!("mutube-{}", std::env::var("USER").unwrap_or_else(|_| "user".into()))),
    }
}

pub struct Ipc {
    /// Commands received from the socket (one line each).
    pub rx: Receiver<String>,
    subs: Arc<Mutex<Vec<UnixStream>>>,
    latest: Arc<Mutex<String>>,
    dir: PathBuf,
}

impl Ipc {
    /// Start the server. Returns None if another mutube already owns the socket.
    pub fn start(dir: &Path, repaint: Arc<dyn Fn() + Send + Sync>) -> Option<Ipc> {
        std::fs::create_dir_all(dir).ok()?;
        let sock = dir.join("ctl.sock");
        if sock.exists() {
            if UnixStream::connect(&sock).is_ok() {
                return None;
            }
            let _ = std::fs::remove_file(&sock);
        }
        let listener = UnixListener::bind(&sock).ok()?;
        let (tx, rx) = channel::<String>();
        let subs: Arc<Mutex<Vec<UnixStream>>> = Arc::new(Mutex::new(Vec::new()));
        let latest = Arc::new(Mutex::new(String::from("{\"event\":\"state\",\"state\":\"stopped\"}")));
        {
            let (subs, latest) = (subs.clone(), latest.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let (tx, subs, latest, repaint) = (tx.clone(), subs.clone(), latest.clone(), repaint.clone());
                    std::thread::spawn(move || handle(stream, tx, subs, latest, repaint));
                }
            });
        }
        Some(Ipc { rx, subs, latest, dir: dir.to_path_buf() })
    }

    /// Publish the now-playing state: updates `now.json` and notifies subscribers.
    pub fn publish_state(&self, json: &str) {
        if let Ok(mut l) = self.latest.lock() {
            *l = json.to_string();
        }
        let tmp = self.dir.join("now.json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, self.dir.join("now.json"));
        }
        self.broadcast(json);
    }

    pub fn has_subscribers(&self) -> bool {
        self.subs.lock().map(|s| !s.is_empty()).unwrap_or(false)
    }

    pub fn broadcast(&self, line: &str) {
        if let Ok(mut subs) = self.subs.lock() {
            subs.retain_mut(|s| writeln!(s, "{line}").is_ok());
        }
    }
}

impl Drop for Ipc {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.dir.join("ctl.sock"));
    }
}

fn handle(
    stream: UnixStream,
    tx: std::sync::mpsc::Sender<String>,
    subs: Arc<Mutex<Vec<UnixStream>>>,
    latest: Arc<Mutex<String>>,
    repaint: Arc<dyn Fn() + Send + Sync>,
) {
    let Ok(read_half) = stream.try_clone() else { return };
    let mut out = stream;
    for line in BufReader::new(read_half).lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        match line {
            "" => {}
            "status" => {
                let s = latest.lock().map(|l| l.clone()).unwrap_or_default();
                let _ = writeln!(out, "{s}");
            }
            "subscribe" => {
                let s = latest.lock().map(|l| l.clone()).unwrap_or_default();
                let _ = writeln!(out, "{s}");
                let _ = out.set_write_timeout(Some(Duration::from_millis(80)));
                if let Ok(c) = out.try_clone() {
                    if let Ok(mut v) = subs.lock() {
                        v.push(c);
                    }
                }
            }
            cmd => {
                let _ = tx.send(cmd.to_string());
                repaint();
                let _ = writeln!(out, "ok");
            }
        }
    }
}

fn mmss(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Fill `{title}`, `{artist}`, ... in `fmt` from the state JSON (for waybar & co).
pub fn format_status(json: &str, fmt: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let mut out = fmt.to_string();
    if let Some(o) = v.as_object() {
        for (k, val) in o {
            let text = match val {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Null => String::new(),
                other => other.to_string(),
            };
            out = out.replace(&format!("{{{k}}}"), &text);
        }
    }
    out = out.replace("{pos}", &mmss(v["position"].as_f64().unwrap_or(0.0)));
    out = out.replace("{dur}", &mmss(v["duration"].as_f64().unwrap_or(0.0)));
    out
}

const HELP: &str = "mutube - control a running mutube\n\n\
  mutube --toggle | --play | --pause | --stop | --next | --prev\n\
  mutube --vol 60 | --vol +5 | --vol -5      volume (0-100)\n\
  mutube --seek +10 | --seek -10 | --seek 90 seconds\n\
  mutube --shuffle | --repeat | --like | --viz\n\
  mutube --status [--format \"{artist} - {title}\"]\n\
          keys: {state} {title} {artist} {album} {pos} {dur} {accent} {cover} {volume} {source}\n\
  mutube --watch                              live JSON events (state + spectrum bars)\n\
  mutube                                      start the player\n";

/// Command-line client. Returns the process exit code.
pub fn run_cli(args: &[String], dir: &Path) -> i32 {
    let mut cmd: Option<String> = None;
    let mut fmt: Option<String> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return 0;
            }
            "--format" | "-f" => fmt = it.next().cloned(),
            "--status" => cmd = Some("status".into()),
            "--watch" => cmd = Some("subscribe".into()),
            "--vol" | "--seek" => match it.next() {
                Some(v) => cmd = Some(format!("{} {}", a.trim_start_matches("--"), v)),
                None => {
                    eprintln!("{a} needs a value");
                    return 2;
                }
            },
            "--toggle" | "--play" | "--pause" | "--stop" | "--next" | "--prev" | "--shuffle" | "--repeat" | "--like" | "--viz" => {
                cmd = Some(a.trim_start_matches("--").to_string())
            }
            other => {
                eprintln!("unknown option {other}\n\n{HELP}");
                return 2;
            }
        }
    }
    let Some(cmd) = cmd else {
        print!("{HELP}");
        return 0;
    };
    let Ok(mut s) = UnixStream::connect(dir.join("ctl.sock")) else {
        if fmt.is_none() {
            eprintln!("mutube is not running");
        }
        return 1;
    };
    if writeln!(s, "{cmd}").is_err() {
        return 1;
    }
    let reader = BufReader::new(s);
    for line in reader.lines() {
        let Ok(line) = line else { break };
        match (&fmt, cmd.as_str()) {
            (Some(f), "status") => println!("{}", format_status(&line, f)),
            _ => println!("{line}"),
        }
        let _ = std::io::stdout().flush();
        if cmd != "subscribe" {
            break;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mutube_ipc_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn commands_status_and_subscribe_work_over_the_socket() {
        let dir = tmp("a");
        let ipc = Ipc::start(&dir, Arc::new(|| {})).expect("start");
        // a second instance must not steal the socket
        assert!(Ipc::start(&dir, Arc::new(|| {})).is_none());

        // command goes to the app
        assert_eq!(run_cli(&["--next".into()], &dir), 0);
        assert_eq!(ipc.rx.recv_timeout(Duration::from_secs(2)).unwrap(), "next");
        assert_eq!(run_cli(&["--vol".into(), "+5".into()], &dir), 0);
        assert_eq!(ipc.rx.recv_timeout(Duration::from_secs(2)).unwrap(), "vol +5");

        // state is written to now.json and served by `status`
        ipc.publish_state("{\"event\":\"state\",\"state\":\"playing\",\"title\":\"Nightcall\",\"artist\":\"Kavinsky\",\"position\":65.0,\"duration\":258.0}");
        let file = std::fs::read_to_string(dir.join("now.json")).unwrap();
        assert!(file.contains("Nightcall"));
        let mut s = UnixStream::connect(dir.join("ctl.sock")).unwrap();
        writeln!(s, "status").unwrap();
        let mut line = String::new();
        BufReader::new(s).read_line(&mut line).unwrap();
        assert!(line.contains("Kavinsky"));

        // subscribers get a replay of the latest state and then live lines
        let mut sub = UnixStream::connect(dir.join("ctl.sock")).unwrap();
        writeln!(sub, "subscribe").unwrap();
        let mut r = BufReader::new(sub.try_clone().unwrap());
        let mut first = String::new();
        r.read_line(&mut first).unwrap();
        assert!(first.contains("Nightcall"));
        for _ in 0..50 {
            if ipc.has_subscribers() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(ipc.has_subscribers());
        ipc.broadcast("{\"event\":\"bars\",\"v\":[0.1,0.9]}");
        let mut second = String::new();
        r.read_line(&mut second).unwrap();
        assert!(second.contains("bars"));
        drop(ipc);
        assert_eq!(run_cli(&["--next".into()], &dir), 1, "no server any more");
    }

    #[test]
    fn formats_status_lines() {
        let j = "{\"state\":\"playing\",\"title\":\"Nightcall\",\"artist\":\"Kavinsky\",\"position\":65.0,\"duration\":258.0,\"accent\":\"#a78bfa\"}";
        assert_eq!(format_status(j, "{artist} - {title} [{pos}/{dur}] {accent}"), "Kavinsky - Nightcall [1:05/4:18] #a78bfa");
        assert_eq!(format_status("not json", "{title}"), "{title}");
    }
}

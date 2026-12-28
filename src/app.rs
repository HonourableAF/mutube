//! Application state + all screens.

use std::collections::{HashMap, HashSet};
use crate::viz2;
use crate::fuzzy;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, vec2, Align, Align2, Color32, CornerRadius, FontId, Frame, Key, Layout, Margin, RichText,
    Sense, Stroke, StrokeKind,
};
use serde::{Deserialize, Serialize};

use crate::library::{self, fmt_time, Source, Track};
use crate::player::Player;
use crate::pcm::{self, Input, PcmStream};
use crate::theme::{self, col, Rgb, Theme, ACCENTS, PRESETS};
use crate::thumbs::Thumbs;
use crate::ui::{self, bar, draw_art, icon_btn, track_row, yt_row, Icon, RowAct, RowMode};
use crate::viz::Analyzer;
use crate::youtube;
use crate::dsp;
use engine::AutoState;
use crate::lyrics::LyState;
use crate::groups::{self, Album, Artist};
use crate::ipc::{self, Ipc};
use crate::media::{Media, PlayState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

mod albums;
mod engine;
mod fx;
mod integ;
mod integrations;
mod settings2;
mod np;
mod palette;
mod remote;
mod sound;
mod tui;
mod wa;

/// Bump when the layout/theme defaults change so old saved themes get reset once.
const UI_VERSION: u32 = 8;

/// Files saved before versioning existed (or without the field) must count as version 0,
/// not as the current version - otherwise the one-time theme reset never runs.
fn zero_version() -> u32 {
    0
}

/// The four looks of the app. It is never stored: it is worked out from the switches below, so it cannot disagree
/// with them.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Look {
    /// Stacked player / equaliser / playlist windows and a library window.
    Classic,
    /// Electric-blue boxes with labelled borders, neon glow and a boot log.
    Terminal,
    /// Mutube's panels as separate cards with gaps.
    Boxed,
    /// Mutube's panels, edge to edge with divider lines.
    Original,
}

impl Look {
    const ALL: [Look; 4] = [Look::Classic, Look::Terminal, Look::Boxed, Look::Original];

    fn key(self) -> &'static str {
        match self {
            Look::Classic => "classic",
            Look::Terminal => "terminal",
            Look::Boxed => "boxed",
            Look::Original => "original",
        }
    }
    fn name(self) -> &'static str {
        match self {
            Look::Classic => "Classic player",
            Look::Terminal => "Terminal",
            Look::Boxed => "Boxed cards",
            Look::Original => "Original",
        }
    }
    fn blurb(self) -> &'static str {
        match self {
            Look::Classic => "Stacked player, equaliser and playlist windows with a library window, in steel chrome and LED green.",
            Look::Terminal => "Electric-blue boxes with labelled borders, neon glow, a mini sidebar and a boot log.",
            Look::Boxed => "Mutube's own panels as separate cards with gaps between them.",
            Look::Original => "Mutube's own panels, edge to edge with divider lines.",
        }
    }
    /// The next look in the cycle (the L key).
    fn next(self) -> Look {
        let i = Look::ALL.iter().position(|l| *l == self).unwrap_or(0);
        Look::ALL[(i + 1) % Look::ALL.len()]
    }
}

/// Gap between cards (and around the window edge) in the boxed layout, in px.
const GAP: i8 = 8;

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    /// Off -> All -> One -> Off.
    fn next(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
enum Sort {
    #[default]
    Artist,
    Title,
    Album,
    Duration,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Library,
    Albums,
    Artists,
    YouTube,
    Playlists,
    Queue,
    Sound,
    Settings,
}

#[derive(Clone, Serialize, Deserialize)]
struct Playlist {
    name: String,
    tracks: Vec<Track>,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Persist {
    dirs: Vec<PathBuf>,
    theme: Theme,
    volume: f32,
    shuffle: bool,
    repeat: Repeat,
    playlists: Vec<Playlist>,
    queue: Vec<Track>,
    queue_idx: Option<usize>,
    show_np: bool,
    /// Boxed layout: every section is a bordered card with a gap around it (off = edge-to-edge panels with lines).
    cards: bool,
    /// Collapsed sidebar: just the boxed index and a tiny label per page.
    mini_nav: bool,
    /// The boot log and the staggered entrance of the panels at start.
    boot_anim: bool,
    /// The classic 90s-player look (stacked player / equaliser / playlist windows + a media-library window);
    /// off = the Mutube panels.
    winamp: bool,
    /// The theme of every look you have left (by `Look::key`), so each look keeps its own colours.
    look_themes: HashMap<String, Theme>,
    wa_eq: bool,
    wa_pl: bool,
    wa_ml: bool,
    /// Pixel scale of the classic windows: 0 = automatic, else 1 to 3.
    wa_scale: u8,
    /// The time display shows the time left instead of the time played.
    wa_remaining: bool,
    /// Windowshade bits: 2 = equaliser, 4 = playlist (collapsed to their title bar).
    wa_shade: u8,
    sort: Sort,
    #[serde(default = "zero_version")]
    ui_version: u32,
    autoplay: bool,
    eq: EqCfg,
    auto_clear_cache: bool,
    /// Right panel tab: 0 = up next, 1 = lyrics.
    np_tab: u8,
    /// YouTube ids kept permanently offline.
    kept: Vec<String>,
    /// Last songs played (palette "recent" list).
    recent: Vec<Track>,
    scrobble: crate::scrobble::ScrobbleCfg,
    discord_id: String,
    /// 0 = yt-dlp, 1 = Invidious, 2 = Piped
    yt_backend: u8,
    yt_instance: String,
    /// 0 = best, 1 = balanced, 2 = data saver
    yt_quality: u8,
    /// Extra command-line arguments for yt-dlp (advanced), e.g. `--cookies-from-browser firefox`.
    yt_args: String,
    /// Pass --force-ipv4 to yt-dlp: YouTube distrusts many IPv6 addresses and answers with a login check.
    yt_ipv4: bool,
    /// Max size of the streaming cache in MB (0 = unlimited).
    cache_cap_mb: u32,
    gapless: bool,
    /// Crossfade seconds (0 = off).
    crossfade: f32,
    /// Fade the music out over the last seconds of the sleep timer.
    sleep_fade: bool,
    /// Sleep timer minutes (0 = off). Not persisted across restarts by design.
    #[serde(skip)]
    sleep_mins: u32,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct EqCfg {
    on: bool,
    level: bool,
    preamp: f32,
    bands: [f32; 10],
    preset: String,
}

impl Default for EqCfg {
    fn default() -> Self {
        Self { on: false, level: false, preamp: 0.0, bands: [0.0; 10], preset: "Flat".into() }
    }
}

impl Persist {
    /// Which of the four looks the switches add up to.
    fn look(&self) -> Look {
        if self.winamp {
            Look::Classic
        } else if !self.cards {
            Look::Original
        } else if self.theme.tui {
            Look::Terminal
        } else {
            Look::Boxed
        }
    }

    /// Change the look. The theme of the look being left is remembered, and the target look gets the theme it had
    /// last time (or a fresh one), so colour choices belong to a look instead of being lost on every switch.
    fn set_look(&mut self, to: Look) {
        let from = self.look();
        if from == to {
            return;
        }
        self.look_themes.insert(from.key().to_string(), self.theme.clone());
        self.theme = match self.look_themes.get(to.key()) {
            Some(t) => t.clone(),
            None => match to {
                Look::Classic => Theme::winamp_from(&self.theme),
                Look::Terminal => Theme::terminal_from(&self.theme),
                Look::Boxed | Look::Original => Theme::original_from(&self.theme),
            },
        };
        // the theme's own flags and the layout switches have to agree with the look
        self.theme.wa = to == Look::Classic;
        self.theme.tui = to == Look::Terminal;
        self.winamp = to == Look::Classic;
        self.cards = to != Look::Original;
    }
}

impl Default for Persist {
    fn default() -> Self {
        let music = dirs::audio_dir()
            .or_else(|| dirs::home_dir().map(|h| h.join("Music")))
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            dirs: vec![music],
            theme: Theme::winamp_from(&Theme::default()),
            volume: 0.8,
            shuffle: false,
            repeat: Repeat::Off,
            playlists: vec![Playlist { name: "Liked".into(), tracks: vec![] }],
            queue: vec![],
            queue_idx: None,
            show_np: true,
            cards: true,
            mini_nav: false,
            boot_anim: true,
            winamp: true,
            look_themes: HashMap::new(),
            wa_eq: true,
            wa_pl: true,
            wa_ml: true,
            wa_scale: 0,
            wa_remaining: false,
            wa_shade: 0,
            sort: Sort::Artist,
            ui_version: UI_VERSION,
            autoplay: true,
            eq: EqCfg::default(),
            auto_clear_cache: true,
            np_tab: 0,
            kept: Vec::new(),
            recent: Vec::new(),
            scrobble: Default::default(),
            discord_id: String::new(),
            yt_backend: 0,
            yt_instance: String::new(),
            yt_quality: 0,
            yt_args: String::new(),
            yt_ipv4: true,
            cache_cap_mb: 0,
            gapless: true,
            crossfade: 0.0,
            sleep_fade: true,
            sleep_mins: 0,
        }
    }
}

enum Msg {
    Scanned(Vec<Track>),
    Yt(Result<Vec<Track>, String>),
    Downloaded(String, Result<PathBuf, String>),
    Radio(Result<Vec<Track>, String>),
    Pcm { gen: u64, id: String, start: f32, res: Result<PcmStream, String> },
    /// Background auto-advance started the next track (UI should sync queue_idx / current).
    /// `back` = it moved to an earlier track (Previous), so the UI should unwind its history instead of adding to it.
    AutoAdvanced { gen: u64, idx: usize, track: Track, back: bool },
    /// Play / pause was done by the background worker (window hidden): bring the UI in line.
    RemotePaused(bool),
    /// Background noticed end-of-queue with no repeat.
    AutoStopped { gen: u64 },
    Kept(String, Result<PathBuf, String>),
    LastfmLogin(Result<(String, String), String>),
    Lyrics { key: String, res: Result<Option<crate::lyrics::Lyrics>, String> },
    /// The background download of the official yt-dlp finished (new version, or why it failed).
    YtdlpUpdated(Result<String, String>),
}

pub struct App {
    ctx: egui::Context,
    cfg: Persist,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    thumbs: Thumbs,
    player: Arc<Mutex<Option<Player>>>,
    player_err: String,
    analyzer: Analyzer,

    // library
    library: Vec<Track>,
    view: Vec<usize>,
    view_dirty: bool,
    filter: String,
    sleep_fading: bool,
    np_w: f32,
    radio_force: bool,
    pending_seek: Option<(f32, Instant)>,
    buffering: bool,
    scrobbler: crate::scrobble::Scrobbler,
    live: Arc<Mutex<integ::Live>>,
    np_key: String,
    recent_ids: std::collections::VecDeque<String>,
    theme_import: String,
    lf_user: String,
    lf_pass: String,
    last_cache_check: Instant,
    search_idx: Vec<fuzzy::Fields>,
    lib_first: usize,
    fx: fx::Fx,
    lyrics: HashMap<String, LyState>,
    lyric_line: Option<usize>,
    q_drag: Option<usize>,
    q_sig: u64,
    fs_viz: bool,
    fs_last_move: Instant,
    last_tab: Tab,
    dl_progress: Arc<Mutex<HashMap<String, f32>>>,
    scanning: bool,
    scan_prog: Arc<library::ScanProgress>,
    dir_input: String,

    // youtube
    yt_ok: bool,
    ytdlp_busy: bool,
    /// Settings page: saved themes (re-read every 2 s, not every frame) and audio-cache size / file count.
    themes_cache: Option<(Instant, Vec<(PathBuf, String, Theme)>)>,
    cache_stats: Option<(Instant, f64, usize)>,
    ytdlp_auto_tried: bool,
    /// Boxes drawn this frame (legend + hover glow are painted over them afterwards), and the boot timeline.
    cards: Vec<(String, egui::Rect)>,
    boot_at: Instant,
    boot_done: bool,
    /// Which font mode is installed (monospace-everywhere or not), to re-install when the setting changes.
    fonts_mono: bool,
    // classic-player UI state
    wa_peaks: Vec<f32>,
    wa_sel: Vec<usize>,
    wa_anchor: Option<usize>,
    wa_scroll: f32,
    wa_last_idx: Option<usize>,
    /// The library window shows the "now playing" page instead of a tab.
    wa_np: bool,
    /// Open pop-up menu: 0 none, 1 equaliser presets, 2 playlist menu.
    wa_menu: u8,
    wa_menu_pos: egui::Pos2,
    wa_menu_t0: Instant,
    /// Fraction of the seek bar while it is being dragged (the seek happens on release).
    wa_drag: Option<f32>,
    yt_query: String,
    yt_results: Vec<Track>,
    yt_busy: bool,
    yt_note: String,
    downloading: HashSet<String>,
    ffmpeg_ok: bool,
    play_gen: u64,
    cur_stream: bool,
    seek_ui: Option<(f32, Instant)>,
    seeking: bool,
    loading: Option<String>,

    // playback
    current: Option<Track>,
    has_audio: bool,
    paused: bool,
    history: Vec<usize>,
    rng: u64,

    radio_busy: bool,


    // albums / artists
    albums: Vec<Album>,
    artists: Vec<Artist>,
    album_open: Option<usize>,
    artist_open: Option<usize>,
    album_filter: String,
    artist_filter: String,

    // command palette
    pal_open: bool,
    pal_q: String,
    pal_sel: usize,
    pal_items: Vec<palette::PItem>,

    // desktop integration
    ipc: Option<Ipc>,
    media: Option<Media>,
    feed_key: String,
    feed_last: Instant,
    viz_last: Instant,
    media_uid: String,
    media_state: Option<PlayState>,
    media_cover: bool,
    media_dirty: bool,
    media_pos_at: Instant,
    /// When the UI last ran a frame: the background MPRIS fallback only steps in while this goes stale.
    ui_beat: Arc<Mutex<Instant>>,
    /// (track uid, cover url) the UI last gave MPRIS, so the background fallback can reuse a local cover.
    cover_hint: Arc<Mutex<(String, String)>>,
    /// Text fetched from the system clipboard by a background `wl-paste` (taken by the next frame).
    clip_in: Arc<Mutex<Option<String>>>,
    /// The clipboard text Mutube last synced in either direction, so the two sides do not echo each other.
    clip_last: Arc<Mutex<String>>,
    clip_synced: Instant,

    /// Background watchdog flag (also used to arm auto-advance).
    wake_playing: Arc<AtomicBool>,
    /// Media keys / control-socket transport commands (work while the window is hidden).
    hub: Option<Arc<remote::Hub>>,
    /// Shared with the auto-advance thread: queue snapshot + player.
    auto: Arc<Mutex<AutoState>>,

    // ui
    tab: Tab,
    pl_sel: usize,
    pl_name_input: String,
    focus_search: bool,
    toasts: Vec<(String, Instant)>,
    applied: Option<(Theme, Rgb)>,
    dirty: bool,
    last_save: Instant,

    /// When Some, pause playback at this Instant (sleep timer).
    sleep_until: Option<Instant>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let state_path = library::config_dir().join("state.json");
        let mut cfg: Persist = match std::fs::read_to_string(&state_path) {
            Ok(txt) => serde_json::from_str(&txt).unwrap_or_else(|_| {
                // never silently discard a file we cannot read: keep it next to the fresh one
                let _ = std::fs::copy(&state_path, library::config_dir().join("state.json.corrupt"));
                Persist::default()
            }),
            Err(_) => Persist::default(),
        };
        if cfg.ui_version < 5 {
            cfg.theme = Theme::default();
            cfg.show_np = true;
        } else if cfg.ui_version < 7 {
            // v7: the electric-blue terminal look. The previous theme is kept as a file ("before-tui") that can be
            // loaded again from Settings > Themes; visualiser, motion and font-size choices carry over.
            let old = cfg.theme.clone();
            if let Ok(j) = serde_json::to_string_pretty(&old) {
                let dir = library::config_dir().join("themes");
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join("before-tui.json"), j);
            }
            cfg.theme = Theme { show_viz: old.show_viz, viz_style: old.viz_style, motion: old.motion, beat_ui: old.beat_ui, font_scale: old.font_scale, ..Theme::default() };
        }
        if cfg.ui_version < 8 {
            // v8: the classic 90s player look. The theme you had is kept as a file ("before-classic") and is what
            // comes back when the classic look is switched off in Settings.
            let old = cfg.theme.clone();
            if let Ok(j) = serde_json::to_string_pretty(&old) {
                let dir = library::config_dir().join("themes");
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join("before-classic.json"), j);
            }
            cfg.look_themes.insert(Look::Terminal.key().to_string(), old.clone());
            cfg.theme = Theme::winamp_from(&old);
            cfg.winamp = true;
        }
        // MUTUBE_UI=classic / terminal / boxed / original forces the look at start (a way back if something looks off)
        match std::env::var("MUTUBE_UI").ok().as_deref() {
            Some("tui") | Some("terminal") => cfg.set_look(Look::Terminal),
            Some("winamp") | Some("classic") => cfg.set_look(Look::Classic),
            Some("boxed") | Some("cards") => cfg.set_look(Look::Boxed),
            Some("original") | Some("flat") => cfg.set_look(Look::Original),
            _ => {}
        }
        cfg.ui_version = UI_VERSION;
        // a style that no longer exists (the removed Particles) falls back to the first one
        if cfg.theme.viz_style as usize >= viz2::STYLE_NAMES.len() {
            cfg.theme.viz_style = 0;
        }
        let mono_ui0 = cfg.theme.mono_ui;
        crate::fonts::install(&cc.egui_ctx, mono_ui0);
        let (tx, rx) = channel();
        let (player, player_err) = match Player::new(cfg.volume) {
            Ok(p) => (Arc::new(Mutex::new(Some(p))), String::new()),
            Err(e) => (Arc::new(Mutex::new(None)), e),
        };
        let library = library::load_library();
        let current = cfg.queue_idx.and_then(|i| cfg.queue.get(i).cloned());
        let auto0 = Arc::new(Mutex::new(AutoState::new(&cfg)));
        let scrobbler0 = crate::scrobble::Scrobbler::new(cfg.scrobble.clone());
        let mut app = Self {
            ctx: cc.egui_ctx.clone(),
            thumbs: Thumbs::new(&cc.egui_ctx),
            tx,
            rx,
            player,
            player_err,
            analyzer: Analyzer::new(64),
            view: vec![],
            view_dirty: true,
            filter: String::new(),
            sleep_fading: false,
            np_w: 372.0,
            radio_force: false,
            pending_seek: None,
            buffering: false,
            scrobbler: scrobbler0.clone(),
            live: Arc::new(Mutex::new(integ::Live::new(scrobbler0))),
            np_key: String::new(),
            recent_ids: Default::default(),
            theme_import: String::new(),
            lf_user: String::new(),
            lf_pass: String::new(),
            last_cache_check: Instant::now(),
            search_idx: Vec::new(),
            lib_first: 0,
            fx: fx::Fx::default(),
            lyrics: HashMap::new(),
            lyric_line: None,
            q_drag: None,
            q_sig: 0,
            fs_viz: false,
            fs_last_move: Instant::now(),
            last_tab: Tab::Library,
            dl_progress: Arc::new(Mutex::new(HashMap::new())),
            scanning: false,
            scan_prog: Arc::new(Default::default()),
            dir_input: String::new(),
            yt_ok: youtube::available(),
            ytdlp_busy: false,
            themes_cache: None,
            cache_stats: None,
            ytdlp_auto_tried: false,
            cards: Vec::new(),
            boot_at: Instant::now(),
            boot_done: false,
            fonts_mono: mono_ui0,
            wa_peaks: vec![0.0; 19],
            wa_sel: Vec::new(),
            wa_anchor: None,
            wa_scroll: 0.0,
            wa_last_idx: None,
            wa_np: false,
            wa_menu: 0,
            wa_menu_pos: egui::pos2(0.0, 0.0),
            wa_menu_t0: Instant::now(),
            wa_drag: None,
            yt_query: String::new(),
            yt_results: vec![],
            yt_busy: false,
            yt_note: String::new(),
            downloading: HashSet::new(),
            ffmpeg_ok: pcm::ffmpeg_available(),
            play_gen: 0,
            cur_stream: false,
            seek_ui: None,
            seeking: false,
            loading: None,
            current,
            has_audio: false,
            paused: false,
            history: vec![],
            rng: 0x9E3779B97F4A7C15
                ^ std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(1),
            radio_busy: false,
            albums: vec![],
            artists: vec![],
            album_open: None,
            artist_open: None,
            album_filter: String::new(),
            artist_filter: String::new(),
            pal_open: false,
            pal_q: String::new(),
            pal_sel: 0,
            pal_items: vec![],
            ipc: None,
            media: None,
            feed_key: String::new(),
            feed_last: Instant::now(),
            viz_last: Instant::now(),
            media_uid: String::new(),
            media_state: None,
            media_cover: false,
            media_dirty: false,
            media_pos_at: Instant::now(),
            ui_beat: Arc::new(Mutex::new(Instant::now())),
            cover_hint: Arc::new(Mutex::new((String::new(), String::new()))),
            clip_in: Arc::new(Mutex::new(None)),
            clip_last: Arc::new(Mutex::new(String::new())),
            clip_synced: Instant::now() - Duration::from_secs(5),
            wake_playing: Arc::new(AtomicBool::new(false)),
            hub: None,
            auto: auto0,
            tab: Tab::Library,
            pl_sel: 0,
            pl_name_input: String::new(),
            focus_search: false,
            toasts: vec![],
            applied: None,
            dirty: false,
            last_save: Instant::now(),
            sleep_until: None,
            library,
            cfg,
        };
        app.apply_yt_settings();
        app.restart_discord();
        engine::spawn(app.ctx.clone(), app.wake_playing.clone(), app.auto.clone(), app.player.clone(), app.tx.clone(), app.live.clone(), app.ffmpeg_ok, app.yt_ok);
        app.rebuild_groups();
        app.push_dsp();
        cc.egui_ctx.add_plugin(crate::clip::CopyOut { last: app.clip_last.clone() });
        app.init_integrations(&cc.egui_ctx);
        // an empty library, or one saved before covers were fingerprinted (every song would otherwise keep sharing
        // the first cover of its folder): scan now
        if app.library.is_empty() || app.library.iter().any(|t| matches!(t.source, Source::Local(_)) && (t.art == 0 || t.tech == 0)) {
            app.start_scan();
        }
        app
    }

    // ───────────────────────── plumbing ─────────────────────────

    fn set_sleep_timer(&mut self, mins: u32) {
        self.cfg.sleep_mins = mins;
        if self.sleep_fading {
            self.sleep_fading = false;
            self.with_player(|p| p.dsp().fade_master(1.0, 0.3));
        }
        if mins == 0 {
            self.sleep_until = None;
            self.toast("Sleep timer off");
        } else {
            self.sleep_until = Some(Instant::now() + Duration::from_secs(mins as u64 * 60));
            self.toast(format!("Sleep in {mins} min"));
        }
    }

    fn sleep_remaining_label(&self) -> Option<String> {
        let deadline = self.sleep_until?;
        let left = deadline.saturating_duration_since(Instant::now());
        let total = left.as_secs();
        let m = total / 60;
        let s = total % 60;
        Some(format!("Sleep {m}:{s:02}"))
    }

    fn toast(&mut self, s: impl Into<String>) {
        let s: String = s.into();
        // never stack identical messages (a failing stream used to spam the same error)
        if self.toasts.iter().any(|(t, at)| *t == s && at.elapsed() < Duration::from_secs(8)) {
            return;
        }
        self.toasts.push((s, Instant::now()));
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }


    fn with_player_mut<R>(&self, f: impl FnOnce(&mut Player) -> R) -> Option<R> {
        self.player.lock().ok().and_then(|mut g| g.as_mut().map(f))
    }

    fn with_player<R>(&self, f: impl FnOnce(&Player) -> R) -> Option<R> {
        self.player.lock().ok().and_then(|g| g.as_ref().map(f))
    }

    /// Push current queue / play state to the background engine thread.
    fn sync_auto(&self, armed: bool) {
        let queued = self.with_player(|p| p.has_queued_next()).unwrap_or(false);
        if let Ok(mut s) = self.auto.lock() {
            s.queue = self.cfg.queue.clone();
            s.idx = self.cfg.queue_idx;
            s.repeat = self.cfg.repeat;
            s.shuffle = self.cfg.shuffle;
            s.play_gen = self.play_gen;
            s.volume = self.cfg.volume;
            s.gapless = self.cfg.gapless;
            s.crossfade = self.cfg.crossfade;
            s.cur_dur = self.current.as_ref().map(|t| t.duration).unwrap_or(0.0);
            s.cur = self.current.clone();
            s.cur_at = self.cfg.queue_idx;
            s.has_audio = self.has_audio;
            s.paused = self.paused;
            s.busy = self.loading.is_some() || self.seeking;
            if !queued {
                // a pre-opened next track may be stale now (queue / shuffle / repeat changed): re-pick it
                s.next = None;
                s.ready = None;
                s.token += 1;
                s.preparing = false;
            }
            if armed && !s.armed {
                s.ever_live = false;
            }
            s.armed = armed;
        }
        self.wake_playing.store(armed || self.loading.is_some() || self.seeking, Ordering::Relaxed);
    }

    fn save(&mut self) {
        if let Ok(s) = serde_json::to_string_pretty(&self.cfg) {
            // write-then-rename: a crash mid-save can no longer wipe playlists
            let dir = library::config_dir();
            let tmp = dir.join("state.json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, dir.join("state.json"));
            }
        }
        self.dirty = false;
        self.last_save = Instant::now();
    }

    fn rand(&mut self) -> u64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng
    }

    fn start_scan(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let (dirs, tx, ctx) = (self.cfg.dirs.clone(), self.tx.clone(), self.ctx.clone());
        let (itx, irx) = channel();
        let old = self.library.clone();
        let prog = self.scan_prog.clone();
        std::thread::spawn(move || {
            library::scan(dirs, old, prog, itx);
        });
        std::thread::spawn(move || {
            if let Ok(v) = irx.recv() {
                let _ = tx.send(Msg::Scanned(v));
                ctx.request_repaint();
            }
        });
    }

    fn poll_msgs(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::AutoAdvanced { gen, idx, track, back } => {
                    // Background thread already started audio; just sync UI state.
                    if gen >= self.play_gen {
                        self.play_gen = gen;
                        if back {
                            if self.history.last() == Some(&idx) {
                                self.history.pop();
                            }
                        } else if let Some(prev) = self.cfg.queue_idx.filter(|&p| p != idx) {
                            self.history.push(prev);
                        }
                        self.cfg.queue_idx = Some(idx);
                        self.current = Some(track);
                        self.auto_clean_cache(true);
                        self.has_audio = true;
                        self.paused = false;
                        self.loading = None;
                        self.seeking = false;
                        self.seek_ui = None;
                        self.cur_stream = matches!(
                            self.current.as_ref().map(|t| &t.source),
                            Some(Source::Youtube(_))
                        );
                        self.dirty = true;
                        self.media_dirty = true;
                        self.sync_auto(true);
                        self.prefetch_next();
                        self.maybe_radio();
                    }
                }
                Msg::RemotePaused(p) => {
                    self.paused = p;
                    self.has_audio = true;
                    self.media_dirty = true;
                    self.sync_auto(!p);
                }
                Msg::Kept(id, r) => match r {
                Ok(_) => {
                    if !self.cfg.kept.contains(&id) {
                        self.cfg.kept.push(id);
                    }
                    self.toast("Kept offline");
                    self.dirty = true;
                }
                Err(e) => self.toast(format!("Could not keep track: {e}")),
            },
            Msg::LastfmLogin(r) => match r {
                Ok((user, sk)) => {
                    self.cfg.scrobble.lastfm_user = user;
                    self.cfg.scrobble.lastfm_session = sk;
                    self.lf_pass.clear();
                    self.scrobbler.set_config(self.cfg.scrobble.clone());
                    self.sync_live();
                    self.toast("Last.fm connected");
                    self.dirty = true;
                }
                Err(e) => self.toast(format!("Last.fm login failed: {e}")),
            },
            Msg::Lyrics { key, res } => {
                self.lyrics.insert(
                    key,
                    match res {
                        Ok(Some(l)) => LyState::Ready(l),
                        Ok(None) => LyState::NotFound,
                        Err(e) => LyState::Failed(e),
                    },
                );
            }
            Msg::AutoStopped { gen } => {
                    if gen >= self.play_gen {
                        self.auto_clean_cache(false);
                        self.has_audio = false;
                        self.paused = false;
                        self.loading = None;
                        self.sync_auto(false);
                        self.media_dirty = true;
                    }
                }
                Msg::Scanned(v) => {
                    self.scanning = false;
                    library::save_library(&v);
                    let n = v.len();
                    self.library = v;
                    self.view_dirty = true;
                    self.rebuild_groups();
                    self.toast(format!("Library scanned: {n} tracks"));
                }
                Msg::Yt(r) => {
                    self.yt_busy = false;
                    match r {
                        Ok(v) => {
                            self.yt_note = format!("{} results", v.len());
                            self.yt_results = v;
                        }
                        Err(e) => self.yt_note = format!("Search failed: {e}"),
                    }
                }
                Msg::Pcm { gen, id, start, res } => {
                    if gen != self.play_gen {
                        continue; // stale (track changed / newer seek); dropping kills its ffmpeg
                    }
                    let waiting = self.loading.as_deref() == Some(id.as_str());
                    match res {
                        Ok(stream) => {
                            if waiting {
                                self.loading = None;
                            }
                            self.seeking = false;
                            self.seek_ui = None;
                            if self.with_player_mut(|pl| pl.play_pcm(stream, start, if start > 0.5 { 0.06 } else { 0.0 })).is_some() {
                                self.has_audio = true;
                                self.paused = false;
                                self.sync_auto(true);
                            }
                        }
                        Err(e) => {
                            self.toast(format!("Stream failed: {}", youtube::friendly_error(&e)));
                            self.on_stream_error(&e);
                            if !waiting {
                                // a failed seek: carry on with the old audio
                                self.with_player(|pl| pl.resume());
                                self.seeking = false;
                                self.seek_ui = None;
                            }
                            if waiting {
                                self.loading = None;
                                if start < 0.5 && self.yt_ok {
                                    self.toast("Falling back to download");
                                    self.loading = Some(id.clone());
                                    self.cur_stream = false;
                                    self.spawn_download(id);
                                }
                            }
                        }
                    }
                }
                Msg::Radio(r) => {
                    self.radio_busy = false;
                    if let Ok(v) = r {
                        let mut added = 0;
                        for t in v {
                            // radio continuity: never repeat what is queued or was played recently
                            let recent = t.yt_id().map(|id| self.recent_ids.iter().any(|r| r == id)).unwrap_or(false);
                            if !recent && !self.cfg.queue.iter().any(|x| x.same(&t)) {
                                self.cfg.queue.push(t);
                                added += 1;
                            }
                        }
                        // keep the queue (and saved state) from growing forever during long radio sessions
                        if let Some(ci) = self.cfg.queue_idx {
                            if ci > 150 {
                                let drop = ci - 30;
                                self.cfg.queue.drain(0..drop);
                                self.cfg.queue_idx = Some(ci - drop);
                                for h in self.history.iter_mut() {
                                    *h = h.saturating_sub(drop);
                                }
                            }
                        }
                        if added > 0 {
                            self.dirty = true;
                        }
                    }
                }
                Msg::Downloaded(id, r) => {
                    self.downloading.remove(&id);
                    let waiting = self.loading.as_deref() == Some(id.as_str());
                    match r {
                        Ok(path) => {
                            if waiting {
                                self.loading = None;
                                self.begin_audio(path);
                            }
                        }
                        Err(e) => {
                            if waiting {
                                self.loading = None;
                            }
                            self.toast(format!("Download failed: {}", youtube::friendly_error(&e)));
                            self.on_stream_error(&e);
                        }
                    }
                }
                Msg::YtdlpUpdated(r) => {
                    self.ytdlp_busy = false;
                    match r {
                        Ok(v) => {
                            self.yt_ok = youtube::available();
                            self.toast(format!("yt-dlp updated to {v}. Try the song again."));
                        }
                        Err(e) => self.toast(format!("yt-dlp update failed: {e}")),
                    }
                }
            }
        }
    }

    /// The colour the accent is heading towards (cover-derived or the chosen one).
    fn accent_target(&self) -> Rgb {
        let th = &self.cfg.theme;
        if th.art_accent {
            if let Some(a) = self.current.as_ref().and_then(|t| self.thumbs.accent(t)) {
                return a;
            }
        }
        th.accent
    }

    /// The live accent: glides smoothly between covers instead of snapping.
    fn accent_rgb(&self) -> Rgb {
        if self.cfg.theme.motion {
            self.fx.acc
        } else {
            self.accent_target()
        }
    }

    /// Frame for one of the four panels. Boxed layout: a bordered card with a gap around it (`gap` = outer margin
    /// left / right / top / bottom in half-gaps, so two neighbours add up to one gap); flat layout: the plain panel.
    fn panel_frame(&self, fill: Color32, inner: Margin, gap: [i8; 4], fade: f32) -> Frame {
        let f = Frame::new().fill(fill.gamma_multiply(fade)).inner_margin(inner);
        if !self.cfg.cards {
            return f;
        }
        let th = &self.cfg.theme;
        let h = GAP / 2;
        // terminal look: a solid 2px border in the theme's border colour; otherwise a softer hairline
        let stroke = if th.tui { Stroke::new(2.0, col(th.border).gamma_multiply(fade)) } else { Stroke::new(th.border_w.clamp(1.0, 2.0), ui::with_alpha(col(th.border), 0.7 * fade)) };
        f.outer_margin(Margin { left: gap[0] * h, right: gap[1] * h, top: gap[2] * h, bottom: gap[3] * h }).stroke(stroke)
    }

    /// Extra panel size taken by the gaps (half-gap units), so a card's content keeps its width.
    fn gap_px(&self, half_gaps: i8) -> f32 {
        if self.cfg.cards {
            (half_gaps * (GAP / 2)) as f32
        } else {
            0.0
        }
    }

    /// Switch the look (Settings, the L key, the command palette) and say which one it is.
    fn set_look(&mut self, look: Look) {
        self.cfg.set_look(look);
        self.dirty = true;
        self.toast(format!("Look: {}", look.name()));
    }

    /// Panel fill: translucent when the blurred-cover backdrop is showing (frosted glass).
    fn glass(&self, c: Rgb) -> Color32 {
        let th = &self.cfg.theme;
        let a = if th.backdrop && self.fx.bd_cur.is_some() { (255.0 * (1.0 - 0.62 * th.glass.clamp(0.0, 1.0))) as u8 } else { 255 };
        Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a)
    }

    /// Blurred cover over the whole window (cross-fades between songs), behind every panel.
    fn paint_backdrop(&self, ctx: &egui::Context) {
        let th = &self.cfg.theme;
        let screen = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::background());
        p.rect_filled(screen, 0.0, col(th.bg)); // also what shows in the gaps between cards
        if !th.backdrop {
            return;
        }
        let s = screen.width().max(screen.height()) * 1.2;
        let r = egui::Rect::from_center_size(screen.center(), vec2(s, s));
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let t = self.fx.bd_t;
        if let Some(prev) = &self.fx.bd_prev {
            p.image(prev.id(), r, uv, Color32::from_white_alpha(((1.0 - t) * 230.0) as u8));
        }
        if let Some(cur) = &self.fx.bd_cur {
            p.image(cur.id(), r, uv, Color32::from_white_alpha((t * 230.0) as u8));
            // darken for legibility; stronger at the bottom where the player bar sits
            ui::grad_rect(&p, screen, ui::with_alpha(col(th.bg), 0.42), ui::with_alpha(col(th.bg), 0.74));
        }
    }

    /// Cheap fingerprint of everything the engine thread needs to know about the queue.
    fn queue_sig(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.cfg.queue.len().hash(&mut h);
        self.cfg.queue_idx.hash(&mut h);
        (self.cfg.repeat as u8, self.cfg.shuffle, self.cfg.gapless, self.cfg.crossfade.to_bits()).hash(&mut h);
        for t in &self.cfg.queue {
            match &t.source {
                Source::Local(p) => p.hash(&mut h),
                Source::Youtube(id) => id.hash(&mut h),
            }
        }
        h.finish()
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        let acc = self.accent_rgb();
        let key = (self.cfg.theme.clone(), acc);
        if self.applied.as_ref() != Some(&key) {
            theme::apply(ctx, &self.cfg.theme, acc);
            self.applied = Some(key);
        }
    }

    fn rebuild_view(&mut self) {
        if self.search_idx.len() != self.library.len() {
            self.search_idx = self.library.iter().map(|t| fuzzy::Fields::new(&t.title, &t.artist, &t.album)).collect();
        }
        let q = fuzzy::Query::new(&self.filter);
        let lib = &self.library;
        let mut v: Vec<usize> = fuzzy::search(&q, &self.search_idx);
        if q.is_empty() {
            // no query: the chosen sort order (keys computed once per track, not once per comparison)
            match self.cfg.sort {
                Sort::Artist => v.sort_by_cached_key(|&i| (lib[i].artist.to_lowercase(), lib[i].album.to_lowercase(), lib[i].disc, lib[i].no, lib[i].title.to_lowercase())),
                Sort::Title => v.sort_by_cached_key(|&i| lib[i].title.to_lowercase()),
                Sort::Album => v.sort_by_cached_key(|&i| (lib[i].album.to_lowercase(), lib[i].disc, lib[i].no, lib[i].title.to_lowercase())),
                Sort::Duration => v.sort_by(|&a, &b| lib[a].duration.total_cmp(&lib[b].duration)),
            }
        } // with a query, results stay ranked by match quality
        self.view = v;
        self.view_dirty = false;
    }

    /// Label of the group a library row belongs to (for the sticky header).
    fn group_label(&self, row: usize) -> String {
        let Some(&i) = self.view.get(row) else { return String::new() };
        let t = &self.library[i];
        if !self.filter.is_empty() {
            return format!("{} results", self.view.len());
        }
        match self.cfg.sort {
            Sort::Artist => t.artist.clone(),
            Sort::Album => format!("{} - {}", t.album, t.artist),
            Sort::Title => t.title.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default(),
            Sort::Duration => String::new(),
        }
    }

    // ───────────────────────── playback ─────────────────────────

    fn play_list(&mut self, tracks: Vec<Track>, start: usize) {
        if tracks.is_empty() {
            return;
        }
        self.cfg.queue = tracks;
        self.history.clear();
        self.start_index(start.min(self.cfg.queue.len() - 1));
    }

    /// Autoplay: when a YouTube track is playing and the queue is running low, append related songs.
    fn maybe_radio(&mut self) {
        if !self.cfg.autoplay || !self.yt_ok || self.radio_busy {
            return;
        }
        let Some(cur) = self.current.clone() else { return };
        let idx = self.cfg.queue_idx.unwrap_or(0);
        let left = self.cfg.queue.len().saturating_sub(idx + 1);
        // fetch early (5 left) so a slow request never runs the queue dry; local songs only seed at the very end
        if left > if cur.is_yt() { 5 } else { 0 } && !self.radio_force {
            return;
        }
        self.radio_force = false;
        self.radio_busy = true;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = match cur.yt_id() {
                Some(id) => youtube::radio(id).or_else(|_| youtube::search_or_resolve(&format!("{} {}", cur.artist, cur.title), 20)),
                // a local song: find it on YouTube, then continue from its mix
                None => youtube::search_or_resolve(&format!("{} {}", cur.artist, cur.title), 1)
                    .and_then(|v| v.first().and_then(|t| t.yt_id().map(|s| s.to_string())).ok_or_else(|| "no match".to_string()))
                    .and_then(|id| youtube::radio(&id)),
            };
            let _ = tx.send(Msg::Radio(r));
            ctx.request_repaint();
        });
    }

    /// Auto-clear the YouTube audio cache: drop everything except the current track and the next
    /// one (kept because the no-ffmpeg fallback prefetches it). Runs off the UI thread.
    fn auto_clean_cache(&self, keep_current: bool) {
        if !self.cfg.auto_clear_cache {
            return;
        }
        let mut keep: Vec<String> = Vec::new();
        if keep_current {
            if let Some(Track { source: Source::Youtube(id), .. }) = &self.current {
                keep.push(id.clone());
            }
            if let Some(i) = self.cfg.queue_idx {
                if let Some(Track { source: Source::Youtube(id), .. }) = self.cfg.queue.get(i + 1) {
                    keep.push(id.clone());
                }
            }
        }
        std::thread::spawn(move || youtube::clear_cache_except(&keep));
    }

    fn start_index(&mut self, i: usize) {
        let Some(t) = self.cfg.queue.get(i).cloned() else { return };
        self.cfg.queue_idx = Some(i);
        self.current = Some(t.clone());
        self.auto_clean_cache(true);
        self.dirty = true;
        self.play_gen += 1;
        self.cur_stream = false;
        self.seek_ui = None;
        self.seeking = false;
        self.paused = false;
        self.sync_auto(false); // disarm until begin_audio / stream actually starts
        match &t.source {
            Source::Local(p) => {
                self.loading = None;
                self.begin_audio(p.clone());
            }
            Source::Youtube(id) => {
                if let Some(k) = youtube::kept(id) {
                    // kept offline: instant, seekable, no network
                    self.loading = None;
                    self.begin_audio(k);
                } else if self.ffmpeg_ok && (self.yt_ok || youtube::cached_any(id).is_some()) {
                    // Stream (or play the saved copy) through ffmpeg: instant start, instant seeking.
                    self.with_player_mut(|pl| pl.stop());
                    self.has_audio = false;
                    self.loading = Some(id.clone());
                    self.cur_stream = true;
                    self.sync_auto(false);
                    self.spawn_pcm(id.clone(), 0.0);
                } else if let Some(p) = youtube::cached(id) {
                    self.loading = None;
                    self.begin_audio(p);
                } else {
                    self.with_player_mut(|pl| pl.stop());
                    self.has_audio = false;
                    self.loading = Some(id.clone());
                    self.sync_auto(false);
                    self.toast("ffmpeg not found - downloading first (sudo pacman -S ffmpeg for instant streaming)");
                    self.spawn_download(id.clone());
                }
            }
        }
        self.prefetch_next();
        self.maybe_radio();
    }

    /// Stream a YouTube track (yt-dlp -> ffmpeg -> speakers) starting at `start` seconds.
    /// Also used for seeking: the stream is simply restarted at the new position.
    fn spawn_pcm(&mut self, id: String, start: f32) {
        let gen = self.play_gen;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            // a finished copy in the cache is played from disk (instant start + instant seek)
            // kept copy > cached copy > direct URL (fast seeks) > yt-dlp pipe; the first that opens wins
            let mut inputs: Vec<Input> = Vec::new();
            if let Some(k) = youtube::kept(&id) {
                inputs.push(Input::Path(k.display().to_string()));
            }
            inputs.extend(youtube::stream_inputs(&id, start));
            let mut res = Err("no way to open this stream (need ffmpeg + yt-dlp or an Invidious/Piped instance)".to_string());
            for input in &inputs {
                res = PcmStream::start(input, start);
                if res.is_ok() {
                    break;
                }
            }
            let _ = tx.send(Msg::Pcm { gen, id, start, res });
            ctx.request_repaint();
        });
    }

    fn spawn_download(&mut self, id: String) {
        if !self.yt_ok {
            self.loading = None;
            self.toast("yt-dlp not found - install it: sudo pacman -S yt-dlp");
            return;
        }
        if !self.downloading.insert(id.clone()) {
            return;
        }
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = youtube::download(&id);
            let _ = tx.send(Msg::Downloaded(id, r));
            ctx.request_repaint();
        });
    }

    /// Only the download fallback prefetches; streaming starts live.
    fn prefetch_next(&mut self) {
        if self.ffmpeg_ok && self.yt_ok {
            return;
        }
        let Some(i) = self.cfg.queue_idx else { return };
        if let Some(Track { source: Source::Youtube(id), .. }) = self.cfg.queue.get(i + 1).cloned() {
            if youtube::cached(&id).is_none() && self.yt_ok {
                self.spawn_download(id);
            }
        }
    }

    fn begin_audio(&mut self, path: PathBuf) {
        let result = self.with_player_mut(|pl| pl.play_file(&path));
        match result {
            None => {
                self.toast("No audio output available");
            }
            Some(Ok(())) => {
                self.has_audio = true;
                self.paused = false;
                self.sync_auto(true);
            }
            Some(Err(e)) => {
                self.has_audio = false;
                self.sync_auto(false);
                self.toast(format!("Playback failed: {e}"));
            }
        }
    }

    fn toggle_play(&mut self) {
        if self.loading.is_some() || self.seeking {
            return;
        }
        if self.has_audio {
            if self.paused {
                self.with_player(|pl| pl.resume());
            } else {
                self.with_player(|pl| pl.pause());
            }
            self.paused = !self.paused;
            self.sync_auto(self.has_audio && !self.paused);
        } else if let Some(i) = self.cfg.queue_idx.filter(|&i| i < self.cfg.queue.len()) {
            self.start_index(i);
        } else if !self.cfg.queue.is_empty() {
            self.start_index(0);
        } else if !self.library.is_empty() {
            if self.view_dirty {
                self.rebuild_view();
            }
            let tracks: Vec<Track> = self.view.iter().map(|&i| self.library[i].clone()).collect();
            self.play_list(tracks, 0);
        }
    }

    fn advance(&mut self, auto: bool) {
        let n = self.cfg.queue.len();
        if n == 0 {
            return;
        }
        let cur = self.cfg.queue_idx.unwrap_or(0);
        if auto && self.cfg.repeat == Repeat::One {
            self.start_index(cur);
            return;
        }
        let next = if self.cfg.shuffle && n > 1 {
            let mut j = (self.rand() % n as u64) as usize;
            if j == cur {
                j = (j + 1) % n;
            }
            Some(j)
        } else if cur + 1 < n {
            Some(cur + 1)
        } else if self.cfg.repeat == Repeat::All {
            Some(0)
        } else {
            None
        };
        match next {
            Some(j) => {
                self.history.push(cur);
                self.start_index(j);
            }
            None => {
                self.with_player_mut(|pl| pl.stop());
                self.has_audio = false;
                self.paused = false;
                self.sync_auto(false);
            }
        }
    }

    fn prev(&mut self) {
        let pos = self.display_pos();
        if pos > 3.0 && self.has_audio {
            self.seek_to(0.0);
            return;
        }
        if let Some(j) = self.history.pop() {
            self.start_index(j);
        } else if let Some(c) = self.cfg.queue_idx {
            self.start_index(c.saturating_sub(1));
        }
    }

    /// Position to show: the seek target right away (so the bar reacts instantly), else the real position.
    fn display_pos(&self) -> f32 {
        if let Some((t, _)) = self.seek_ui {
            return t;
        }
        self.with_player(|p| p.pos()).unwrap_or(0.0)
    }

    fn seek_to(&mut self, secs: f32) {
        if !self.has_audio && !self.cur_stream {
            return;
        }
        let secs = secs.max(0.0);
        self.media_dirty = true;
        self.seek_ui = Some((secs, Instant::now()));
        if self.cur_stream {
            // YouTube / ffmpeg stream: restart the pipe at the new offset
            if let Some(Track { source: Source::Youtube(id), .. }) = self.current.clone() {
                self.play_gen += 1;
                self.seeking = true;
                // keep playing the old position while the new one connects, then swap with a short fade
                self.sync_auto(false);
                self.spawn_pcm(id, secs);
            }
            return;
        }

        // Local file, or a cached YouTube file played via rodio: re-open + decoder seek.
        // In-place rodio try_seek is unreliable (esp. seeking backwards) and leaves the bar stuck.
        let path = match self.current.as_ref().map(|t| &t.source) {
            Some(Source::Local(p)) => Some(p.clone()),
            Some(Source::Youtube(id)) => youtube::cached_any(id).or_else(|| youtube::cached(id)),
            None => None,
        };
        if let Some(path) = path {
            match self.with_player_mut(|p| p.play_file_at(&path, secs)) {
                Some(Ok(())) => {
                    self.has_audio = true;
                    self.paused = false;
                    self.seek_ui = None;
                    self.sync_auto(true);
                }
                Some(Err(e)) => {
                    self.toast(format!("Seek failed: {e}"));
                    self.seek_ui = None;
                }
                None => {
                    self.seek_ui = None;
                }
            }
        } else {
            self.with_player(|p| p.seek(secs));
        }
    }

    fn seek_rel(&mut self, d: f32) {
        if !self.has_audio {
            return;
        }
        let dur = self.current.as_ref().map(|t| t.duration).unwrap_or(0.0);
        let base = self.pending_seek.map(|(t, _)| t).unwrap_or_else(|| self.display_pos());
        let mut t = base + d;
        if dur > 0.0 {
            t = t.min(dur - 1.0);
        }
        let t = t.max(0.0);
        if self.cur_stream {
            // streams restart a process per seek: coalesce rapid arrow-key presses into one jump
            self.pending_seek = Some((t, Instant::now()));
            self.seek_ui = Some((t, Instant::now()));
            self.ctx.request_repaint_after(Duration::from_millis(280));
        } else {
            self.seek_to(t);
        }
    }

    fn set_volume(&mut self, v: f32) {
        self.cfg.volume = v.clamp(0.0, 1.0);
        self.with_player_mut(|p| p.set_volume(self.cfg.volume));
        if let Ok(mut s) = self.auto.lock() {
            s.volume = self.cfg.volume;
        }
        self.dirty = true;
    }

    fn enqueue(&mut self, t: Track, next: bool) {
        let at = if next { self.cfg.queue_idx.map(|i| i + 1).unwrap_or(0) } else { self.cfg.queue.len() };
        let at = at.min(self.cfg.queue.len());
        self.cfg.queue.insert(at, t);
        self.dirty = true;
        self.toast(if next { "Playing next" } else { "Added to queue" });
        self.prefetch_next();
    }

    fn add_to_playlist(&mut self, pl: usize, t: Track) {
        let msg = match self.cfg.playlists.get_mut(pl) {
            Some(p) if p.tracks.iter().any(|x| x.same(&t)) => format!("Already in {}", p.name),
            Some(p) => {
                p.tracks.push(t);
                format!("Added to {}", p.name)
            }
            None => return,
        };
        self.dirty = true;
        self.toast(msg);
    }

    fn open_web(&mut self, t: &Track) {
        if let Source::Youtube(id) = &t.source {
            let _ = std::process::Command::new("xdg-open").arg(youtube::watch_url(id)).spawn();
        }
    }

    /// Handle actions common to every list. Returns true if handled.
    fn common_act(&mut self, act: &RowAct, t: &Track) -> bool {
        match act {
            RowAct::PlayNext => self.enqueue(t.clone(), true),
            RowAct::Enqueue => self.enqueue(t.clone(), false),
            RowAct::AddToPlaylist(i) => self.add_to_playlist(*i, t.clone()),
            RowAct::OpenWeb => self.open_web(t),
            _ => return false,
        }
        true
    }

    fn yt_search(&mut self) {
        let q = self.yt_query.trim().to_string();
        if q.is_empty() || self.yt_busy {
            return;
        }
        if !self.yt_ok {
            self.yt_ok = youtube::available();
            if !self.yt_ok {
                self.yt_note = "yt-dlp not found. Install it: sudo pacman -S yt-dlp".into();
                return;
            }
        }
        self.yt_busy = true;
        self.yt_note = "Searching...".into();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Yt(youtube::search_or_resolve(&q, 24)));
            ctx.request_repaint();
        });
    }

    // ───────────────────────── per-frame logic ─────────────────────────

    fn tick(&mut self, ctx: &egui::Context) {
        if self.view_dirty {
            self.rebuild_view();
        }
        if let Some((t, at)) = self.seek_ui {
            let real = self.with_player(|p| p.pos()).unwrap_or(0.0);
            if !self.seeking && ((real - t).abs() < 1.0 || at.elapsed() > Duration::from_secs(2)) {
                self.seek_ui = None;
            } else if self.seeking && at.elapsed() > Duration::from_secs(40) {
                self.seeking = false;
                self.seek_ui = None;
                self.with_player(|pl| pl.resume());
            }
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        self.poll_integrations(ctx);
        // End-of-track auto-advance is handled exclusively by the background thread
        // so it still runs when the window is on another workspace.
        let playing = self.has_audio && !self.paused;
        self.wake_playing.store(playing || self.loading.is_some() || self.seeking, Ordering::Relaxed);
        if playing {
            if self.cfg.theme.show_viz || self.cfg.theme.beat_ui || self.fs_viz || self.cfg.winamp || self.ipc.as_ref().map(|i| i.has_bar_subscribers()).unwrap_or(false) {
                if let Some((snap, sr)) = self.with_player(|p| p.snapshot()) {
                    self.analyzer.update(&snap, sr);
                    viz2::feed(&snap, self.fx.beat, col(self.fx.second));
                }
            }
            ctx.request_repaint_after(Duration::from_millis(33));
        } else {
            self.analyzer.decay();
            viz2::decay();
            if self.analyzer.bars.iter().any(|&b| b > 0.01) {
                ctx.request_repaint_after(Duration::from_millis(33));
            }
        }
        // visual effects: smoothed accent, beat pulse, backdrop cross-fade, tab transition
        {
            let dt = ctx.input(|i| i.stable_dt);
            let pal = self.current.as_ref().and_then(|t| self.thumbs.palette(t));
            if let Some(t) = &self.current {
                let key = t.thumb_key();
                let blur = self.thumbs.blur(t);
                self.fx.set_backdrop(&key, blur);
            }
            if self.tab != self.last_tab {
                self.last_tab = self.tab;
                self.fx.tab_changed();
            }
            let target = self.accent_target();
            if self.fx.update(dt, target, pal, &self.analyzer.bars, playing) {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
        }
        self.tick_integrations2();
        if let Some((t, at)) = self.pending_seek {
            if at.elapsed() >= Duration::from_millis(260) {
                self.pending_seek = None;
                self.seek_to(t);
            } else {
                ctx.request_repaint_after(Duration::from_millis(60));
            }
        }
        let was = self.buffering;
        self.buffering = self.with_player(|p| p.buffering()).unwrap_or(false);
        if self.buffering || was {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self.cfg.cache_cap_mb > 0 && self.last_cache_check.elapsed() > Duration::from_secs(60) {
            self.last_cache_check = Instant::now();
            let (cap, protect) = (self.cfg.cache_cap_mb, self.current.as_ref().and_then(|t| t.yt_id().map(|s| s.to_string())).into_iter().collect::<Vec<_>>());
            std::thread::spawn(move || youtube::enforce_cache_cap(cap, &protect));
        }
        // keep the engine thread's queue snapshot fresh no matter which code edited the queue
        if self.loading.is_none() && !self.seeking {
            let sig = self.queue_sig();
            if sig != self.q_sig {
                self.q_sig = sig;
                self.queue_changed();
            }
        }
        if self.loading.is_some() || !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        self.toasts.retain(|(_, t)| t.elapsed() < Duration::from_secs(6));
        if self.dirty && self.last_save.elapsed() > Duration::from_secs(15) {
            self.save();
        }
        // Sleep timer: pause when deadline is reached.
        if let Some(deadline) = self.sleep_until {
            if Instant::now() >= deadline {
                self.sleep_until = None;
                self.cfg.sleep_mins = 0;
                if self.has_audio && !self.paused {
                    self.toggle_play();
                    self.toast("Sleep timer — paused");
                }
                if self.sleep_fading {
                    self.sleep_fading = false;
                    self.with_player(|p| p.dsp().fade_master(1.0, 0.0)); // restore volume for the next listen
                }
            } else {
                let left = deadline.saturating_duration_since(Instant::now());
                if self.cfg.sleep_fade && !self.sleep_fading && left <= Duration::from_secs(30) {
                    self.sleep_fading = true;
                    self.with_player(|p| p.dsp().fade_master(0.0, left.as_secs_f32()));
                }
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::K)) {
            self.open_palette();
            return;
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let k = |key: Key| ctx.input(|i| i.key_pressed(key));
        if k(Key::Space) {
            self.toggle_play();
        }
        if k(Key::N) {
            self.advance(false);
        }
        if k(Key::P) {
            self.prev();
        }
        if k(Key::ArrowRight) {
            self.seek_rel(5.0);
        }
        if k(Key::ArrowLeft) {
            self.seek_rel(-5.0);
        }
        if k(Key::ArrowUp) {
            self.set_volume(self.cfg.volume + 0.05);
        }
        if k(Key::ArrowDown) {
            self.set_volume(self.cfg.volume - 0.05);
        }
        if k(Key::S) {
            self.cfg.shuffle = !self.cfg.shuffle;
            self.dirty = true;
            self.sync_auto(self.has_audio && !self.paused);
        }
        if k(Key::R) {
            self.cfg.repeat = self.cfg.repeat.next();
            self.dirty = true;
            self.sync_auto(self.has_audio && !self.paused);
        }
        if k(Key::Z) {
            self.cfg.theme.show_viz = !self.cfg.theme.show_viz;
            self.dirty = true;
        }
        if k(Key::F) {
            let on = !self.fs_viz;
            self.set_fullscreen_viz(ctx, on);
        }
        if k(Key::C) && !self.fs_viz {
            self.cycle_viz(1);
        }
        if k(Key::V) {
            self.cfg.show_np = !self.cfg.show_np;
            self.dirty = true;
        }
        if k(Key::B) {
            self.cfg.mini_nav = !self.cfg.mini_nav;
            self.dirty = true;
        }
        if k(Key::L) {
            let next = self.cfg.look().next();
            self.set_look(next);
        }
        if k(Key::Slash) {
            self.focus_search = true;
            if !matches!(self.tab, Tab::Library | Tab::YouTube) {
                self.tab = Tab::Library;
            }
        }
        for (key, tab) in [
            (Key::Num1, Tab::Library),
            (Key::Num2, Tab::Albums),
            (Key::Num3, Tab::Artists),
            (Key::Num4, Tab::YouTube),
            (Key::Num5, Tab::Playlists),
            (Key::Num6, Tab::Queue),
            (Key::Num7, Tab::Sound),
            (Key::Num8, Tab::Settings),
        ] {
            if k(key) {
                self.tab = tab;
            }
        }
    }

    // ───────────────────────── panels ─────────────────────────

    fn ui_sidebar(&mut self, ui: &mut egui::Ui) {
        let th = self.cfg.theme.clone();
        let acc = col(self.accent_rgb());
        let cards = self.cfg.cards;
        let mini = self.cfg.mini_nav;
        let inner = Margin { left: if mini { 8 } else { 18 }, right: if cards { if mini { 8 } else { 12 } } else { 0 }, top: 14, bottom: 14 };
        let bk = self.boot_k(0.95);
        let frame = self.panel_frame(self.glass(th.surface), inner, [2, 1, 2, 2], bk);
        let width = if mini { 70.0 } else { 212.0 };
        let resp = egui::Panel::left("nav").exact_size(width + self.gap_px(3)).resizable(false).show_separator_line(!cards).frame(frame).show(ui, |ui| {
            ui.set_opacity(bk);
            // gradient hairline down the panel's right edge (the boxed layout has a border instead)
            if !cards {
                let r = ui.max_rect().expand2(vec2(0.0, 14.0));
                let p = ui.painter().with_clip_rect(r.expand2(vec2(2.0, 0.0)));
                ui::grad_rect(&p, egui::Rect::from_min_size(egui::pos2(r.right() - 1.0, r.top()), vec2(1.0, r.height())), ui::with_alpha(acc, 0.55), ui::with_alpha(col(th.border), 0.25));
            }
            ui::logo(ui, &th, acc, mini);
            ui.add_space(10.0);
            if !mini {
                ui::section(ui, &th, acc, "BROWSE");
                ui.add_space(4.0);
            }
            let items = [
                (Tab::Library, "Library", "LIB"),
                (Tab::Albums, "Albums", "ALB"),
                (Tab::Artists, "Artists", "ART"),
                (Tab::YouTube, "YouTube", "YT"),
                (Tab::Playlists, "Playlists", "LIST"),
                (Tab::Queue, "Queue", "QUE"),
                (Tab::Sound, "Sound", "SND"),
                (Tab::Settings, "Settings", "SET"),
            ];
            ui.spacing_mut().item_spacing.y = 2.0;
            if th.tui || mini {
                self.tui_nav(ui, &th, acc, &items, mini);
            } else {
                for (n, (t, name, _)) in items.iter().enumerate() {
                    let sel = self.tab == *t;
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                    let p = ui.painter();
                    let hv = ui.ctx().animate_bool_with_time(resp.id.with("navt"), resp.hovered(), 0.12);
                    let sa = ui.ctx().animate_bool_with_time(resp.id.with("navs"), sel, if th.motion { 0.18 } else { 0.0 });
                    if sa > 0.0 {
                        ui::grad_h(p, rect, ui::with_alpha(acc, 0.27 * sa), ui::with_alpha(acc, 0.0));
                        ui::grad_h(p, egui::Rect::from_min_size(rect.min, vec2(14.0, rect.height())), ui::with_alpha(acc, 0.30 * sa), ui::with_alpha(acc, 0.0));
                        p.rect_filled(egui::Rect::from_center_size(rect.left_center() + vec2(1.5, 0.0), vec2(4.0, rect.height() * sa)), CornerRadius::ZERO, acc);
                    }
                    if hv > 0.0 && !sel {
                        ui::grad_h(p, rect, ui::with_alpha(col(th.surface2), 0.9 * hv), ui::with_alpha(col(th.surface2), 0.0));
                    }
                    let ink = if sel { col(th.text) } else { col(theme::mix(theme::mix(th.muted, th.bg, 0.2), th.text, hv * 0.8)) };
                    let num = if sel { acc } else { ui::with_alpha(col(th.muted), 0.55 + 0.3 * hv) };
                    // the index doubles as the 1-8 keyboard shortcut
                    p.text(rect.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, format!("{:02}", n + 1), FontId::monospace(10.5 * th.font_scale), num);
                    p.text(rect.left_center() + vec2(42.0 + 3.0 * hv, 0.0), Align2::LEFT_CENTER, *name, FontId::proportional(if sel { 15.5 } else { 15.0 } * th.font_scale), ink);
                    if resp.clicked() {
                        self.tab = *t;
                    }
                }
            }
            ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                ui.add_space(4.0);
                // collapse / expand the sidebar (also the B key)
                {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let hv = ui.ctx().animate_bool_with_time(resp.id.with("mini"), resp.hovered(), 0.12);
                    let ink = col(theme::mix(th.muted, ui::rgb_of(acc), hv));
                    let (at, anchor) = if mini { (r.center(), Align2::CENTER_CENTER) } else { (r.left_center() + vec2(2.0, 0.0), Align2::LEFT_CENTER) };
                    ui.painter().text(at, anchor, if mini { ">>" } else { "<<  collapse  (B)" }, FontId::monospace(10.5 * th.font_scale), ink);
                    if resp.clicked() {
                        self.cfg.mini_nav = !self.cfg.mini_nav;
                        self.dirty = true;
                    }
                }
                if !mini {
                    // one hint per line: keycap + label, never wraps mid-phrase
                    for (k, what) in [("V", "side panel"), ("F", "fullscreen"), ("Z", "visualizer"), ("Ctrl+K", "palette")] {
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
                        ui::keycap(ui.painter(), &th, r.left_center(), k);
                        ui.painter().text(r.left_center() + vec2(60.0, 0.0), Align2::LEFT_CENTER, what, FontId::proportional(11.0 * th.font_scale), col(th.muted));
                    }
                }
                ui.add_space(6.0);
                let checks = [(self.ffmpeg_ok, "ffmpeg"), (self.yt_ok, "yt-dlp"), (youtube::js_runtime().is_some(), "js runtime")];
                // bottom-up: the last one added ends up on top, so go through them backwards
                for (ok, name) in checks.into_iter().rev() {
                    let c = if ok { Color32::from_rgb(163, 190, 140) } else { Color32::from_rgb(191, 97, 106) };
                    if mini {
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
                        let sq = egui::Rect::from_center_size(r.center(), vec2(8.0, 8.0));
                        if ok {
                            ui.painter().rect_filled(sq.expand(2.5), CornerRadius::ZERO, ui::with_alpha(c, 0.18));
                        }
                        ui.painter().rect_filled(sq.shrink(1.0), CornerRadius::ZERO, c);
                        resp.on_hover_text(name);
                    } else {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                            if ok {
                                ui.painter().rect_filled(r.expand(2.5), CornerRadius::ZERO, ui::with_alpha(c, 0.18));
                            }
                            ui.painter().rect_filled(r.shrink(1.0), CornerRadius::ZERO, c);
                            ui.label(RichText::new(name).font(FontId::monospace(10.5 * th.font_scale)).color(col(th.muted)));
                        });
                    }
                }
            });
        });
        self.note_card(if mini { "MENU" } else { "SIDEBAR" }, resp.response.rect, [2, 1, 2, 2]);
    }


    fn ui_bottom(&mut self, ui: &mut egui::Ui) {
        let th = self.cfg.theme.clone();
        let acc = col(self.accent_rgb());
        let cards = self.cfg.cards;
        let bk = self.boot_k(1.15);
        let frame = self.panel_frame(self.glass(th.surface), Margin::symmetric(20, 10), [1, 1, 1, 2], bk);
        let resp = egui::Panel::bottom("player").resizable(false).show_separator_line(!cards).frame(frame).show(ui, |ui| {
            ui.set_opacity(bk);
            let cur = self.current.clone();
            let playing = (self.has_audio && !self.paused) || self.loading.is_some();
            let pos = self.display_pos();
            let dur = cur.as_ref().map(|t| t.duration).unwrap_or(0.0);
            if !cards {
                let r = ui.max_rect().expand2(vec2(20.0, 10.0));
                let p = ui.painter().with_clip_rect(r);
                ui::grad_h(&p, egui::Rect::from_min_size(r.min, vec2(r.width(), 2.0)), ui::with_alpha(acc, 0.9), ui::with_alpha(acc, 0.0));
            }
            ui.set_min_height(60.0);
            ui.horizontal(|ui| {
                // left: art + title
                let total_w = ui.available_width();
                let left_w = (total_w * 0.26).clamp(150.0, 270.0);
                let right_w = (total_w * 0.17).clamp(100.0, 150.0);
                ui.allocate_ui_with_layout(vec2(left_w, 60.0), Layout::left_to_right(Align::Center), |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
                    let tex = cur.as_ref().and_then(|t| self.thumbs.get(t));
                    draw_art(ui.painter(), &th, rect, tex.as_ref(), cur.as_ref());
                    if playing {
                        ui::ticks(ui.painter(), rect.expand(2.5), 6.0, Stroke::new(1.0, acc));
                    }
                    ui.vertical(|ui| {
                        ui.set_width((left_w - 72.0).max(70.0));
                        ui.add_space(8.0);
                        match &cur {
                            Some(t) => {
                                ui.add(egui::Label::new(RichText::new(&t.title).size(16.0 * th.font_scale).color(col(th.text))).truncate());
                                let sub = if self.loading.is_some() { "connecting...".to_string() } else if t.is_yt() { format!("{}  -  YouTube", t.artist) } else { t.artist.clone() };
                                ui.add(egui::Label::new(RichText::new(sub).small().color(col(th.muted))).truncate());
                            }
                            None => {
                                ui.label(RichText::new("Nothing playing").color(col(th.muted)));
                            }
                        }
                    });
                });

                let mid_w = (ui.available_width() - right_w - 12.0).max(250.0);
                ui.allocate_ui_with_layout(vec2(mid_w, 60.0), Layout::top_down(Align::Center), |ui| {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add_space(((mid_w - 250.0) / 2.0).max(0.0));
                        let toggle = |ui: &mut egui::Ui, text: &str, on: bool| -> bool {
                            let c = if on { acc } else { ui::with_alpha(col(th.muted), 0.7) };
                            let r = ui
                                .add(egui::Label::new(RichText::new(text).size(11.0 * th.font_scale).color(c)).sense(Sense::click()))
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if on {
                                let u = egui::Rect::from_min_size(egui::pos2(r.rect.left(), r.rect.bottom() + 1.0), vec2(r.rect.width(), 2.0));
                                ui.painter().rect_filled(u.expand2(vec2(0.0, 2.0)), CornerRadius::ZERO, ui::with_alpha(acc, 0.15));
                                ui.painter().rect_filled(u, CornerRadius::ZERO, acc);
                            }
                            r.clicked()
                        };
                        if toggle(ui, "shuffle", self.cfg.shuffle) {
                            self.cfg.shuffle = !self.cfg.shuffle;
                            self.dirty = true;
                        }
                        ui.add_space(6.0);
                        if icon_btn(ui, &th, acc, Icon::Prev, 30.0, false).clicked() {
                            self.prev();
                        }
                        let icon = if playing { Icon::Pause } else { Icon::Play };
                        if icon_btn(ui, &th, acc, icon, 44.0, true).clicked() {
                            self.toggle_play();
                        }
                        if icon_btn(ui, &th, acc, Icon::Next, 30.0, false).clicked() {
                            self.advance(false);
                        }
                        ui.add_space(6.0);
                        let rep = self.cfg.repeat;
                        let label = match rep {
                            Repeat::Off => "repeat",
                            Repeat::All => "repeat all",
                            Repeat::One => "repeat one",
                        };
                        if toggle(ui, label, rep != Repeat::Off) {
                            self.cfg.repeat = rep.next();
                            self.dirty = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        let mono = FontId::monospace(12.0 * th.font_scale);
                        if self.buffering || self.seeking {
                            ui.label(RichText::new("buffering").size(10.5 * th.font_scale).color(acc));
                        }
                        ui.label(RichText::new(fmt_time(pos)).font(mono.clone()).color(col(th.muted)));
                        let w = (ui.available_width() - 56.0).max(80.0);
                        let frac = if dur > 0.0 { pos / dur } else { 0.0 };
                        if let Some(f) = bar(ui, &th, acc, frac, vec2(w, 14.0), false) {
                            if dur > 0.0 {
                                self.seek_to(f * dur);
                            }
                        }
                        ui.label(RichText::new(fmt_time(dur)).font(mono).color(col(th.muted)));
                    });
                });

                ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), Layout::right_to_left(Align::Center), |ui| {
                    if let Some(v) = bar(ui, &th, acc, self.cfg.volume, vec2((right_w - 48.0).clamp(44.0, 100.0), 14.0), true) {
                        self.set_volume(v);
                    }
                    ui.label(RichText::new("VOL").font(FontId::monospace(9.5 * th.font_scale)).color(col(th.muted)));
                    if let Some(lbl) = self.sleep_remaining_label() {
                        ui.add_space(10.0);
                        let r = ui.add(
                            egui::Label::new(RichText::new(lbl).small().color(acc))
                                .sense(Sense::click()),
                        );
                        if r.on_hover_text("Click to cancel sleep timer").clicked() {
                            self.set_sleep_timer(0);
                        }
                    }
                });
            });
        });
        self.note_card("PLAYER", resp.response.rect, [1, 1, 1, 2]);
    }

    // ───────────────────────── tabs ─────────────────────────

    fn header(&mut self, ui: &mut egui::Ui, title: &str, sub: &str) {
        let acc = col(self.accent_rgb());
        let th = &self.cfg.theme;
        if th.wa {
            // classic player: a small LED-style heading line instead of a big page title
            ui.label(RichText::new(title.to_uppercase()).font(FontId::monospace(13.0 * th.font_scale)).color(acc));
            if !sub.is_empty() {
                ui.label(RichText::new(sub).font(FontId::monospace(10.5 * th.font_scale)).color(col(th.muted)));
            }
            ui.add_space(6.0);
            return;
        }
        ui.label(RichText::new(title).size(28.0 * th.font_scale));
        ui.add_space(4.0);
        // accent slab + hairline that fades across the page
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
        let p = ui.painter();
        ui::grad_h(p, egui::Rect::from_min_size(egui::pos2(r.left() + 44.0, r.top() + 1.0), vec2((r.width() - 44.0).max(0.0), 1.0)), ui::with_alpha(col(th.border), 0.9), ui::with_alpha(col(th.border), 0.0));
        p.rect_filled(egui::Rect::from_min_size(r.min - vec2(0.0, 1.0), vec2(44.0, 6.0)), CornerRadius::ZERO, ui::with_alpha(acc, 0.14));
        p.rect_filled(egui::Rect::from_min_size(r.min, vec2(44.0, 3.0)), CornerRadius::ZERO, acc);
        ui.add_space(6.0);
        if !sub.is_empty() {
            ui.label(RichText::new(sub).font(FontId::monospace(11.5 * th.font_scale)).color(col(th.muted)));
        }
        ui.add_space(6.0);
    }


    fn ui_library(&mut self, ui: &mut egui::Ui) {
        let th = self.cfg.theme.clone();
        let playing = self.has_audio && !self.paused;
        let acc = col(self.accent_rgb());
        let sub = if self.scanning {
            let tot = self.scan_prog.total.load(Ordering::Relaxed);
            let done = self.scan_prog.done.load(Ordering::Relaxed);
            format!("{} tracks  -  scanning {done}/{tot}", self.view.len())
        } else {
            format!("{} tracks", self.view.len())
        };
        self.header(ui, "Library", &sub);
        if self.scanning {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }

        ui.horizontal_wrapped(|ui| {
            let te = egui::TextEdit::singleline(&mut self.filter)
                .hint_text("search  ( / )")
                .desired_width(320.0);
            let r = ui.add(te);
            if self.focus_search {
                r.request_focus();
                self.focus_search = false;
            }
            if r.changed() {
                self.view_dirty = true;
            }
            let before = self.cfg.sort;
            egui::ComboBox::from_id_salt("sort")
                .selected_text(match self.cfg.sort {
                    Sort::Artist => "Sort: Artist",
                    Sort::Title => "Sort: Title",
                    Sort::Album => "Sort: Album",
                    Sort::Duration => "Sort: Length",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.cfg.sort, Sort::Artist, "Artist");
                    ui.selectable_value(&mut self.cfg.sort, Sort::Title, "Title");
                    ui.selectable_value(&mut self.cfg.sort, Sort::Album, "Album");
                    ui.selectable_value(&mut self.cfg.sort, Sort::Duration, "Length");
                });
            if before != self.cfg.sort {
                self.view_dirty = true;
                self.dirty = true;
            }
            if ui.button("Play all").clicked() && !self.view.is_empty() {
                let tracks: Vec<Track> = self.view.iter().map(|&i| self.library[i].clone()).collect();
                self.cfg.shuffle = false;
                self.play_list(tracks, 0);
            }
            if ui.button("Shuffle all").clicked() && !self.view.is_empty() {
                let tracks: Vec<Track> = self.view.iter().map(|&i| self.library[i].clone()).collect();
                let start = (self.rand() % tracks.len() as u64) as usize;
                self.cfg.shuffle = true;
                self.play_list(tracks, start);
            }
            if ui.button("Rescan").clicked() {
                self.start_scan();
            }
        });
        ui.add_space(4.0);

        if self.library.is_empty() && self.scanning {
            ui.add_space(8.0);
            let tot = self.scan_prog.total.load(Ordering::Relaxed).max(1) as f32;
            let f = self.scan_prog.done.load(Ordering::Relaxed) as f32 / tot;
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::ZERO, ui::with_alpha(col(th.muted), 0.2));
            ui.painter().rect_filled(egui::Rect::from_min_size(r.min, vec2(r.width() * f, 3.0)), CornerRadius::ZERO, acc);
            ui.add_space(10.0);
            for i in 0..9 {
                ui::skeleton(ui, &th, self.fx.time + i as f32 * 0.12, vec2(ui.available_width(), 40.0));
                ui.add_space(16.0);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(33));
            return;
        }
        if self.library.is_empty() && !self.scanning {
            ui.add_space(36.0);
            ui.label(RichText::new("Your library is empty").size(20.0 * th.font_scale));
            ui.add_space(6.0);
            ui.label(RichText::new("Add a music folder in Settings, or stream from YouTube.").color(col(th.muted)));
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if ui.button("Open Settings").clicked() {
                    self.tab = Tab::Settings;
                }
                if ui.button("Search YouTube").clicked() {
                    self.tab = Tab::YouTube;
                }
            });
            return;
        }
        if self.view.is_empty() && !self.filter.is_empty() {
            ui.add_space(28.0);
            ui.label(RichText::new("No matches").size(18.0 * th.font_scale).color(col(th.muted)));
            ui.label(RichText::new(format!("Nothing matched “{}”", self.filter)).color(col(th.muted)));
            if ui.button("Clear filter").clicked() {
                self.filter.clear();
                self.view_dirty = true;
            }
            return;
        }

        let pls: Vec<String> = self.cfg.playlists.iter().map(|p| p.name.clone()).collect();
        let cur = self.current.clone();
        let mut pending: Option<(RowAct, usize)> = None;
        // sticky group header: shows which artist / album / letter the top row belongs to
        let label = self.group_label(self.lib_first.min(self.view.len().saturating_sub(1)));
        if !label.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
            let p = ui.painter();
            ui::grad_h(p, r, ui::with_alpha(col(th.surface2), 0.9), ui::with_alpha(col(th.surface2), 0.0));
            p.rect_filled(egui::Rect::from_min_size(r.min, vec2(3.0, r.height())), CornerRadius::ZERO, acc);
            ui::spaced(p, r.left_center() + vec2(14.0, 0.0), true, &label.to_uppercase(), FontId::monospace(11.0 * th.font_scale), col(th.text), 1.5);
        }
        let scroll_out = egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 56.0, self.view.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in range {
                let t = &self.library[self.view[row]];
                let is_cur = cur.as_ref().map(|c| c.same(t)).unwrap_or(false);
                if let Some(a) = track_row(ui, &th, acc, &mut self.thumbs, t, is_cur, playing, &pls, RowMode::Library, Some(row + 1)) {
                    pending = Some((a, row));
                }
            }
        });
        self.lib_first = (scroll_out.state.clamped_offset().y / 56.0).max(0.0) as usize;
        if let Some((act, row)) = pending {
            let t = self.library[self.view[row]].clone();
            if !self.common_act(&act, &t) {
                if let RowAct::Play = act {
                    let tracks: Vec<Track> = self.view.iter().map(|&i| self.library[i].clone()).collect();
                    self.play_list(tracks, row);
                }
            }
        }
    }

    fn ui_youtube(&mut self, ui: &mut egui::Ui) {
        let th = self.cfg.theme.clone();
        let playing = self.has_audio && !self.paused;
        let acc = col(self.accent_rgb());

        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.yt_query)
                    .hint_text("search YouTube or paste a link")
                    .desired_width(420.0),
            );
            if self.focus_search {
                r.request_focus();
                self.focus_search = false;
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if (ui.add_enabled(!self.yt_busy, egui::Button::new("Search")).clicked() || enter) && !self.yt_busy {
                self.yt_search();
            }
            if self.yt_busy {
                ui::loading(ui, acc);
            }
            if !self.yt_results.is_empty() {
                ui.add_space(12.0);
                if ui.button("Play all").clicked() {
                    let v = self.yt_results.clone();
                    self.play_list(v, 0);
                }
                if ui.button("Queue all").clicked() {
                    let v = self.yt_results.clone();
                    let n = v.len();
                    self.cfg.queue.extend(v);
                    self.dirty = true;
                    self.toast(format!("Queued {n} tracks"));
                }
            }
        });
        if !self.yt_ok {
            ui.label(RichText::new("yt-dlp not found:  sudo pacman -S yt-dlp").color(acc));
        } else if !self.ffmpeg_ok {
            ui.label(RichText::new("ffmpeg not found - tracks will download first:  sudo pacman -S ffmpeg").color(acc));
        }
        if !self.yt_note.is_empty() {
            ui.label(RichText::new(&self.yt_note).small().color(col(th.muted)));
        }
        ui.add_space(8.0);

        let pls: Vec<String> = self.cfg.playlists.iter().map(|p| p.name.clone()).collect();
        let cur = self.current.clone();
        let mut pending: Option<(RowAct, usize)> = None;
        let n = self.yt_results.len();
        if n == 0 && !self.yt_busy {
            ui.add_space(40.0);
            ui.label(RichText::new("Search for anything.").size(18.0).color(col(th.muted)));
        }
        if self.yt_busy && self.yt_results.is_empty() {
            // skeleton rows while the search is running
            ui.add_space(10.0);
            for i in 0..8 {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
                let p = ui.painter();
                ui::skeleton_at(p, &self.cfg.theme, self.fx.time + i as f32 * 0.1, egui::Rect::from_min_size(r.min + vec2(0.0, 4.0), vec2(40.0, 40.0)));
                ui::skeleton_at(p, &self.cfg.theme, self.fx.time + i as f32 * 0.1, egui::Rect::from_min_size(r.min + vec2(54.0, 8.0), vec2(r.width() * 0.5 * (0.6 + 0.4 * ((i * 7 % 5) as f32 / 4.0)), 12.0)));
                ui::skeleton_at(p, &self.cfg.theme, self.fx.time + i as f32 * 0.1, egui::Rect::from_min_size(r.min + vec2(54.0, 28.0), vec2(r.width() * 0.25, 10.0)));
            }
            ui.ctx().request_repaint_after(Duration::from_millis(33));
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 88.0, n, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in range {
                let t = &self.yt_results[i];
                let is_cur = cur.as_ref().map(|c| c.same(t)).unwrap_or(false);
                if let Some(a) = yt_row(ui, &th, acc, &mut self.thumbs, t, is_cur, playing, &pls) {
                    pending = Some((a, i));
                }
            }
        });
        if let Some((act, i)) = pending {
            let t = self.yt_results[i].clone();
            if !self.common_act(&act, &t) {
                if let RowAct::Play = act {
                    // Like YouTube Music: play this song and let related songs follow (autoplay),
                    // instead of queueing the other search results.
                    self.play_list(vec![t], 0);
                }
            }
        }
    }

    fn ui_playlists(&mut self, ui: &mut egui::Ui) {
        let th = self.cfg.theme.clone();
        let playing = self.has_audio && !self.paused;
        let acc = col(self.accent_rgb());
        self.header(ui, "Playlists", "Local files and YouTube tracks, mixed freely.");
        if self.pl_sel >= self.cfg.playlists.len() {
            self.pl_sel = 0;
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.pl_name_input).hint_text("new playlist name").desired_width(200.0));
            if ui.button("Create").clicked() && !self.pl_name_input.trim().is_empty() {
                self.cfg.playlists.push(Playlist { name: self.pl_name_input.trim().to_string(), tracks: vec![] });
                self.pl_sel = self.cfg.playlists.len() - 1;
                self.pl_name_input.clear();
                self.dirty = true;
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for i in 0..self.cfg.playlists.len() {
                let label = format!("{}  ({})", self.cfg.playlists[i].name, self.cfg.playlists[i].tracks.len());
                if ui.add(egui::Button::new(RichText::new(label)).selected(self.pl_sel == i)).clicked() {
                    self.pl_sel = i;
                }
            }
        });
        ui.add_space(6.0);
        let Some(pl) = self.cfg.playlists.get(self.pl_sel).cloned() else { return };
        ui.horizontal(|ui| {
            if ui.button("Play").clicked() && !pl.tracks.is_empty() {
                self.cfg.shuffle = false;
                self.play_list(pl.tracks.clone(), 0);
            }
            if ui.button("Shuffle").clicked() && !pl.tracks.is_empty() {
                let s = (self.rand() % pl.tracks.len() as u64) as usize;
                self.cfg.shuffle = true;
                self.play_list(pl.tracks.clone(), s);
            }
            if ui.button("Queue all").clicked() {
                self.cfg.queue.extend(pl.tracks.clone());
                self.dirty = true;
                self.toast("Playlist queued");
            }
            if self.cfg.playlists.len() > 1 && ui.button("Delete playlist").clicked() {
                self.cfg.playlists.remove(self.pl_sel);
                self.pl_sel = 0;
                self.dirty = true;
            }
        });
        ui.add_space(6.0);
        if pl.tracks.is_empty() {
            ui.label(RichText::new("Empty. Right-click any track (or use SAVE on a YouTube card) to add it here.").color(col(th.muted)));
            return;
        }
        let names: Vec<String> = self.cfg.playlists.iter().map(|p| p.name.clone()).collect();
        let cur = self.current.clone();
        let mut pending: Option<(RowAct, usize)> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 56.0, pl.tracks.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in range {
                let t = &pl.tracks[row];
                let is_cur = cur.as_ref().map(|c| c.same(t)).unwrap_or(false);
                if let Some(a) = track_row(ui, &th, acc, &mut self.thumbs, t, is_cur, playing, &names, RowMode::Playlist, Some(row + 1)) {
                    pending = Some((a, row));
                }
            }
        });
        if let Some((act, row)) = pending {
            let t = pl.tracks[row].clone();
            if !self.common_act(&act, &t) {
                match act {
                    RowAct::Play => self.play_list(pl.tracks.clone(), row),
                    RowAct::Remove => {
                        self.cfg.playlists[self.pl_sel].tracks.remove(row);
                        self.dirty = true;
                    }
                    _ => {}
                }
            }
        }
    }

    fn ui_queue(&mut self, ui: &mut egui::Ui) {
        let th = self.cfg.theme.clone();
        let playing = self.has_audio && !self.paused;
        let acc = col(self.accent_rgb());
        let total = self.cfg.queue.len();
        // Only "now playing + up next" is shown (like YouTube Music); earlier tracks stay hidden for Prev.
        let base = self.cfg.queue_idx.unwrap_or(0).min(total.saturating_sub(1));
        let n = total - base.min(total);
        self.header(ui, "Queue", &format!("{} up next", n.saturating_sub(1)));
        ui.horizontal_wrapped(|ui| {
            let on = self.cfg.autoplay;
            if ui.add(egui::Button::new(if on { "Autoplay: on" } else { "Autoplay: off" }).selected(on)).clicked() {
                self.cfg.autoplay = !on;
                self.dirty = true;
                if !on {
                    self.maybe_radio();
                }
            }
            if ui.button("Clear").clicked() {
                self.cfg.queue.clear();
                self.cfg.queue_idx = None;
                self.history.clear();
                self.dirty = true;
            }
            if ui.button("Shuffle up next").clicked() && n > 2 {
                for i in ((base + 2)..total).rev() {
                    let j = base + 1 + (self.rand() % (i as u64 - base as u64)) as usize;
                    self.cfg.queue.swap(i, j);
                }
                self.dirty = true;
            }
            if ui.button("Save as playlist").clicked() && total > 0 {
                let name = format!("Queue {}", self.cfg.playlists.len() + 1);
                self.cfg.playlists.push(Playlist { name: name.clone(), tracks: self.cfg.queue[base..].to_vec() });
                self.dirty = true;
                self.toast(format!("Saved as {name}"));
            }
            if self.radio_busy {
                ui::loading(ui, acc);
            }
        });
        ui.add_space(6.0);
        if total == 0 {
            ui.add_space(20.0);
            ui.label(RichText::new("Queue is empty").size(18.0 * th.font_scale).color(col(th.muted)));
            ui.add_space(4.0);
            ui.label(RichText::new("Play something from Library or YouTube — related tracks can follow with Autoplay.").color(col(th.muted)));
            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Library").clicked() {
                    self.tab = Tab::Library;
                }
                if ui.button("YouTube").clicked() {
                    self.tab = Tab::YouTube;
                }
            });
            return;
        }
        let names: Vec<String> = self.cfg.playlists.iter().map(|p| p.name.clone()).collect();
        let cur_idx = self.cfg.queue_idx;
        let mut pending: Option<(RowAct, usize)> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 56.0, n, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for r in range {
                let row = base + r;
                let t = &self.cfg.queue[row];
                if let Some(a) = track_row(ui, &th, acc, &mut self.thumbs, t, cur_idx == Some(row), playing, &names, RowMode::Queue, Some(r)) {
                    pending = Some((a, row));
                }
            }
        });
        if let Some((act, row)) = pending {
            let t = self.cfg.queue[row].clone();
            if !self.common_act(&act, &t) {
                match act {
                    RowAct::Play => self.start_index(row),
                    RowAct::Remove => {
                        self.cfg.queue.remove(row);
                        if let Some(c) = self.cfg.queue_idx {
                            if row < c {
                                self.cfg.queue_idx = Some(c - 1);
                            } else if row == c {
                                self.cfg.queue_idx = None;
                            }
                        }
                        self.dirty = true;
                    }
                    RowAct::MoveUp if row > base + 1 => {
                        self.cfg.queue.swap(row, row - 1);
                        self.dirty = true;
                    }
                    RowAct::MoveDown if row > base && row + 1 < total => {
                        self.cfg.queue.swap(row, row + 1);
                        self.dirty = true;
                    }
                    _ => {}
                }
            }
        }
    }

    fn ui_settings(&mut self, ui: &mut egui::Ui) {
        let th0 = self.cfg.theme.clone();
        let acc_live = col(self.accent_rgb());
        self.header(ui, "Theme & Setup", "Everything is live. Break things, it's fine.");
        let before = self.cfg.theme.clone();
        let mut sleep_pick: Option<u32> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let th = &mut self.cfg.theme;

            ui::section(ui, &th0, acc_live, "PALETTE");
            // gallery sits on a slightly brighter surface; columns follow the available width so every theme is reachable
            Frame::new().fill(col(th0.surface)).inner_margin(Margin::same(14)).show(ui, |ui| {
                let cols = ((ui.available_width() + 12.0) / (settings2::CARD_W + 12.0)).floor().max(1.0) as usize;
                for row in PRESETS.chunks(cols) {
                    ui.horizontal(|ui| {
                        for p in row {
                            let c = settings2::CardColors::from_preset(p, th0.accent);
                            ui.vertical(|ui| {
                                if settings2::theme_card(ui, &c, th.preset == p.name, th0.accent, th0.motion).clicked() {
                                    th.set_preset(p);
                                }
                                ui.add_space(26.0);
                            });
                        }
                    });
                }
            });

            ui.add_space(22.0);
            ui::section(ui, &th0, acc_live, "ACCENT");
            ui.horizontal_wrapped(|ui| {
                for (name, c) in ACCENTS {
                    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
                    let sel = th.accent == *c;
                    ui.painter().rect_filled(rect, CornerRadius::ZERO, col(*c));
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::ZERO,
                        Stroke::new(if sel { 4.0 } else { 2.0 }, col(th0.border)),
                        StrokeKind::Inside,
                    );
                    if resp.on_hover_text(*name).clicked() {
                        th.accent = *c;
                    }
                }
                ui.label("custom");
                ui.color_edit_button_srgb(&mut th.accent);
            });
            ui.checkbox(&mut th.art_accent, "Accent follows the current artwork / thumbnail");

            ui.add_space(22.0);
            ui::section(ui, &th0, acc_live, "COLOURS");
            ui.horizontal_wrapped(|ui| {
                for (label, c) in [
                    ("background", &mut th.bg),
                    ("surface", &mut th.surface),
                    ("surface 2", &mut th.surface2),
                    ("text", &mut th.text),
                    ("muted", &mut th.muted),
                    ("border", &mut th.border),
                ] {
                    ui.color_edit_button_srgb(c);
                    ui.label(label);
                    ui.add_space(10.0);
                }
            });

            ui.add_space(22.0);
            ui::section(ui, &th0, acc_live, "SHAPE");
            egui::Grid::new("shape").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                ui.label("Border thickness");
                ui.add(egui::Slider::new(&mut th.border_w, 0.0..=6.0).step_by(0.5));
                ui.end_row();
                ui.label("Hard shadow offset");
                ui.add(egui::Slider::new(&mut th.shadow, 0.0..=14.0).step_by(1.0));
                ui.end_row();
                ui.label("Font scale");
                ui.add(egui::Slider::new(&mut th.font_scale, 0.8..=1.6).step_by(0.05));
                ui.end_row();
                ui.label("Visualizer style");
                ui.horizontal_wrapped(|ui| {
                    for (i, name) in viz2::STYLE_NAMES.iter().enumerate() {
                        ui.selectable_value(&mut th.viz_style, i as u8, *name);
                    }
                });
                ui.end_row();
            });
            ui.checkbox(&mut th.show_viz, "Show visualizer (key Z)");
            ui.checkbox(&mut th.mono_ui, "Monospace UI font");
            ui.horizontal(|ui| {
                if ui.button("Reset theme").clicked() {
                    *th = Theme::default();
                }
            });

            // appearance above, behaviour below
            ui::divider(ui, &th0, acc_live);
            ui::section(ui, &th0, acc_live, "SLEEP TIMER");
            ui.horizontal_wrapped(|ui| {
                for mins in [0u32, 15, 30, 45, 60, 90, 120] {
                    let label = if mins == 0 { "Off".to_string() } else { format!("{mins}m") };
                    let sel = self.cfg.sleep_mins == mins;
                    if ui.add(egui::Button::new(label).selected(sel)).clicked() {
                        sleep_pick = Some(mins);
                    }
                }
                if let Some(label) = self.sleep_remaining_label() {
                    ui.label(RichText::new(label).color(col(th0.accent)));
                }
            });

            ui.add_space(24.0);
            ui::section(ui, &th0, acc_live, "MUSIC FOLDERS");
            let mut remove = None;
            for (i, d) in self.cfg.dirs.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(d.display().to_string());
                    if ui.small_button("remove").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                self.cfg.dirs.remove(i);
                self.dirty = true;
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.dir_input).hint_text("/path/to/music").desired_width(360.0));
                if ui.button("Add").clicked() && !self.dir_input.trim().is_empty() {
                    let p = {
                        let d = self.dir_input.trim();
                        match (d.strip_prefix('~'), dirs::home_dir()) {
                            (Some(rest), Some(h)) => PathBuf::from(format!("{}{}", h.display(), rest)),
                            _ => PathBuf::from(d),
                        }
                    };
                    if p.is_dir() {
                        self.cfg.dirs.push(p);
                        self.dir_input.clear();
                        self.dirty = true;
                        self.start_scan();
                    } else {
                        self.toast("Not a folder");
                    }
                }
                if ui.button("Rescan").clicked() {
                    self.start_scan();
                }
            });

            ui.add_space(24.0);
            ui::section(ui, &th0, acc_live, "YOUTUBE");
            ui.label(if self.yt_ok { "yt-dlp: found" } else { "yt-dlp: NOT found  (sudo pacman -S yt-dlp)" });
            ui.label(if self.ffmpeg_ok { "ffmpeg: found (instant streaming)" } else { "ffmpeg: NOT found - tracks download first  (sudo pacman -S ffmpeg)" });
            let cdir = youtube::cache_dir();
            if self.cache_stats.map(|(at, _, _)| at.elapsed() > Duration::from_secs(2)).unwrap_or(true) {
                let count = std::fs::read_dir(&cdir).ok().map(|rd| rd.filter_map(|e| e.ok()).count()).unwrap_or(0);
                self.cache_stats = Some((Instant::now(), youtube::cache_size() as f64 / 1_048_576.0, count));
            }
            let (mb, cache_count) = self.cache_stats.map(|(_, mb, n)| (mb, n)).unwrap_or((0.0, 0));
            ui.horizontal(|ui| {
                ui.label(format!("Audio cache: {mb:.1} MB · {cache_count} files"));
                if ui.button("Clear cache").clicked() {
                    youtube::clear_cache_except(&[]);
                    self.cache_stats = None;
                    self.toast("Cache cleared");
                }
                if ui.small_button("Open folder").on_hover_text(cdir.display().to_string()).clicked() {
                    let _ = std::process::Command::new("xdg-open").arg(&cdir).spawn();
                }
            });
            ui.label(RichText::new(format!("{}", cdir.display())).size(11.0 * th0.font_scale).color(col(th0.muted)));
            if ui
                .checkbox(&mut self.cfg.auto_clear_cache, "Auto-clear cache after each song (keeps current + next)")
                .changed()
            {
                self.dirty = true;
            }
            self.ui_settings_more(ui);
            if !self.player_err.is_empty() {
                ui.colored_label(Color32::LIGHT_RED, &self.player_err);
            }
        });
        if before != self.cfg.theme {
            self.dirty = true;
        }
        if let Some(m) = sleep_pick {
            self.set_sleep_timer(m);
        }
    }

    fn ui_toasts(&mut self, ctx: &egui::Context) {
        if self.toasts.is_empty() {
            return;
        }
        let th = self.cfg.theme.clone();
        let acc = col(self.accent_rgb());
        egui::Area::new(egui::Id::unique("toasts"))
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -124.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                for (s, at) in self.toasts.iter().rev().take(4) {
                    // fades in over the first 180 ms
                    let k = ui::ease_out(at.elapsed().as_secs_f32() / 0.18);
                    let frame = Frame::new()
                        .fill(col(th.surface2))
                        .stroke(Stroke::new(1.0, ui::with_alpha(acc, 0.7)))
                        .inner_margin(Margin { left: 16, right: 14, top: 9, bottom: 9 });
                    ui.scope(|ui| {
                        ui.set_opacity(0.2 + 0.8 * k);
                        let r = frame.show(ui, |ui| {
                            ui.set_max_width(460.0); // long messages wrap instead of making a tall, narrow box
                            ui.label(RichText::new(if th.tui { format!("> {s}") } else { s.clone() }).font(FontId::monospace(12.5 * th.font_scale)).color(col(th.text)));
                        });
                        let b = r.response.rect;
                        if th.tui {
                            ui::glow_ring(ui.painter(), b, acc, th.glow_a() * 0.6 * k);
                        }
                        ui.painter().rect_filled(egui::Rect::from_min_size(b.min, vec2(3.0, b.height())), CornerRadius::ZERO, acc);
                        ui::grad_h(ui.painter(), egui::Rect::from_min_size(b.min, vec2(40.0, b.height())), ui::with_alpha(acc, 0.18), ui::with_alpha(acc, 0.0));
                    });
                    ui.add_space(6.0);
                }
            });
        if self.toasts.iter().any(|(_, at)| at.elapsed() < Duration::from_millis(200)) {
            ctx.request_repaint();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.fonts_mono != self.cfg.theme.mono_ui {
            self.fonts_mono = self.cfg.theme.mono_ui;
            crate::fonts::install(&ctx, self.fonts_mono);
        }
        // egui handles Ctrl+C / Ctrl+V itself and only talks to its own clipboard, which is not the system one when
        // egui's Wayland clipboard backend is unavailable. So mirror the system clipboard into egui's whenever the
        // window gains focus (copying in another app always means focus moved away and came back).
        let (focus_in, pressed) = ctx.input(|i| {
            (
                i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(true))),
                i.events.iter().any(|e| matches!(e, egui::Event::PointerButton { pressed: true, .. })),
            )
        });
        // also on a click (at most once a second), in case the focus event does not arrive
        if crate::clip::enabled() && (focus_in || (pressed && self.clip_synced.elapsed() >= Duration::from_secs(1))) {
            crate::debug_log(|| format!("clipboard: syncing from the system clipboard ({})", if focus_in { "window focused" } else { "click" }));
            self.clip_synced = Instant::now();
            let slot = self.clip_in.clone();
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                if let Some(text) = crate::clip::paste() {
                    if let Ok(mut g) = slot.lock() {
                        *g = Some(text);
                    }
                    repaint.request_repaint();
                }
            });
        }
        let incoming = self.clip_in.lock().ok().and_then(|mut g| g.take());
        if let Some(text) = incoming {
            let changed = {
                let mut last = self.clip_last.lock().unwrap_or_else(|e| e.into_inner());
                let changed = *last != text;
                if changed {
                    *last = text.clone();
                }
                changed
            };
            if changed {
                crate::debug_log(|| format!("clipboard: loaded {} bytes from the system clipboard", text.len()));
                ctx.copy_text(text); // lands in egui's clipboard, so the next Ctrl+V pastes it
            }
        }
        self.thumbs.poll();
        self.poll_msgs();
        self.tick(&ctx);
        self.apply_theme(&ctx);
        self.keys(&ctx);
        self.paint_backdrop(&ctx);
        self.cards.clear();

        ui::set_beat(self.fx.beat);
        if self.cfg.winamp {
            self.ui_winamp(ui);
            self.ui_fullscreen(&ctx);
            self.ui_toasts(&ctx);
            self.ui_palette(&ctx);
            self.wa_menu(&ctx);
            self.ui_boot(&ctx);
            return;
        }
        self.ui_sidebar(ui);
        let win_w = ui.ctx().content_rect().width();
        // responsive: the side panel narrows, then hides, so the centre never gets squeezed under it
        self.np_w = (win_w * 0.24).clamp(290.0, 372.0);
        if self.cfg.show_np && win_w >= 1180.0 {
            self.ui_right(ui);
        }
        self.ui_bottom(ui);
        let bk = self.boot_k(1.0);
        let frame = self.panel_frame(self.glass(self.cfg.theme.bg), Margin::symmetric(24, 18), [1, 1, 2, 1], bk);
        let glow_acc = col(self.accent_rgb());
        let central = egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.set_opacity(bk);
            let r = ui.max_rect().expand2(vec2(24.0, 18.0));
            let painter = ui.painter().with_clip_rect(r);
            ui::grad_rect(&painter, egui::Rect::from_min_size(r.min, vec2(r.width(), 230.0)), ui::with_alpha(glow_acc, 0.11), ui::with_alpha(glow_acc, 0.0));
            if self.cfg.theme.motion && self.fx.tab_t < 1.0 {
                // tab transition: content fades in and slides up a few pixels
                let e = ui::ease_out(self.fx.tab_t);
                ui.set_opacity(0.15 + 0.85 * e);
                ui.add_space((1.0 - e) * 14.0);
            }
            match self.tab {
            Tab::Library => self.ui_library(ui),
            Tab::Albums => self.ui_albums(ui),
            Tab::Artists => self.ui_artists(ui),
            Tab::Sound => self.ui_sound(ui),
            Tab::YouTube => self.ui_youtube(ui),
            Tab::Playlists => self.ui_playlists(ui),
            Tab::Queue => self.ui_queue(ui),
            Tab::Settings => self.ui_settings(ui),
            }
        });
        self.note_card(tui::tab_legend(self.tab), central.response.rect, [1, 1, 2, 1]);
        self.paint_cards(&ctx);
        self.ui_fullscreen(&ctx);
        self.ui_toasts(&ctx);
        self.ui_palette(&ctx);
        self.ui_boot(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_keeps_its_own_theme() {
        let mut c = Persist::default();
        assert_eq!(c.look(), Look::Classic, "the classic player look is the default");
        for look in [Look::Terminal, Look::Boxed, Look::Original, Look::Classic] {
            c.set_look(look);
            assert_eq!(c.look(), look);
            assert_eq!(c.theme.wa, look == Look::Classic);
            assert_eq!(c.theme.tui, look == Look::Terminal);
            assert_eq!(c.cards, look != Look::Original);
        }
        // a colour chosen in one look is still there after visiting the others
        c.set_look(Look::Terminal);
        c.theme.accent = ACCENTS[3].1;
        c.set_look(Look::Boxed);
        assert_ne!(c.theme.accent, ACCENTS[3].1);
        c.set_look(Look::Terminal);
        assert_eq!(c.theme.accent, ACCENTS[3].1);
        // the L key walks through all four and comes back
        let mut l = Look::Classic;
        for _ in 0..4 {
            l = l.next();
        }
        assert_eq!(l, Look::Classic);
    }

    #[test]
    fn old_state_files_are_migrated() {
        // a v2-era file: no ui_version, visualizer saved as off
        let old: Persist = serde_json::from_str(r#"{"show_np":false,"theme":{"show_viz":false}}"#).unwrap();
        assert_eq!(old.ui_version, 0);
        assert!(!old.theme.show_viz);
        // fresh installs start at the current version with the visualizer on
        let fresh = Persist::default();
        assert_eq!(fresh.ui_version, UI_VERSION);
        assert!(fresh.theme.show_viz);
    }
}

//! The second half of the Settings page: look & motion, playback, YouTube, integrations, themes.

use super::*;
use crate::theme::Preset;

pub(super) struct CardColors {
    pub name: String,
    pub bg: Rgb,
    pub surface: Rgb,
    pub surface2: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub border: Rgb,
    pub accent: Rgb,
}

impl CardColors {
    pub fn from_preset(p: &Preset, accent: Rgb) -> Self {
        let l = theme::layers(p);
        Self { name: p.name.to_string(), bg: l.bg, surface: l.surface, surface2: l.surface2, text: theme::hex(p.text), muted: theme::hex(p.muted), border: l.border, accent }
    }
    pub fn from_theme(name: &str, t: &Theme) -> Self {
        Self { name: name.to_string(), bg: t.bg, surface: t.surface, surface2: t.surface2, text: t.text, muted: t.muted, border: t.border, accent: t.accent }
    }
}

pub(super) const CARD_W: f32 = 196.0;
pub(super) const CARD_H: f32 = 124.0;

/// A miniature of the real UI (sidebar, rows, player bar, cover) in the theme's colours.
/// The selected card gets an accent frame, a checkmark chip and a brighter name.
pub(super) fn theme_card(ui: &mut egui::Ui, c: &CardColors, selected: bool, live_accent: Rgb, motion: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(CARD_W, CARD_H), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = if motion { ui.ctx().animate_bool_with_time(resp.id.with("tc"), resp.hovered(), 0.14) } else { 0.0 };
    let r = rect.translate(vec2(0.0, -4.0 * h));
    let name_col = ui.visuals().text_color();
    let weak_col = ui.visuals().weak_text_color();
    let p = ui.painter();
    if h > 0.0 {
        // subtle glow: kept faint, the lift does most of the work
        for i in 1..=3 {
            p.rect_filled(r.expand(i as f32 * 3.0), CornerRadius::ZERO, ui::with_alpha(col(c.accent), 0.045 * h * (4 - i) as f32 / 3.0));
        }
    }
    p.rect_filled(r, CornerRadius::ZERO, col(c.bg));
    // sidebar: accent mark, first item active in the accent colour
    let side = egui::Rect::from_min_size(r.min, vec2(38.0, r.height() - 18.0));
    p.rect_filled(side, CornerRadius::ZERO, col(c.surface));
    p.rect_filled(egui::Rect::from_min_size(side.min + vec2(7.0, 9.0), vec2(16.0, 6.0)), CornerRadius::ZERO, col(c.accent));
    for i in 0..3 {
        let y = side.min.y + 25.0 + i as f32 * 10.0;
        p.rect_filled(egui::Rect::from_min_size(egui::pos2(side.left(), y - 3.0), vec2(2.0, 9.0)), CornerRadius::ZERO, if i == 0 { col(c.accent) } else { Color32::TRANSPARENT });
        p.rect_filled(egui::Rect::from_min_size(egui::pos2(side.left() + 7.0, y), vec2(24.0, 3.0)), CornerRadius::ZERO, col(if i == 0 { c.accent } else { c.muted }));
    }
    // list rows; the active one carries the accent bar
    for i in 0..4 {
        let y = r.top() + 12.0 + i as f32 * 19.0;
        let row = egui::Rect::from_min_size(egui::pos2(r.left() + 46.0, y), vec2(r.width() - 46.0 - 80.0, 15.0));
        if i == 1 {
            p.rect_filled(row, CornerRadius::ZERO, col(c.surface2));
            p.rect_filled(egui::Rect::from_min_size(row.min, vec2(2.0, row.height())), CornerRadius::ZERO, col(c.accent));
        }
        p.rect_filled(egui::Rect::from_min_size(row.min + vec2(5.0, 2.5), vec2(10.0, 10.0)), CornerRadius::ZERO, col(c.surface2));
        p.rect_filled(egui::Rect::from_min_size(row.min + vec2(20.0, 3.0), vec2((row.width() - 26.0).max(8.0), 3.0)), CornerRadius::ZERO, col(if i == 1 { c.accent } else { c.text }));
        p.rect_filled(egui::Rect::from_min_size(row.min + vec2(20.0, 9.0), vec2((row.width() - 26.0).max(8.0) * 0.6, 2.0)), CornerRadius::ZERO, col(c.muted));
    }
    // now-playing cover with accent gradient
    let cover = egui::Rect::from_min_size(egui::pos2(r.right() - 70.0, r.top() + 12.0), vec2(60.0, 60.0));
    ui::grad_rect(p, cover, col(c.accent), col(theme::mix(c.accent, c.bg, 0.75)));
    p.rect_stroke(cover, CornerRadius::ZERO, Stroke::new(1.0, col(c.border)), StrokeKind::Inside);
    // player bar: accent play square + progress
    let bar = egui::Rect::from_min_size(egui::pos2(r.left(), r.bottom() - 18.0), vec2(r.width(), 18.0));
    p.rect_filled(bar, CornerRadius::ZERO, col(c.surface));
    p.rect_filled(egui::Rect::from_center_size(bar.left_center() + vec2(15.0, 0.0), vec2(10.0, 10.0)), CornerRadius::ZERO, col(c.accent));
    p.rect_filled(egui::Rect::from_min_size(bar.left_center() + vec2(30.0, -1.0), vec2(bar.width() - 48.0, 2.0)), CornerRadius::ZERO, col(c.surface2));
    p.rect_filled(egui::Rect::from_min_size(bar.left_center() + vec2(30.0, -1.0), vec2((bar.width() - 48.0) * 0.45, 2.0)), CornerRadius::ZERO, col(c.accent));
    p.rect_stroke(r, CornerRadius::ZERO, Stroke::new(if selected { 2.5 } else { 1.0 }, if selected { col(live_accent) } else { col(c.border) }), StrokeKind::Inside);
    // name row: selected = bright name with an accent marker + checkmark chip; others stay quiet
    let ny = rect.bottom() + 7.0;
    if selected {
        p.rect_filled(egui::Rect::from_center_size(egui::pos2(rect.left() + 3.0, ny + 8.0), vec2(5.0, 5.0)), CornerRadius::ZERO, col(live_accent));
        p.text(egui::pos2(rect.left() + 13.0, ny), Align2::LEFT_TOP, &c.name, FontId::proportional(12.5), name_col);
        let chip = egui::Rect::from_min_size(egui::pos2(rect.right() - 15.0, ny - 1.0), vec2(15.0, 15.0));
        p.rect_filled(chip, CornerRadius::ZERO, col(live_accent));
        let ink = theme::on_color(live_accent);
        let cc = chip.center();
        p.add(egui::Shape::line(vec![egui::pos2(cc.x - 4.0, cc.y), egui::pos2(cc.x - 1.0, cc.y + 3.0), egui::pos2(cc.x + 4.0, cc.y - 3.5)], Stroke::new(2.0, ink)));
    } else {
        p.text(egui::pos2(rect.left(), ny), Align2::LEFT_TOP, &c.name, FontId::proportional(12.0), weak_col);
    }
    resp
}

fn themes_dir() -> PathBuf {
    let d = library::config_dir().join("themes");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn slug(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let t = t.trim_matches('-').to_string();
    if t.is_empty() { "theme".into() } else { t }
}

fn heading(ui: &mut egui::Ui, th: &Theme, text: &str) {
    ui.add_space(24.0);
    ui::section(ui, th, col(th.accent), text);
    ui.add_space(2.0);
}

impl App {
    pub(super) fn export_theme(&mut self) {
        let name = if self.cfg.theme.preset.is_empty() { "custom".to_string() } else { self.cfg.theme.preset.clone() };
        let json = serde_json::to_string_pretty(&self.cfg.theme).unwrap_or_default();
        let path = themes_dir().join(format!("{}.json", slug(&name)));
        match std::fs::write(&path, &json) {
            Ok(_) => {
                self.ctx.copy_text(json);
                self.toast(format!("Theme saved ({}) and copied as JSON", path.file_name().and_then(|s| s.to_str()).unwrap_or("")));
            }
            Err(e) => self.toast(format!("Could not save theme: {e}")),
        }
    }

    /// Accepts pasted JSON or a path to a theme file.
    pub(super) fn import_theme(&mut self, src: &str) {
        let src = src.trim();
        let text = if src.starts_with('{') { src.to_string() } else { std::fs::read_to_string(src.trim_matches('"')).unwrap_or_default() };
        match serde_json::from_str::<Theme>(&text) {
            Ok(t) => {
                self.cfg.theme = t;
                self.dirty = true;
                self.toast("Theme imported");
            }
            Err(e) => self.toast(format!("Not a valid theme: {e}")),
        }
    }

    pub(super) fn ui_settings_more(&mut self, ui: &mut egui::Ui) {
        let th0 = self.cfg.theme.clone();
        let acc = self.accent_rgb();

        heading(ui, &th0, "LOOK & MOTION");
        ui.horizontal_wrapped(|ui| {
            ui.label("Look");
            for look in Look::ALL {
                if ui.selectable_label(self.cfg.look() == look, look.name()).clicked() {
                    self.set_look(look);
                }
            }
        });
        ui.label(RichText::new(format!("{}   (the L key switches to the next look)", self.cfg.look().blurb())).size(11.0).color(col(th0.muted)));
        if self.cfg.winamp {
            ui.horizontal(|ui| {
                ui.label("Window size");
                for (n, label) in [(0u8, "Auto"), (1, "1x"), (2, "2x"), (3, "3x")] {
                    if ui.selectable_label(self.cfg.wa_scale == n, label).clicked() {
                        self.cfg.wa_scale = n;
                        self.dirty = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                for (label, which) in [("Equalizer", 0u8), ("Playlist", 1), ("Library", 2)] {
                    let flag = match which {
                        0 => &mut self.cfg.wa_eq,
                        1 => &mut self.cfg.wa_pl,
                        _ => &mut self.cfg.wa_ml,
                    };
                    if ui.checkbox(flag, label).changed() {
                        self.dirty = true;
                    }
                }
            });
            ui.label(RichText::new("The LED colour is the accent colour below (LED Green / Amber / Cyan fit best).").size(11.0).color(col(th0.muted)));
        }
        if !self.cfg.winamp {
        if ui.checkbox(&mut self.cfg.cards, "Boxed layout (Mutube panels): every section is a card with a gap around it").changed() {
            self.dirty = true;
        }
        if ui.checkbox(&mut self.cfg.theme.tui, "Terminal styling: labelled borders, neon glow, chamfered menu rows").changed() {
            self.dirty = true;
        }
        ui.horizontal(|ui| {
            ui.label("Glow");
            if ui.add(egui::Slider::new(&mut self.cfg.theme.glow, 0.0..=2.0).custom_formatter(|v, _| if v < 0.05 { "off".to_string() } else { format!("{v:.1}") })).changed() {
                self.dirty = true;
            }
        });
        if ui.checkbox(&mut self.cfg.boot_anim, "Boot animation: a short log screen, then the panels fade in").changed() {
            self.dirty = true;
        }
        if ui.checkbox(&mut self.cfg.mini_nav, "Mini sidebar (the B key)").changed() {
            self.dirty = true;
        }
        }
        {
            let th = &mut self.cfg.theme;
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut th.backdrop, "Blurred cover backdrop");
                ui.checkbox(&mut th.motion, "Animations");
                ui.checkbox(&mut th.beat_ui, "Beat-reactive cover & buttons");
            });
            ui.horizontal(|ui| {
                ui.label("Glass");
                ui.add(egui::Slider::new(&mut th.glass, 0.0..=1.0).show_value(false));
                ui.label(RichText::new("how much of the cover shows through panels").size(11.0).color(col(th0.muted)));
            });
        }

        heading(ui, &th0, "PLAYBACK");
        let (g0, c0, f0) = (self.cfg.gapless, self.cfg.crossfade, self.cfg.sleep_fade);
        ui.checkbox(&mut self.cfg.gapless, "Gapless playback (next song is queued before this one ends)");
        ui.horizontal(|ui| {
            ui.label("Crossfade");
            ui.add(egui::Slider::new(&mut self.cfg.crossfade, 0.0..=12.0).custom_formatter(|v, _| if v < 0.2 { "off".into() } else { format!("{v:.0} s") }));
        });
        ui.checkbox(&mut self.cfg.sleep_fade, "Sleep timer fades the music out over the last 30 s");
        if (g0, c0, f0) != (self.cfg.gapless, self.cfg.crossfade, self.cfg.sleep_fade) {
            self.dirty = true;
        }

        heading(ui, &th0, "YOUTUBE PLAYBACK & CACHE");
        let snapshot = (self.cfg.yt_backend, self.cfg.yt_instance.clone(), self.cfg.yt_quality, self.cfg.cache_cap_mb, self.cfg.yt_args.clone(), self.cfg.yt_ipv4);
        ui.horizontal(|ui| {
            ui.label("Audio quality");
            for (i, n) in ["Best", "Balanced", "Data saver"].iter().enumerate() {
                ui.selectable_value(&mut self.cfg.yt_quality, i as u8, *n);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Backend");
            for (i, n) in ["yt-dlp", "Invidious", "Piped"].iter().enumerate() {
                ui.selectable_value(&mut self.cfg.yt_backend, i as u8, *n);
            }
        });
        if self.cfg.yt_backend > 0 {
            ui.add(egui::TextEdit::singleline(&mut self.cfg.yt_instance).hint_text(if self.cfg.yt_backend == 1 { "Invidious instance, e.g. https://your-instance.example" } else { "Piped API URL, e.g. https://pipedapi.your-instance.example" }).desired_width(380.0));
            ui.label(RichText::new("Search, radio and streaming use the instance (yt-dlp becomes optional; ffmpeg is still needed). Public instances come and go.").size(11.0).color(col(th0.muted)));
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(match youtube::ytdlp_version() {
                Some(v) => format!("yt-dlp {v}"),
                None => "yt-dlp not found".to_string(),
            });
            let busy = self.ytdlp_busy;
            let btn = egui::Button::new(if busy { "Updating…" } else { "Update yt-dlp" });
            if ui.add_enabled(!busy, btn).on_hover_text("Downloads the official yt-dlp into Mutube's own folder (no root needed) and uses it from then on").clicked() {
                self.update_ytdlp();
            }
            ui.label(match youtube::js_runtime() {
                Some(rt) => format!("JS runtime: {rt}"),
                None => "JS runtime: none (sudo pacman -S deno)".to_string(),
            });
        });
        ui.checkbox(&mut self.cfg.yt_ipv4, "Force IPv4 (fixes most \"Sign in to confirm you're not a bot\" errors)");
        ui.label("Extra yt-dlp arguments (advanced)");
        ui.add(egui::TextEdit::singleline(&mut self.cfg.yt_args).hint_text("e.g. --cookies-from-browser firefox").desired_width(520.0));
        ui.label(RichText::new("YouTube login check? Install a JS runtime (sudo pacman -S deno), press Update yt-dlp, and keep Force IPv4 on.").size(11.0).color(col(th0.muted)));
        ui.horizontal(|ui| {
            ui.label("Cache limit");
            ui.add(egui::Slider::new(&mut self.cfg.cache_cap_mb, 0..=4096).logarithmic(true).custom_formatter(|v, _| if v < 1.0 { "unlimited".into() } else { format!("{v:.0} MB") }));
        });
        ui.label(RichText::new(format!("Kept offline: {} track(s) in {}", self.cfg.kept.len(), youtube::kept_dir().display())).size(11.0).color(col(th0.muted)));
        if snapshot != (self.cfg.yt_backend, self.cfg.yt_instance.clone(), self.cfg.yt_quality, self.cfg.cache_cap_mb, self.cfg.yt_args.clone(), self.cfg.yt_ipv4) {
            self.dirty = true;
            self.apply_yt_settings();
        }

        heading(ui, &th0, "SCROBBLING & PRESENCE");
        let sc0 = self.cfg.scrobble.clone();
        ui.label("ListenBrainz user token (listenbrainz.org/settings)");
        ui.add(egui::TextEdit::singleline(&mut self.cfg.scrobble.lb_token).password(true).desired_width(380.0));
        ui.add_space(6.0);
        if self.cfg.scrobble.lastfm_on() {
            ui.horizontal(|ui| {
                ui.label(format!("Last.fm connected as {}", self.cfg.scrobble.lastfm_user));
                if ui.small_button("Disconnect").clicked() {
                    self.cfg.scrobble.lastfm_session.clear();
                    self.cfg.scrobble.lastfm_user.clear();
                }
            });
        } else {
            ui.label("Last.fm (create a free API account at last.fm/api/account/create)");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.cfg.scrobble.lastfm_key).hint_text("API key").desired_width(190.0));
                ui.add(egui::TextEdit::singleline(&mut self.cfg.scrobble.lastfm_secret).password(true).hint_text("shared secret").desired_width(190.0));
            });
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.lf_user).hint_text("username").desired_width(190.0));
                ui.add(egui::TextEdit::singleline(&mut self.lf_pass).password(true).hint_text("password (not stored)").desired_width(190.0));
                if ui.button("Connect").clicked() {
                    let (k, s, u, p) = (self.cfg.scrobble.lastfm_key.clone(), self.cfg.scrobble.lastfm_secret.clone(), self.lf_user.clone(), self.lf_pass.clone());
                    let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
                    std::thread::spawn(move || {
                        let r = crate::scrobble::lastfm_login(&k, &s, &u, &p).map(|sk| (u, sk));
                        let _ = tx.send(Msg::LastfmLogin(r));
                        ctx.request_repaint();
                    });
                }
            });
        }
        if sc0 != self.cfg.scrobble {
            self.scrobbler.set_config(self.cfg.scrobble.clone());
            self.sync_live();
            self.dirty = true;
        }
        ui.add_space(8.0);
        let d0 = self.cfg.discord_id.clone();
        ui.label("Discord Rich Presence - application ID (from discord.com/developers)");
        ui.add(egui::TextEdit::singleline(&mut self.cfg.discord_id).hint_text("e.g. 1234567890123456789 (empty = off)").desired_width(380.0));
        if d0 != self.cfg.discord_id {
            self.restart_discord();
            self.dirty = true;
        }

        heading(ui, &th0, "THEMES");
        ui.horizontal(|ui| {
            if ui.button("Export current theme").on_hover_text("Saves JSON to the themes folder and copies it to the clipboard").clicked() {
                self.export_theme();
            }
            if ui.button("Open themes folder").clicked() {
                let _ = std::process::Command::new("xdg-open").arg(themes_dir()).spawn();
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.theme_import).hint_text("paste theme JSON or a file path, then Import").desired_width(380.0));
            if ui.button("Import").clicked() {
                let s = std::mem::take(&mut self.theme_import);
                self.import_theme(&s);
            }
        });
        // saved themes as cards
        if self.themes_cache.as_ref().map(|(at, _)| at.elapsed() > Duration::from_secs(2)).unwrap_or(true) {
            let mut paths: Vec<PathBuf> = std::fs::read_dir(themes_dir()).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().map(|e| e == "json").unwrap_or(false)).collect()).unwrap_or_default();
            paths.sort();
            let list: Vec<(PathBuf, String, Theme)> = paths
                .into_iter()
                .filter_map(|f| {
                    let t = std::fs::read_to_string(&f).ok().and_then(|s| serde_json::from_str::<Theme>(&s).ok())?;
                    let name = f.file_stem().and_then(|s| s.to_str()).unwrap_or("theme").to_string();
                    Some((f, name, t))
                })
                .collect();
            self.themes_cache = Some((Instant::now(), list));
        }
        let files: Vec<(PathBuf, String, Theme)> = self.themes_cache.as_ref().map(|(_, l)| l.clone()).unwrap_or_default();
        if !files.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new("MY THEMES").size(11.0).color(col(th0.muted)));
            let mut load: Option<PathBuf> = None;
            let mut del: Option<PathBuf> = None;
            let cols = ((ui.available_width() + 12.0) / (CARD_W + 12.0)).floor().max(1.0) as usize;
            for chunk in files.chunks(cols) {
                ui.horizontal(|ui| {
                    for (f, name, t) in chunk {
                        let c = CardColors::from_theme(name, t);
                        ui.vertical(|ui| {
                            let r = theme_card(ui, &c, false, acc, th0.motion);
                            if r.clicked() {
                                load = Some(f.clone());
                            }
                            r.context_menu(|ui| {
                                if ui.button("Delete").clicked() {
                                    del = Some(f.clone());
                                    ui.close();
                                }
                            });
                            ui.add_space(26.0);
                        });
                    }
                });
            }
            {
                if let Some(f) = load {
                    self.import_theme(&f.display().to_string());
                }
                if let Some(f) = del {
                    let _ = std::fs::remove_file(f);
                    self.themes_cache = None;
                }
            }
        }
    }
}

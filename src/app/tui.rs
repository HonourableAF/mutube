//! The terminal (TUI) look: every box carries a small legend on its top border and lights up under the pointer, the
//! sidebar rows are chamfered, and a short boot log types itself out at start. Modelled on the electric-blue
//! "YouTube TUI" stylesheet: sharp corners, 2px borders, a neon glow, monospace everywhere.

use super::*;

/// Seconds the boot log is shown at full strength, and the time it then takes to fade away.
const BOOT_LOG: f32 = 0.95;
const BOOT_FADE: f32 = 0.4;

/// The text on a page's box border.
pub(super) fn tab_legend(t: Tab) -> &'static str {
    match t {
        Tab::Library => "LIBRARY",
        Tab::Albums => "ALBUMS",
        Tab::Artists => "ARTISTS",
        Tab::YouTube => "YOUTUBE",
        Tab::Playlists => "PLAYLISTS",
        Tab::Queue => "QUEUE",
        Tab::Sound => "SOUND",
        Tab::Settings => "SETTINGS",
    }
}

impl App {
    /// 0..1 fade-in for a panel that starts `delay` seconds into the boot (1 when done, or with animations off).
    pub(super) fn boot_k(&self, delay: f32) -> f32 {
        if !self.cfg.theme.motion || !self.cfg.boot_anim {
            return 1.0;
        }
        let t = self.boot_at.elapsed().as_secs_f32() - delay;
        ui::ease_out((t / 0.5).clamp(0.0, 1.0))
    }

    /// Remember a panel's box for this frame: `outer` is the panel rect, `gap` its outer margins in half-gaps.
    pub(super) fn note_card(&mut self, label: &str, outer: egui::Rect, gap: [i8; 4]) {
        if !self.cfg.cards {
            return;
        }
        let h = (GAP / 2) as f32;
        let r = egui::Rect::from_min_max(outer.min + vec2(gap[0] as f32 * h, gap[2] as f32 * h), outer.max - vec2(gap[1] as f32 * h, gap[3] as f32 * h));
        self.cards.push((label.to_string(), r));
    }

    /// Foreground pass over the boxes noted this frame: each gets its legend on the top border, and the box under the
    /// pointer lights up (blue border, neon glow, glowing legend).
    pub(super) fn paint_cards(&mut self, ctx: &egui::Context) {
        if !self.cfg.cards || !self.cfg.theme.tui || self.cards.is_empty() {
            return;
        }
        let th = self.cfg.theme.clone();
        let acc = col(self.accent_rgb());
        let mut p = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::unique("tui_cards")));
        p.set_opacity(self.boot_k(1.1));
        let ptr = if self.pal_open { None } else { ctx.pointer_hover_pos() };
        let cards = std::mem::take(&mut self.cards);
        for (label, rect) in cards {
            let hov = ptr.map(|q| rect.contains(q)).unwrap_or(false);
            let k = if th.motion { ctx.animate_bool_with_time(egui::Id::unique(("tui_card", label.as_str())), hov, 0.25) } else if hov { 1.0 } else { 0.0 };
            if k > 0.0 {
                p.rect_stroke(rect, CornerRadius::ZERO, Stroke::new(2.0, ui::with_alpha(acc, k)), StrokeKind::Inside);
                ui::glow_ring(&p, rect, acc, th.glow_a() * k);
            }
            // the legend sits on the top border, on a patch of window colour
            let font = FontId::monospace(10.0 * th.font_scale);
            let ink = col(theme::mix(th.muted, ui::rgb_of(acc), k));
            let g = p.layout_no_wrap(label.clone(), font.clone(), ink);
            let at = egui::pos2(rect.left() + 14.0, rect.top());
            let patch = egui::Rect::from_min_size(egui::pos2(at.x - 5.0, at.y - g.size().y / 2.0 - 1.0), vec2(g.size().x + 10.0, g.size().y + 2.0));
            p.rect_filled(patch, CornerRadius::ZERO, col(th.bg));
            ui::glow_text(&p, at, Align2::LEFT_CENTER, &label, font, ink, th.glow_a() * k);
        }
    }

    /// The sidebar rows in the terminal style: chamfered rows, a boxed index, a glowing selected label. In the mini
    /// sidebar each row is the boxed index with a tiny label underneath.
    pub(super) fn tui_nav(&mut self, ui: &mut egui::Ui, th: &Theme, acc: Color32, items: &[(Tab, &str, &str)], mini: bool) {
        for (n, (t, name, short)) in items.iter().enumerate() {
            let sel = self.tab == *t;
            let h = if mini { 54.0 } else { 38.0 };
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
            let mut resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if mini {
                resp = resp.on_hover_text(*name);
            }
            let p = ui.painter();
            let speed = if th.motion { 0.15 } else { 0.0 };
            let hv = ui.ctx().animate_bool_with_time(resp.id.with("navt"), resp.hovered(), speed);
            let sa = ui.ctx().animate_bool_with_time(resp.id.with("navs"), sel, speed);
            let dx = if th.motion && !mini { 3.0 * hv } else { 0.0 };
            let body = egui::Rect::from_min_max(rect.min + vec2(dx, 1.0), rect.max - vec2(0.0, 1.0));
            let on = hv.max(sa);
            if on > 0.0 {
                // selected: translucent accent fill + accent outline; hover: a quiet wash with a fainter outline
                let fill = if sel { ui::with_alpha(acc, 0.18 * sa) } else { ui::with_alpha(col(th.surface2), 0.9 * hv) };
                ui::fill_chamfer(p, body, 9.0, fill);
                let line = ui::with_alpha(acc, if sel { 0.95 * sa } else { 0.55 * hv });
                p.add(egui::Shape::closed_line(ui::chamfer(body, 9.0), Stroke::new(1.0, line)));
            }
            // the index doubles as the 1-8 shortcut and sits in a small frame, like the stylesheet's icon boxes
            let fr = if mini {
                egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + 18.0), vec2(26.0, 26.0))
            } else {
                egui::Rect::from_center_size(rect.left_center() + vec2(dx + 22.0, 0.0), vec2(24.0, 24.0))
            };
            p.rect_filled(fr, CornerRadius::ZERO, ui::with_alpha(acc, 0.10 + 0.10 * on));
            p.rect_stroke(fr, CornerRadius::ZERO, Stroke::new(1.0, ui::with_alpha(acc, 0.45 + 0.5 * on)), StrokeKind::Inside);
            if sel {
                ui::ticks(p, fr.expand(3.0), 4.0, Stroke::new(1.0, ui::with_alpha(acc, sa)));
            }
            let num = if sel { acc } else { col(theme::mix(th.muted, ui::rgb_of(acc), 0.5 * hv)) };
            p.text(fr.center(), Align2::CENTER_CENTER, format!("{}", n + 1), FontId::monospace(11.0 * th.font_scale), num);
            if mini {
                let c = if sel { acc } else { col(theme::mix(th.muted, th.text, hv)) };
                p.text(egui::pos2(rect.center().x, rect.bottom() - 9.0), Align2::CENTER_CENTER, *short, FontId::monospace(9.0 * th.font_scale), c);
            } else {
                let pos = egui::pos2(fr.right() + 12.0, rect.center().y);
                let font = FontId::proportional(15.0 * th.font_scale);
                if sel {
                    ui::glow_text(p, pos, Align2::LEFT_CENTER, name, font, acc, th.glow_a() * sa);
                } else {
                    let ink = col(theme::mix(theme::mix(th.muted, th.bg, 0.2), th.text, hv * 0.8));
                    p.text(pos, Align2::LEFT_CENTER, *name, font, ink);
                }
            }
            if resp.clicked() {
                self.tab = *t;
            }
        }
    }

    /// The boot screen: a short terminal log of what is available, typed out line by line, then faded away. It also
    /// staggers the panels' entrance (see `boot_k`). Any key or click skips it.
    pub(super) fn ui_boot(&mut self, ctx: &egui::Context) {
        if self.boot_done {
            return;
        }
        if !self.cfg.boot_anim || !self.cfg.theme.motion {
            self.boot_done = true;
            return;
        }
        let t = self.boot_at.elapsed().as_secs_f32();
        let skip = ctx.input(|i| i.pointer.any_pressed() || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. })));
        if t >= BOOT_LOG + BOOT_FADE || skip {
            self.boot_done = true;
            return;
        }
        let th = self.cfg.theme.clone();
        let acc = col(self.accent_rgb());
        let fade = 1.0 - ((t - BOOT_LOG) / BOOT_FADE).clamp(0.0, 1.0);
        let fs = th.font_scale;

        if self.cfg.winamp {
            // the classic splash: the name in big LED letters and the famous tagline
            let screen = ctx.content_rect();
            egui::Area::new(egui::Id::unique("wa_boot")).fixed_pos(screen.min).order(egui::Order::Foreground).show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::hover());
                let p = ui.painter_at(rect);
                p.rect_filled(rect, 0.0, Color32::BLACK.gamma_multiply(fade));
                let k = ui::ease_out((t / 0.35).clamp(0.0, 1.0));
                let c = rect.center();
                p.text(c + vec2(0.0, -14.0), Align2::CENTER_CENTER, "MUTUBE", FontId::monospace(64.0 * fs * (0.9 + 0.1 * k)), ui::with_alpha(acc, fade * k));
                p.text(c + vec2(0.0, 36.0), Align2::CENTER_CENTER, "it really whips the llama's ass", FontId::monospace(14.0 * fs), ui::with_alpha(col(th.muted), fade * k));
            });
            ctx.request_repaint();
            return;
        }

        let audio_ok = self.player.lock().map(|g| g.is_some()).unwrap_or(false);
        let ytdlp = youtube::ytdlp_version();
        let js = youtube::js_runtime();
        // (ok, name, detail)
        let lines: Vec<(bool, &str, String)> = vec![
            (audio_ok, "audio", if audio_ok { "engine ready".to_string() } else { "no output device".to_string() }),
            (true, "library", format!("{} tracks", self.library.len())),
            (self.ffmpeg_ok, "ffmpeg", if self.ffmpeg_ok { "found".to_string() } else { "missing (sudo pacman -S ffmpeg)".to_string() }),
            (ytdlp.is_some(), "yt-dlp", ytdlp.clone().unwrap_or_else(|| "missing (sudo pacman -S yt-dlp)".to_string())),
            (js.is_some(), "js runtime", js.map(|r| r.to_string()).unwrap_or_else(|| "missing (sudo pacman -S deno)".to_string())),
        ];

        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("tui_boot")).fixed_pos(screen.min).order(egui::Order::Foreground).show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::hover());
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 0.0, col(th.bg).gamma_multiply(fade));
            let x = rect.center().x - 200.0;
            let mut y = rect.center().y - 80.0;

            // the title types itself out, then a block cursor blinks after it
            let title = "> MUTUBE";
            let shown = ((t / 0.07) as usize).min(title.len());
            let font = FontId::monospace(30.0 * fs);
            let w = ui::spaced(&p, egui::pos2(x, y), true, &title[..shown], font.clone(), ui::with_alpha(acc, fade), 2.0);
            if (t * 2.5) % 1.0 < 0.6 {
                p.rect_filled(egui::Rect::from_min_size(egui::pos2(x + w + 6.0, y - 13.0 * fs), vec2(14.0 * fs, 26.0 * fs)), CornerRadius::ZERO, ui::with_alpha(acc, 0.9 * fade));
            }
            y += 46.0;

            // one line per check, typed in turn
            let mono = FontId::monospace(13.0 * fs);
            for (i, (ok, name, detail)) in lines.iter().enumerate() {
                if t < 0.25 + i as f32 * 0.11 {
                    break;
                }
                let tag = if *ok { "[ OK ]" } else { "[WARN]" };
                let tag_col = if *ok { acc } else { Color32::from_rgb(255, 190, 80) };
                p.text(egui::pos2(x, y), Align2::LEFT_CENTER, tag, mono.clone(), ui::with_alpha(tag_col, fade));
                p.text(egui::pos2(x + 62.0, y), Align2::LEFT_CENTER, format!("{name:<11}{detail}"), mono.clone(), ui::with_alpha(col(th.muted), fade));
                y += 22.0;
            }
            p.text(egui::pos2(rect.center().x, rect.bottom() - 28.0), Align2::CENTER_BOTTOM, "any key to skip", FontId::monospace(10.5 * fs), ui::with_alpha(col(th.muted), 0.5 * fade));
        });
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_has_its_own_uppercase_legend() {
        let all = [Tab::Library, Tab::Albums, Tab::Artists, Tab::YouTube, Tab::Playlists, Tab::Queue, Tab::Sound, Tab::Settings];
        let names: Vec<&str> = all.iter().map(|t| tab_legend(*t)).collect();
        for (i, n) in names.iter().enumerate() {
            assert_eq!(n.to_uppercase(), *n);
            assert!(!names[..i].contains(n), "duplicate legend {n}");
        }
    }
}

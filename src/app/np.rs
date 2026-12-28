#![allow(deprecated)] // egui::Id::new is fine for static salts
//! Now Playing panel (cover hero, up-next queue with drag-to-reorder, lyrics) and the fullscreen visualizer.

use super::*;
use crate::lyrics::{self, LyState};

/// Where `queue_idx` ends up after moving the item at `from` so that it lands at final index `to`.
pub(super) fn idx_after_move(cur: Option<usize>, from: usize, to: usize) -> Option<usize> {
    let c = cur?;
    Some(if c == from {
        to
    } else if from < c && to >= c {
        c - 1
    } else if from > c && to <= c {
        c + 1
    } else {
        c
    })
}

impl App {
    /// Tell the engine thread (and the autosaver) the queue changed.
    pub(super) fn queue_changed(&mut self) {
        self.dirty = true;
        let armed = self.has_audio && !self.paused;
        self.sync_auto(armed);
    }

    /// Move queue item `from` so it ends at index `to` (drag-and-drop / move up / move down).
    pub(super) fn queue_move(&mut self, from: usize, to: usize) {
        let n = self.cfg.queue.len();
        if from >= n || to >= n || from == to {
            return;
        }
        let t = self.cfg.queue.remove(from);
        self.cfg.queue.insert(to, t);
        self.cfg.queue_idx = idx_after_move(self.cfg.queue_idx, from, to);
        self.queue_changed();
    }

    /// Drop everything after the current song (keeps history and what is playing).
    pub(super) fn queue_clear_upcoming(&mut self) {
        let keep = self.cfg.queue_idx.map(|i| i + 1).unwrap_or(0);
        if keep < self.cfg.queue.len() {
            self.cfg.queue.truncate(keep);
            self.toast("Cleared upcoming");
            self.queue_changed();
        }
    }

    pub(super) fn toggle_like(&mut self) {
        let Some(t) = self.current.clone() else { return };
        let Some(pl) = self.cfg.playlists.first_mut() else { return };
        if let Some(i) = pl.tracks.iter().position(|x| x.same(&t)) {
            pl.tracks.remove(i);
            self.toast("Removed from Liked");
        } else {
            pl.tracks.push(t);
            self.toast("Added to Liked");
        }
        self.dirty = true;
    }

    pub(super) fn is_liked(&self, t: &Track) -> bool {
        self.cfg.playlists.first().map(|p| p.tracks.iter().any(|x| x.same(t))).unwrap_or(false)
    }

    /// Start a lyrics lookup for the current track once.
    pub(super) fn want_lyrics(&mut self) {
        let Some(t) = self.current.clone() else { return };
        let key = format!("{}|{}", t.artist, t.title);
        if self.lyrics.contains_key(&key) {
            return;
        }
        self.lyrics.insert(key.clone(), LyState::Loading);
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let res = lyrics::fetch(&t.artist, &t.title, &t.album, t.duration);
            let _ = tx.send(Msg::Lyrics { key, res });
            ctx.request_repaint();
        });
    }

    // ───────────────────────── panel ─────────────────────────

    pub(super) fn ui_right(&mut self, ui: &mut egui::Ui) {
        let th = self.cfg.theme.clone();
        let acc = col(self.fx.acc);
        let second = col(self.fx.second);
        let dark = col(self.fx.dark);
        let cards = self.cfg.cards;
        let bk = self.boot_k(1.08);
        let frame = self.panel_frame(self.glass(th.surface), Margin::same(18), [1, 2, 2, 2], bk);
        let resp = egui::Panel::right("right").exact_size(self.np_w + self.gap_px(3)).resizable(false).show_separator_line(!cards).frame(frame).show(ui, |ui| {
            ui.set_opacity(bk);
            // never let anything spill outside the panel, whatever the font or title length
            let inner_w = ui.available_width();
            ui.set_max_width(inner_w);
            ui.set_clip_rect(ui.max_rect().expand2(egui::vec2(18.0, 18.0)));
            // palette wash behind the whole panel
            let full = ui.max_rect().expand(18.0);
            {
                let p = ui.painter().with_clip_rect(full);
                let h = full.height();
                ui::grad_rect(&p, egui::Rect::from_min_size(full.min, vec2(full.width(), h * 0.55)), ui::with_alpha(acc, 0.26), ui::with_alpha(second, 0.07));
                ui::grad_rect(&p, egui::Rect::from_min_max(egui::pos2(full.left(), full.top() + h * 0.55), full.max), ui::with_alpha(second, 0.07), ui::with_alpha(dark, 0.0));
                // gradient hairline down the panel's left edge (the boxed layout has a border instead)
                if !cards {
                    ui::grad_rect(&p, egui::Rect::from_min_size(full.left_top(), vec2(1.0, full.height())), ui::with_alpha(acc, 0.55), ui::with_alpha(col(th.border), 0.25));
                }
            }
            let cur = self.current.clone();
            let tex = cur.as_ref().and_then(|t| self.thumbs.get(t));
            let w = ui.available_width();
            let (rect, resp) = ui.allocate_exact_size(vec2(w, w), Sense::click());
            let beat = if th.beat_ui && th.motion { self.fx.beat } else { 0.0 };
            {
                let p = ui.painter().with_clip_rect(full);
                // glow halo that breathes with the beat
                for i in 1..=4 {
                    let r = rect.expand(i as f32 * 6.0 * (1.0 + beat * 0.4));
                    p.rect_filled(r, CornerRadius::ZERO, ui::with_alpha(acc, (0.04 + 0.035 * beat) * (5 - i) as f32 / 4.0));
                }
                let k = 1.0 + 0.015 * beat;
                let cr = egui::Rect::from_center_size(rect.center(), rect.size() * k);
                let pc = ui.painter().with_clip_rect(cr);
                draw_art(&pc, &th, cr, tex.as_ref(), cur.as_ref());
                // dramatic palette gradient over the lower half
                let low = egui::Rect::from_min_max(egui::pos2(cr.left(), cr.top() + cr.height() * 0.38), cr.max);
                ui::grad_rect(&pc, low, Color32::TRANSPARENT, ui::with_alpha(dark, 0.94));
                ui::grad_rect(&pc, egui::Rect::from_min_size(cr.min, vec2(cr.width(), 56.0)), Color32::from_black_alpha(150), Color32::TRANSPARENT);
                // status tag: dark chip, live square, letter-spaced mono label
                let live = self.has_audio && !self.paused;
                let tag = if self.loading.is_some() { "CONNECTING" } else if live { "NOW PLAYING" } else if cur.is_some() { "PAUSED" } else { "IDLE" };
                let pill = egui::Rect::from_min_size(cr.left_top() + vec2(14.0, 14.0), vec2(112.0 * th.font_scale, 20.0));
                pc.rect_filled(pill, CornerRadius::ZERO, Color32::from_black_alpha(165));
                pc.rect_stroke(pill, CornerRadius::ZERO, Stroke::new(1.0, ui::with_alpha(acc, 0.85)), StrokeKind::Inside);
                let dot = egui::Rect::from_center_size(pill.left_center() + vec2(10.0, 0.0), vec2(5.0, 5.0));
                if live {
                    pc.rect_filled(dot.expand(3.0), CornerRadius::ZERO, ui::with_alpha(acc, 0.22 + 0.3 * beat));
                }
                pc.rect_filled(dot, CornerRadius::ZERO, if live { acc } else { col(th.muted) });
                ui::spaced(&pc, pill.left_center() + vec2(21.0, 0.0), true, tag, FontId::monospace(9.0 * th.font_scale), Color32::WHITE, 1.4);
                ui::ticks(&pc, cr.shrink(6.0), 8.0, Stroke::new(1.0, ui::with_alpha(acc, 0.5)));
                if th.show_viz {
                    let area = egui::Rect::from_min_max(egui::pos2(cr.left() + 12.0, cr.top() + cr.height() * 0.62), egui::pos2(cr.right() - 12.0, cr.bottom() - 10.0));
                    ui::spectrum(&pc, &th, acc, area, &self.analyzer.bars, &self.analyzer.peaks);
                }
                pc.rect_stroke(cr, CornerRadius::ZERO, Stroke::new(1.0, ui::with_alpha(col(theme::mix(th.border, ui::rgb_of(acc), 0.3)), 0.85)), StrokeKind::Inside);
            }
            if resp.double_clicked() {
                self.set_fullscreen_viz(ui.ctx(), true);
            }
            resp.on_hover_text("Double-click for the fullscreen visualizer (F)");
            ui.add_space(14.0);

            match &cur {
                Some(t) => {
                    ui.add(egui::Label::new(RichText::new(&t.title).size(23.0 * th.font_scale).strong().color(col(th.text))).wrap());
                    ui.add_space(3.0);
                    ui.add(egui::Label::new(RichText::new(&t.artist).size(14.5 * th.font_scale).color(acc)).truncate());
                    let src = if t.is_yt() { "YouTube".to_string() } else { t.album.clone() };
                    ui.add(egui::Label::new(RichText::new(src).size(12.0 * th.font_scale).color(col(th.muted))).truncate());
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let liked = self.is_liked(t);
                        if ui.small_button(if liked { "Liked" } else { "Like" }).clicked() {
                            self.toggle_like();
                        }
                        if ui.small_button("Fullscreen").clicked() {
                            self.set_fullscreen_viz(ui.ctx(), true);
                        }
                        if t.is_yt() {
                            let id = t.yt_id().unwrap_or_default().to_string();
                            let kept = self.is_kept(&id);
                            if ui.small_button(if kept { "Kept" } else { "Keep" }).on_hover_text("Save this track permanently so it plays offline and survives cache clearing").clicked() {
                                self.toggle_keep(&id);
                            }
                        }
                    });
                    if let Some(p) = self.dl_progress.lock().ok().and_then(|m| t.yt_id().and_then(|id| m.get(id).copied())) {
                        ui.add_space(4.0);
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
                        ui.painter().rect_filled(r, CornerRadius::ZERO, ui::with_alpha(col(th.muted), 0.25));
                        ui.painter().rect_filled(egui::Rect::from_min_size(r.min, vec2(r.width() * p.clamp(0.0, 1.0), 4.0)), CornerRadius::ZERO, acc);
                        ui.label(RichText::new(format!("Downloading {:.0}%", p * 100.0)).size(11.0 * th.font_scale).color(col(th.muted)));
                    }
                }
                None => {
                    ui.label(RichText::new("Nothing playing").size(18.0 * th.font_scale).color(col(th.muted)));
                }
            }
            ui.add_space(14.0);

            // calmer backdrop behind the queue / lyrics: knocks the cover-colour wash back
            {
                let top = ui.cursor().top() - 6.0;
                let calm = egui::Rect::from_min_max(egui::pos2(full.left(), top), full.max);
                ui.painter().with_clip_rect(full).rect_filled(calm, CornerRadius::ZERO, ui::with_alpha(col(th.surface), 0.62));
            }
            // tabs
            ui.horizontal(|ui| {
                for (i, name) in ["UP NEXT", "LYRICS"].iter().enumerate() {
                    let sel = self.cfg.np_tab as usize == i;
                    let r = ui.add(egui::Label::new(RichText::new(*name).size(11.5 * th.font_scale).color(if sel { col(th.text) } else { col(th.muted) })).sense(Sense::click()));
                    let a = ui.ctx().animate_bool_with_time(egui::Id::new(("nptab", i)), sel, if th.motion { 0.18 } else { 0.0 });
                    let u = egui::Rect::from_min_size(egui::pos2(r.rect.left(), r.rect.bottom() + 2.0), vec2(r.rect.width() * a, 2.0));
                    ui.painter().rect_filled(u, CornerRadius::ZERO, acc);
                    if r.clicked() {
                        self.cfg.np_tab = i as u8;
                        self.dirty = true;
                    }
                    ui.add_space(10.0);
                }
                if self.cfg.np_tab == 0 {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let remaining = self.cfg.queue.len().saturating_sub(self.cfg.queue_idx.map(|i| i + 1).unwrap_or(0));
                        if remaining > 0 && ui.small_button("Clear").on_hover_text("Clear upcoming songs").clicked() {
                            self.queue_clear_upcoming();
                        }
                    });
                }
            });
            ui.add_space(8.0);
            if self.cfg.np_tab == 0 {
                self.np_queue(ui, &th, acc);
            } else {
                self.want_lyrics();
                self.np_lyrics(ui, &th, acc);
            }
        });
        self.note_card("NOW PLAYING", resp.response.rect, [1, 2, 2, 2]);
    }

    /// Up-next list: 48px rows, click to jump, drag to reorder, right-click for more.
    fn np_queue(&mut self, ui: &mut egui::Ui, th: &Theme, acc: Color32) {
        let start = self.cfg.queue_idx.map(|i| i + 1).unwrap_or(0);
        let total = self.cfg.queue.len();
        let n = total.saturating_sub(start);
        if n == 0 {
            ui.add_space(6.0);
            ui.label(RichText::new("Nothing queued").size(13.0 * th.font_scale).color(col(th.muted)));
            ui.label(RichText::new("Right-click a track to add it, or right-click a song.").size(11.5 * th.font_scale).color(col(th.muted)));
            return;
        }
        let row_h = 48.0;
        let mut jump: Option<usize> = None;
        let mut remove: Option<usize> = None;
        let mut to_top: Option<usize> = None;
        let mut rects: Vec<(usize, egui::Rect)> = Vec::new();
        let ctx = ui.ctx().clone();
        let pointer = ctx.input(|i| i.pointer.interact_pos());
        let dragging = self.q_drag;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, n, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for r in range {
                let qi = start + r;
                let Some(t) = self.cfg.queue.get(qi).cloned() else { continue };
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click_and_drag());
                rects.push((qi, rect));
                let p = ui.painter();
                let hov = resp.hovered() && dragging.is_none();
                let a = ctx.animate_bool_with_time(egui::Id::new(("qrow", qi, t.thumb_key())), hov, if th.motion { 0.12 } else { 0.0 });
                if a > 0.0 {
                    p.rect_filled(rect.shrink2(vec2(0.0, 1.0)), CornerRadius::ZERO, ui::with_alpha(col(th.surface2), 0.8 * a));
                    p.rect_filled(egui::Rect::from_min_size(rect.left_top() + vec2(0.0, 8.0), vec2(3.0 * a, row_h - 16.0)), CornerRadius::ZERO, acc);
                }
                let faded = dragging == Some(qi);
                let al = if faded { 0.3 } else { 1.0 };
                let tex = self.thumbs.get(&t);
                let art = egui::Rect::from_min_size(rect.min + vec2(10.0, 7.0), vec2(34.0, 34.0));
                let p = &p.with_clip_rect(rect);
                draw_art(p, th, art, tex.as_ref(), Some(&t));
                // text gets whatever width is left of the thumbnail and the grip, ending in an ellipsis
                let tw = (rect.width() - 54.0 - 24.0).max(40.0);
                let tc = ui::with_alpha(col(th.text), al);
                let mc = ui::with_alpha(col(th.muted), al);
                let g1 = ui::fit(p, &t.title, FontId::proportional(13.5 * th.font_scale), tc, tw, 1);
                let g2 = ui::fit(p, &t.artist, FontId::proportional(11.5 * th.font_scale), mc, tw, 1);
                p.galley(egui::pos2(rect.left() + 54.0, rect.center().y - 8.0 - g1.size().y / 2.0), g1, tc);
                p.galley(egui::pos2(rect.left() + 54.0, rect.center().y + 9.0 - g2.size().y / 2.0), g2, mc);
                if hov {
                    // grip dots
                    for dy in [-4.0f32, 0.0, 4.0] {
                        for dx in [-2.0f32, 2.0] {
                            p.circle_filled(egui::pos2(rect.right() - 12.0 + dx, rect.center().y + dy), 1.1, ui::with_alpha(col(th.muted), 0.8));
                        }
                    }
                }
                if resp.drag_started() {
                    self.q_drag = Some(qi);
                }
                if resp.clicked() {
                    jump = Some(qi);
                }
                resp.context_menu(|ui| {
                    if ui.button("Play now").clicked() {
                        jump = Some(qi);
                        ui.close();
                    }
                    if ui.button("Move to top").clicked() {
                        to_top = Some(qi);
                        ui.close();
                    }
                    if ui.button("Remove").clicked() {
                        remove = Some(qi);
                        ui.close();
                    }
                });
            }
        });
        // drag feedback + drop
        if let (Some(from), Some(pt)) = (self.q_drag, pointer) {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            let mut ins = start + n; // insertion slot (before this index)
            for (qi, r) in &rects {
                if pt.y < r.center().y {
                    ins = *qi;
                    break;
                }
            }
            if let Some((_, first)) = rects.first() {
                if pt.y < first.top() - 4.0 {
                    ins = rects[0].0;
                }
            }
            let line_y = rects.iter().find(|(qi, _)| *qi == ins).map(|(_, r)| r.top()).or_else(|| rects.last().map(|(_, r)| r.bottom()));
            if let Some(y) = line_y {
                let x0 = rects.first().map(|(_, r)| r.left()).unwrap_or(0.0);
                let x1 = rects.first().map(|(_, r)| r.right()).unwrap_or(0.0);
                let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("qdrop")));
                p.rect_filled(egui::Rect::from_min_max(egui::pos2(x0, y - 1.5), egui::pos2(x1, y + 1.5)), CornerRadius::ZERO, acc);
            }
            if let Some(t) = self.cfg.queue.get(from) {
                let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("qghost")));
                let g = egui::Rect::from_min_size(pt + vec2(12.0, -16.0), vec2(230.0, 34.0));
                p.rect_filled(g, CornerRadius::ZERO, ui::with_alpha(col(th.surface2), 0.96));
                p.rect_stroke(g, CornerRadius::ZERO, Stroke::new(1.0, acc), StrokeKind::Inside);
                let gg = ui::fit(&p, &t.title, FontId::proportional(13.0), Color32::WHITE, 205.0, 1);
                p.galley(g.left_center() + vec2(10.0, -gg.size().y / 2.0), gg, Color32::WHITE);
            }
            if ctx.input(|i| i.pointer.any_released()) {
                self.q_drag = None;
                let to = if ins > from { ins - 1 } else { ins };
                // the slot just after the playing song is the earliest valid target
                let to = to.max(start).min(total - 1);
                self.queue_move(from, to);
            }
            ctx.request_repaint();
        } else if self.q_drag.is_some() {
            self.q_drag = None;
        }
        if let Some(qi) = jump {
            self.cfg.queue_idx = Some(qi);
            self.start_index(qi);
            self.dirty = true;
        }
        if let Some(qi) = to_top {
            self.queue_move(qi, start);
        }
        if let Some(qi) = remove {
            if qi < self.cfg.queue.len() {
                self.cfg.queue.remove(qi);
                self.queue_changed();
            }
        }
    }

    pub(super) fn np_lyrics(&mut self, ui: &mut egui::Ui, th: &Theme, acc: Color32) {
        let Some(t) = self.current.clone() else {
            ui.label(RichText::new("Play something to see lyrics").color(col(th.muted)));
            return;
        };
        let key = format!("{}|{}", t.artist, t.title);
        match self.lyrics.get(&key).cloned() {
            None | Some(LyState::Loading) => {
                ui.ctx().request_repaint_after(Duration::from_millis(33));
                for i in 0..7 {
                    let w = ui.available_width() * [0.9, 0.7, 0.85, 0.55, 0.8, 0.65, 0.75][i];
                    ui::skeleton(ui, th, self.fx.time + i as f32 * 0.15, vec2(w, 14.0));
                    ui.add_space(6.0);
                }
            }
            Some(LyState::NotFound) => {
                ui.add_space(6.0);
                ui.label(RichText::new("No lyrics found").size(14.0 * th.font_scale).color(col(th.text)));
                ui.label(RichText::new("LRCLIB has nothing for this song yet.").size(12.0 * th.font_scale).color(col(th.muted)));
                if ui.small_button("Retry").clicked() {
                    self.lyrics.remove(&key);
                }
            }
            Some(LyState::Failed(e)) => {
                ui.label(RichText::new("Could not reach LRCLIB").color(col(th.text)));
                ui.label(RichText::new(e).size(11.0).color(col(th.muted)));
                if ui.small_button("Retry").clicked() {
                    self.lyrics.remove(&key);
                }
            }
            Some(LyState::Ready(ly)) => {
                if ly.instrumental && ly.synced.is_empty() && ly.plain.trim().is_empty() {
                    ui.label(RichText::new("Instrumental").size(14.0).color(col(th.muted)));
                    return;
                }
                if ly.synced.is_empty() {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        ui.label(RichText::new(&ly.plain).size(13.5 * th.font_scale).color(col(th.text)));
                    });
                    return;
                }
                let pos = self.display_pos();
                let cur = lyrics::current_line(&ly.synced, pos);
                let changed = cur != self.lyric_line;
                self.lyric_line = cur;
                let mut seek: Option<f32> = None;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.add_space(40.0);
                    for (i, (time, line)) in ly.synced.iter().enumerate() {
                        let is = Some(i) == cur;
                        let dist = cur.map(|c| (i as i32 - c as i32).unsigned_abs() as f32).unwrap_or(9.0);
                        let a = ctx_anim(ui, i, is, th.motion);
                        let size = (14.5 + 4.5 * a) * th.font_scale;
                        let c = if is { acc } else { ui::with_alpha(col(th.text), (0.62 - dist * 0.09).clamp(0.22, 0.62)) };
                        let text = if line.is_empty() { "· · ·" } else { line.as_str() };
                        let r = ui.add(egui::Label::new(RichText::new(text).size(size).color(c)).wrap().sense(Sense::click()));
                        if r.clicked() {
                            seek = Some(*time);
                        }
                        if is && changed {
                            ui.scroll_to_rect(r.rect.expand2(vec2(0.0, 60.0)), Some(Align::Center));
                        }
                        ui.add_space(8.0);
                    }
                    ui.add_space(80.0);
                });
                if let Some(s) = seek {
                    self.seek_to(s);
                }
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
        }
    }

    // ───────────────────────── fullscreen visualizer ─────────────────────────

    pub(super) fn set_fullscreen_viz(&mut self, ctx: &egui::Context, on: bool) {
        self.fs_viz = on;
        self.fs_last_move = Instant::now();
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
    }

    pub(super) fn cycle_viz(&mut self, d: i32) {
        let n = crate::viz2::STYLE_NAMES.len() as i32;
        let s = (self.cfg.theme.viz_style as i32 + d).rem_euclid(n);
        self.cfg.theme.viz_style = s as u8;
        self.dirty = true;
        self.toast(format!("Visualizer: {}", crate::viz2::STYLE_NAMES[s as usize]));
    }

    pub(super) fn ui_fullscreen(&mut self, ctx: &egui::Context) {
        if !self.fs_viz {
            return;
        }
        let th = self.cfg.theme.clone();
        let acc = col(self.fx.acc);
        let dark = col(self.fx.dark);
        let screen = ctx.content_rect();
        if ctx.input(|i| i.pointer.delta().length() > 0.5) {
            self.fs_last_move = Instant::now();
        }
        let idle = self.fs_last_move.elapsed() > Duration::from_secs(3);
        let cur = self.current.clone();
        let tex = cur.as_ref().and_then(|t| self.thumbs.get(t));
        let pos = self.display_pos();
        let dur = cur.as_ref().map(|t| t.duration).unwrap_or(0.0);
        let beat = self.fx.beat;
        let mut exit = false;
        let mut toggle = false;
        egui::Area::new(egui::Id::new("fsviz")).fixed_pos(screen.min).order(egui::Order::Foreground).show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 0.0, Color32::BLACK);
            ui::grad_rect(&p, rect, ui::with_alpha(dark, 1.0), Color32::BLACK);
            if let Some(b) = self.fx.bd_cur.as_ref() {
                let s = rect.width().max(rect.height()) * 1.15 * (1.0 + 0.012 * beat);
                p.image(b.id(), egui::Rect::from_center_size(rect.center(), vec2(s, s)), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::from_white_alpha(200));
            }
            ui::grad_rect(&p, rect, Color32::from_black_alpha(60), Color32::from_black_alpha(190));
            // big visualizer
            let area = egui::Rect::from_min_max(egui::pos2(rect.left() + rect.width() * 0.05, rect.top() + rect.height() * 0.30), egui::pos2(rect.right() - rect.width() * 0.05, rect.bottom() - rect.height() * 0.16));
            ui::spectrum(&p, &th, acc, area, &self.analyzer.bars, &self.analyzer.peaks);
            // cover + titles
            let cs = (rect.height() * 0.17).clamp(90.0, 190.0) * (1.0 + 0.04 * beat);
            let c = egui::Rect::from_min_size(egui::pos2(rect.left() + 48.0, rect.top() + 44.0), vec2(cs, cs));
            for i in 1..=4 {
                p.rect_filled(c.expand(i as f32 * 7.0), CornerRadius::ZERO, ui::with_alpha(acc, (0.06 + 0.06 * beat) * (5 - i) as f32 / 4.0));
            }
            draw_art(&p, &th, c, tex.as_ref(), cur.as_ref());
            ui::ticks(&p, c.expand(8.0), 14.0, Stroke::new(1.5, acc));
            if let Some(t) = &cur {
                let x = c.right() + 24.0;
                let g = ui::fit(&p, &t.title, FontId::proportional(cs * 0.26), Color32::WHITE, rect.right() - x - 60.0, 1);
                p.galley(egui::pos2(x, c.top() + cs * 0.12), g, Color32::WHITE);
                let sub = if t.is_yt() { t.artist.clone() } else { format!("{} · {}", t.artist, t.album) };
                let g2 = ui::fit(&p, &sub, FontId::proportional(cs * 0.15), ui::with_alpha(acc, 0.95), rect.right() - x - 60.0, 1);
                p.galley(egui::pos2(x, c.top() + cs * 0.52), g2, acc);
            }
            // progress
            let bar = egui::Rect::from_min_size(egui::pos2(rect.left() + 48.0, rect.bottom() - 54.0), vec2(rect.width() - 96.0, 4.0));
            p.rect_filled(bar, CornerRadius::ZERO, Color32::from_white_alpha(40));
            let f = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) } else { 0.0 };
            p.rect_filled(egui::Rect::from_min_size(bar.min, vec2(bar.width() * f, 4.0)), CornerRadius::ZERO, acc);
            ui::diamond(&p, egui::pos2(bar.left() + bar.width() * f, bar.center().y), 6.0 + 2.5 * beat, Color32::WHITE);
            let tf = FontId::monospace(13.0);
            p.text(egui::pos2(bar.left(), bar.bottom() + 8.0), Align2::LEFT_TOP, library::fmt_time(pos), tf.clone(), Color32::from_white_alpha(170));
            p.text(egui::pos2(bar.right(), bar.bottom() + 8.0), Align2::RIGHT_TOP, library::fmt_time(dur), tf, Color32::from_white_alpha(170));
            // hint (fades after 3 s idle)
            let ha = ctx.animate_bool_with_time(egui::Id::new("fshint"), !idle, 0.4);
            if ha > 0.0 {
                let name = crate::viz2::STYLE_NAMES[(th.viz_style as usize).min(crate::viz2::STYLE_NAMES.len() - 1)];
                p.text(egui::pos2(rect.right() - 28.0, rect.top() + 24.0), Align2::RIGHT_TOP, format!("{name}   ·   ←/→ style   ·   Space play/pause   ·   Esc exit"), FontId::proportional(13.0), Color32::from_white_alpha((150.0 * ha) as u8));
            }
            if resp.double_clicked() {
                exit = true;
            } else if resp.clicked() {
                toggle = true;
            }
            if idle {
                ctx.set_cursor_icon(egui::CursorIcon::None);
            }
        });
        // Esc exits here; F is handled once, in keys() - handling it here too made the same key press
        // switch fullscreen on and straight back off in the frame it was entered
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            exit = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
            self.cycle_viz(1);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
            self.cycle_viz(-1);
        }
        if toggle {
            self.toggle_play();
        }
        if exit {
            self.set_fullscreen_viz(ctx, false);
        }
        ctx.request_repaint_after(Duration::from_millis(16));
    }
}

fn ctx_anim(ui: &egui::Ui, i: usize, on: bool, motion: bool) -> f32 {
    ui.ctx().animate_bool_with_time(egui::Id::new(("lyr", i)), on, if motion { 0.25 } else { 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_index_follows_the_playing_song_when_items_move() {
        // playing index 2; move item 5 to slot 1 (before the playing song) -> playing shifts to 3
        assert_eq!(idx_after_move(Some(2), 5, 1), Some(3));
        // move something after the playing song around: unchanged
        assert_eq!(idx_after_move(Some(2), 4, 6), Some(2));
        // moving the playing song itself
        assert_eq!(idx_after_move(Some(2), 2, 7), Some(7));
        // item before moves to after
        assert_eq!(idx_after_move(Some(2), 0, 4), Some(1));
        assert_eq!(idx_after_move(None, 0, 4), None);
    }
}

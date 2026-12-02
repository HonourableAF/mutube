//! Albums and Artists views.

use super::*;

impl App {
    pub(super) fn rebuild_groups(&mut self) {
        let (a, b) = groups::build(&self.library);
        self.albums = a;
        self.artists = b;
        self.album_open = None;
        self.artist_open = None;
    }

    fn album_tracks(&self, ai: usize) -> Vec<Track> {
        self.albums[ai].tracks.iter().map(|&i| self.library[i].clone()).collect()
    }

    fn play_album(&mut self, ai: usize, shuffle: bool) {
        let tracks = self.album_tracks(ai);
        if tracks.is_empty() {
            return;
        }
        self.cfg.shuffle = shuffle;
        let start = if shuffle { (self.rand() % tracks.len() as u64) as usize } else { 0 };
        self.play_list(tracks, start);
    }

    fn album_act(&mut self, ai: usize, act: u8) {
        match act {
            0 => self.album_open = Some(ai),
            1 => self.play_album(ai, false),
            2 => self.play_album(ai, true),
            _ => {
                let t = self.album_tracks(ai);
                let n = t.len();
                self.cfg.queue.extend(t);
                self.dirty = true;
                self.toast(format!("Queued {n} tracks"));
            }
        }
    }

    /// Grid of album cards for the given albums (indices). Virtualized by rows.
    fn album_grid(&mut self, ui: &mut egui::Ui, idx: &[usize], id: &'static str) {
        let th = self.cfg.theme.clone();
        let acc = col(self.accent_rgb());
        let cur = self.current.clone();
        let gap = 22.0;
        let avail = ui.available_width() - 14.0;
        let cols = (((avail + gap) / (172.0 + gap)).floor() as usize).max(1);
        let w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor().clamp(130.0, 240.0);
        let row_h = w + 62.0 + 18.0;
        let rows = idx.len().div_ceil(cols);
        let mut pending: Option<(usize, u8)> = None;
        egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show_rows(ui, row_h, rows, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for r in range {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for c in 0..cols {
                        let k = r * cols + c;
                        if k >= idx.len() {
                            break;
                        }
                        let ai = idx[k];
                        let al = &self.albums[ai];
                        let first = &self.library[al.tracks[0]];
                        let is_cur = cur.as_ref().map(|t| al.tracks.iter().any(|&i| self.library[i].same(t))).unwrap_or(false);
                        if let Some(a) = ui::album_card(ui, &th, acc, &mut self.thumbs, first, &al.name, &al.artist, al.tracks.len(), w, is_cur) {
                            pending = Some((ai, a));
                        }
                    }
                });
                ui.add_space(18.0);
            }
        });
        if let Some((ai, a)) = pending {
            self.album_act(ai, a);
        }
    }

    pub(super) fn ui_albums(&mut self, ui: &mut egui::Ui) {
        if let Some(ai) = self.album_open.filter(|&i| i < self.albums.len()) {
            self.ui_album_detail(ui, ai);
            return;
        }
        let th = self.cfg.theme.clone();
        let n = self.albums.len();
        self.header(ui, "Albums", &format!("{n} albums"));
        if n == 0 {
            ui.label(RichText::new("No albums yet. Add a music folder in Settings, then rescan.").color(col(th.muted)));
            return;
        }
        ui.add(egui::TextEdit::singleline(&mut self.album_filter).hint_text("filter albums / artists").desired_width(300.0));
        ui.add_space(8.0);
        let f = self.album_filter.to_lowercase();
        let idx: Vec<usize> = (0..n)
            .filter(|&i| f.is_empty() || self.albums[i].name.to_lowercase().contains(&f) || self.albums[i].artist.to_lowercase().contains(&f))
            .collect();
        self.album_grid(ui, &idx, "album_grid");
    }

    fn ui_album_detail(&mut self, ui: &mut egui::Ui, ai: usize) {
        let th = self.cfg.theme.clone();
        let acc = col(self.accent_rgb());
        let playing = self.has_audio && !self.paused;
        if ui.button("< Albums").clicked() {
            self.album_open = None;
            return;
        }
        ui.add_space(8.0);
        let (name, artist, n, dur, first) = {
            let a = &self.albums[ai];
            (a.name.clone(), a.artist.clone(), a.tracks.len(), a.duration, self.library[a.tracks[0]].clone())
        };
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(180.0, 180.0), Sense::hover());
            let tex = self.thumbs.get(&first);
            draw_art(ui.painter(), &th, acc, rect, tex.as_ref(), Some(&first));
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.add_space(8.0);
                ui.add(egui::Label::new(RichText::new(&name).size(28.0 * th.font_scale)).wrap());
                ui.label(RichText::new(&artist).size(16.0 * th.font_scale).color(acc));
                ui.label(RichText::new(format!("{n} tracks  -  {} min", (dur / 60.0).round() as i64)).small().color(col(th.muted)));
                ui.add_space(14.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Play").clicked() {
                        self.play_album(ai, false);
                    }
                    if ui.button("Shuffle").clicked() {
                        self.play_album(ai, true);
                    }
                    if ui.button("Add to queue").clicked() {
                        self.album_act(ai, 3);
                    }
                    if ui.button("Save as playlist").clicked() {
                        let tracks = self.album_tracks(ai);
                        self.cfg.playlists.push(Playlist { name: name.clone(), tracks });
                        self.dirty = true;
                        self.toast(format!("Saved \u{201c}{name}\u{201d}"));
                    }
                });
            });
        });
        ui.add_space(14.0);

        let pls: Vec<String> = self.cfg.playlists.iter().map(|p| p.name.clone()).collect();
        let cur = self.current.clone();
        let mut pending: Option<(RowAct, usize)> = None;
        egui::ScrollArea::vertical().id_salt("album_tracks").auto_shrink([false, false]).show_rows(ui, 56.0, n, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for r in range {
                let t = &self.library[self.albums[ai].tracks[r]];
                let is_cur = cur.as_ref().map(|c| c.same(t)).unwrap_or(false);
                let num = if t.no > 0 { t.no as usize } else { r + 1 };
                if let Some(a) = track_row(ui, &th, acc, &mut self.thumbs, t, is_cur, playing, &pls, RowMode::Library, Some(num)) {
                    pending = Some((a, r));
                }
            }
        });
        if let Some((act, r)) = pending {
            let t = self.library[self.albums[ai].tracks[r]].clone();
            if !self.common_act(&act, &t) {
                if let RowAct::Play = act {
                    let tracks = self.album_tracks(ai);
                    self.play_list(tracks, r);
                }
            }
        }
    }

    pub(super) fn ui_artists(&mut self, ui: &mut egui::Ui) {
        if let Some(ai) = self.artist_open.filter(|&i| i < self.artists.len()) {
            self.ui_artist_detail(ui, ai);
            return;
        }
        let th = self.cfg.theme.clone();
        let acc = col(self.accent_rgb());
        let n = self.artists.len();
        self.header(ui, "Artists", &format!("{n} artists"));
        if n == 0 {
            ui.label(RichText::new("No artists yet. Add a music folder in Settings, then rescan.").color(col(th.muted)));
            return;
        }
        ui.add(egui::TextEdit::singleline(&mut self.album_filter).hint_text("filter artists").desired_width(300.0));
        ui.add_space(8.0);
        let f = self.album_filter.to_lowercase();
        let idx: Vec<usize> = (0..n).filter(|&i| f.is_empty() || self.artists[i].name.to_lowercase().contains(&f)).collect();
        let mut open: Option<usize> = None;
        egui::ScrollArea::vertical().id_salt("artist_list").auto_shrink([false, false]).show_rows(ui, 60.0, idx.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for k in range {
                let ai = idx[k];
                let ar = &self.artists[ai];
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::click());
                let p = ui.painter_at(rect);
                let ht = ui.ctx().animate_bool_with_time(resp.id.with("ar"), resp.hovered(), 0.12);
                if ht > 0.0 {
                    p.rect_filled(rect.shrink2(vec2(0.0, 1.0)), CornerRadius::ZERO, col(theme::mix(th.bg, th.surface2, 0.7 * ht)));
                }
                let first = &self.library[ar.tracks[0]];
                let art = egui::Rect::from_min_size(rect.min + vec2(12.0, 8.0), vec2(44.0, 44.0));
                let tex = self.thumbs.get(first);
                draw_art(&p, &th, acc, art, tex.as_ref(), Some(first));
                let g = ui::fit(&p, &ar.name, FontId::proportional(15.5 * th.font_scale), col(th.text), rect.width() - 160.0, 1);
                p.galley(egui::pos2(art.right() + 16.0, rect.top() + 12.0), g, col(th.text));
                p.text(
                    egui::pos2(art.right() + 16.0, rect.top() + 36.0),
                    Align2::LEFT_TOP,
                    format!("{} albums  -  {} songs", ar.albums.len(), ar.tracks.len()),
                    FontId::proportional(12.0 * th.font_scale),
                    col(th.muted),
                );
                if resp.clicked() {
                    open = Some(ai);
                }
            }
        });
        if let Some(a) = open {
            self.artist_open = Some(a);
        }
    }

    fn ui_artist_detail(&mut self, ui: &mut egui::Ui, ai: usize) {
        let th = self.cfg.theme.clone();
        let acc = col(self.accent_rgb());
        if ui.button("< Artists").clicked() {
            self.artist_open = None;
            return;
        }
        ui.add_space(8.0);
        let (name, n_songs, albums) = {
            let a = &self.artists[ai];
            (a.name.clone(), a.tracks.len(), a.albums.clone())
        };
        ui.label(RichText::new(&name).size(30.0 * th.font_scale));
        ui.label(RichText::new(format!("{} albums  -  {n_songs} songs", albums.len())).small().color(col(th.muted)));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let songs = |app: &App| -> Vec<Track> {
                // in album order so it plays like a discography
                let mut out = Vec::new();
                for &al in &app.artists[ai].albums {
                    for &ti in &app.albums[al].tracks {
                        if app.library[ti].artist.eq_ignore_ascii_case(&app.artists[ai].name) {
                            out.push(app.library[ti].clone());
                        }
                    }
                }
                out
            };
            if ui.button("Play all").clicked() {
                let t = songs(self);
                self.cfg.shuffle = false;
                self.play_list(t, 0);
            }
            if ui.button("Shuffle").clicked() {
                let t = songs(self);
                if !t.is_empty() {
                    self.cfg.shuffle = true;
                    let s = (self.rand() % t.len() as u64) as usize;
                    self.play_list(t, s);
                }
            }
        });
        ui.add_space(16.0);
        ui.label(RichText::new("ALBUMS").small().color(col(th.muted)));
        ui.add_space(6.0);
        let _ = acc;
        self.album_grid(ui, &albums, "artist_albums");
        // jump from an artist's album into the album view
        if let Some(a) = self.album_open.take() {
            self.tab = Tab::Albums;
            self.album_open = Some(a);
        }
    }
}

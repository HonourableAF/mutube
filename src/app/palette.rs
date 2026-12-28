//! Command palette (Ctrl+K): search songs, albums, artists, playlists, run commands, search YouTube.

use super::*;

#[derive(Clone, Copy)]
pub(super) enum PAct {
    PlayPause,
    Next,
    Prev,
    Shuffle,
    Repeat,
    Autoplay,
    Viz,
    CycleViz,
    LookClassic,
    LookTerminal,
    LookBoxed,
    LookOriginal,
    Panel,
    Rescan,
    Eq,
    Level,
    ClearQueue,
    ClearUpcoming,
    Radio,
    Keep,
    Fullscreen,
    Like,
    SleepOff,
    Sleep15,
    Sleep30,
    Sleep60,
    Sleep90,
    Goto(Tab),
}

#[derive(Clone)]
pub(super) enum PItem {
    Action(&'static str, PAct),
    Track(usize),
    Album(usize),
    Artist(usize),
    Playlist(usize),
    Recent(usize),
    Yt(String),
}

fn actions() -> Vec<(&'static str, PAct)> {
    vec![
        ("Play / pause", PAct::PlayPause),
        ("Next track", PAct::Next),
        ("Previous track", PAct::Prev),
        ("Toggle shuffle", PAct::Shuffle),
        ("Cycle repeat", PAct::Repeat),
        ("Toggle autoplay", PAct::Autoplay),
        ("Toggle visualizer", PAct::Viz),
        ("Cycle visualizer style", PAct::CycleViz),
        ("Toggle side panel", PAct::Panel),
        ("Toggle equalizer", PAct::Eq),
        ("Toggle volume levelling", PAct::Level),
        ("Like current song", PAct::Like),
        ("Radio from current song", PAct::Radio),
        ("Clear upcoming songs", PAct::ClearUpcoming),
        ("Keep current song offline", PAct::Keep),
        ("Fullscreen visualizer", PAct::Fullscreen),
        ("Look: Classic player", PAct::LookClassic),
        ("Look: Terminal", PAct::LookTerminal),
        ("Look: Boxed cards", PAct::LookBoxed),
        ("Look: Original", PAct::LookOriginal),
        ("Clear queue", PAct::ClearQueue),
        ("Sleep timer off", PAct::SleepOff),
        ("Sleep in 15 minutes", PAct::Sleep15),
        ("Sleep in 30 minutes", PAct::Sleep30),
        ("Sleep in 60 minutes", PAct::Sleep60),
        ("Sleep in 90 minutes", PAct::Sleep90),
        ("Rescan music folders", PAct::Rescan),
        ("Go to Library", PAct::Goto(Tab::Library)),
        ("Go to Albums", PAct::Goto(Tab::Albums)),
        ("Go to Artists", PAct::Goto(Tab::Artists)),
        ("Go to YouTube", PAct::Goto(Tab::YouTube)),
        ("Go to Playlists", PAct::Goto(Tab::Playlists)),
        ("Go to Queue", PAct::Goto(Tab::Queue)),
        ("Go to Sound", PAct::Goto(Tab::Sound)),
        ("Go to Settings", PAct::Goto(Tab::Settings)),
    ]
}

fn label(item: &PItem, lib: &[Track], albums: &[Album], artists: &[Artist], pls: &[Playlist], recent: &[Track]) -> (String, String, &'static str) {
    match item {
        PItem::Action(l, _) => (l.to_string(), String::new(), "ACTION"),
        PItem::Track(i) => (lib[*i].title.clone(), lib[*i].artist.clone(), "SONG"),
        PItem::Album(i) => (albums[*i].name.clone(), albums[*i].artist.clone(), "ALBUM"),
        PItem::Artist(i) => (artists[*i].name.clone(), format!("{} songs", artists[*i].tracks.len()), "ARTIST"),
        PItem::Playlist(i) => (pls[*i].name.clone(), format!("{} songs", pls[*i].tracks.len()), "PLAYLIST"),
        PItem::Recent(i) => (recent[*i].title.clone(), recent[*i].artist.clone(), "RECENT"),
        PItem::Yt(q) => (format!("Search YouTube for \u{201c}{q}\u{201d}"), String::new(), "YOUTUBE"),
    }
}

impl App {
    pub(super) fn open_palette(&mut self) {
        self.pal_open = true;
        self.pal_q.clear();
        self.pal_sel = 0;
        self.rebuild_palette();
    }

    pub(super) fn rebuild_palette(&mut self) {
        let raw = self.pal_q.trim().to_string();
        let mut items: Vec<PItem> = Vec::new();
        // prefix modes: > commands   @ artists   # albums   / YouTube
        let (mode, body) = match raw.chars().next() {
            Some(c @ ('>' | '@' | '#' | '/')) => (Some(c), raw[1..].trim().to_string()),
            _ => (None, raw.clone()),
        };
        let q = fuzzy::Query::new(&body);
        if q.is_empty() && mode.is_none() {
            items.extend((0..self.cfg.recent.len().min(6)).map(PItem::Recent));
            items.extend(actions().into_iter().take(8).map(|(l, a)| PItem::Action(l, a)));
            self.pal_items = items;
            return;
        }
        let acts = |q: &fuzzy::Query, n: usize| -> Vec<PItem> {
            let mut v: Vec<(i32, &'static str, PAct)> = actions().into_iter().filter_map(|(l, a)| fuzzy::score(q, &fuzzy::Fields::new(l, "", "")).or(q.is_empty().then_some(0)).map(|s| (s, l, a))).collect();
            v.sort_by(|a, b| b.0.cmp(&a.0));
            v.into_iter().take(n).map(|(_, l, a)| PItem::Action(l, a)).collect()
        };
        match mode {
            Some('>') => {
                self.pal_items = acts(&q, 30);
                return;
            }
            Some('/') => {
                self.pal_items = vec![PItem::Yt(body)];
                return;
            }
            Some('@') => {
                let f: Vec<fuzzy::Fields> = self.artists.iter().map(|a| fuzzy::Fields::new(&a.name, "", "")).collect();
                self.pal_items = fuzzy::search(&q, &f).into_iter().take(12).map(PItem::Artist).collect();
                return;
            }
            Some('#') => {
                let f: Vec<fuzzy::Fields> = self.albums.iter().map(|a| fuzzy::Fields::new(&a.name, &a.artist, "")).collect();
                self.pal_items = fuzzy::search(&q, &f).into_iter().take(12).map(PItem::Album).collect();
                return;
            }
            _ => {}
        }
        if self.search_idx.len() != self.library.len() {
            self.search_idx = self.library.iter().map(|t| fuzzy::Fields::new(&t.title, &t.artist, &t.album)).collect();
        }
        let tracks: Vec<PItem> = fuzzy::search(&q, &self.search_idx).into_iter().take(8).map(PItem::Track).collect();
        let af: Vec<fuzzy::Fields> = self.albums.iter().map(|a| fuzzy::Fields::new(&a.name, &a.artist, "")).collect();
        let albums: Vec<PItem> = fuzzy::search(&q, &af).into_iter().take(4).map(PItem::Album).collect();
        let rf: Vec<fuzzy::Fields> = self.artists.iter().map(|a| fuzzy::Fields::new(&a.name, "", "")).collect();
        let artists: Vec<PItem> = fuzzy::search(&q, &rf).into_iter().take(4).map(PItem::Artist).collect();
        let lq = body.to_lowercase();
        let name_hit = self.albums.iter().any(|a| a.name.to_lowercase().starts_with(&lq)) || self.artists.iter().any(|a| a.name.to_lowercase().starts_with(&lq));
        if name_hit {
            items.extend(albums);
            items.extend(artists);
            items.extend(tracks);
        } else {
            items.extend(tracks);
            items.extend(albums);
            items.extend(artists);
        }
        let pf: Vec<fuzzy::Fields> = self.cfg.playlists.iter().map(|p| fuzzy::Fields::new(&p.name, "", "")).collect();
        items.extend(fuzzy::search(&q, &pf).into_iter().take(3).map(PItem::Playlist));
        items.extend(acts(&q, 5));
        items.push(PItem::Yt(body));
        self.pal_items = items;
    }

    /// Insert tracks after the current song (`next`) or at the end of the queue.
    fn queue_tracks(&mut self, tracks: Vec<Track>, next: bool) {
        if tracks.is_empty() {
            return;
        }
        let n = tracks.len();
        let at = if next { self.cfg.queue_idx.map(|i| i + 1).unwrap_or(0).min(self.cfg.queue.len()) } else { self.cfg.queue.len() };
        for (k, t) in tracks.into_iter().enumerate() {
            self.cfg.queue.insert(at + k, t);
        }
        self.toast(if next { format!("Playing next: {n} song(s)") } else { format!("Added {n} song(s) to the queue") });
        self.queue_changed();
    }

    fn item_tracks(&self, item: &PItem) -> Vec<Track> {
        match item {
            PItem::Track(i) => vec![self.library[*i].clone()],
            PItem::Recent(i) => self.cfg.recent.get(*i).cloned().into_iter().collect(),
            PItem::Album(i) => self.albums[*i].tracks.iter().map(|&x| self.library[x].clone()).collect(),
            PItem::Artist(i) => self.artists[*i].tracks.iter().map(|&x| self.library[x].clone()).collect(),
            PItem::Playlist(i) => self.cfg.playlists[*i].tracks.clone(),
            _ => Vec::new(),
        }
    }

    fn run_action(&mut self, a: PAct) {
        match a {
            PAct::PlayPause => self.toggle_play(),
            PAct::Next => self.advance(false),
            PAct::Prev => self.prev(),
            PAct::Shuffle => {
                self.cfg.shuffle = !self.cfg.shuffle;
                self.dirty = true;
            }
            PAct::Repeat => {
                self.cfg.repeat = self.cfg.repeat.next();
                self.dirty = true;
            }
            PAct::Autoplay => {
                self.cfg.autoplay = !self.cfg.autoplay;
                self.dirty = true;
                if self.cfg.autoplay {
                    self.maybe_radio();
                }
            }
            PAct::Viz => {
                self.cfg.theme.show_viz = !self.cfg.theme.show_viz;
                self.dirty = true;
            }
            PAct::CycleViz => self.cycle_viz(1),
            PAct::Panel => {
                self.cfg.show_np = !self.cfg.show_np;
                self.dirty = true;
            }
            PAct::Rescan => self.start_scan(),
            PAct::Eq => {
                self.cfg.eq.on = !self.cfg.eq.on;
                self.push_dsp();
                self.dirty = true;
            }
            PAct::Level => {
                self.cfg.eq.level = !self.cfg.eq.level;
                self.push_dsp();
                self.dirty = true;
            }
            PAct::ClearUpcoming => self.queue_clear_upcoming(),
            PAct::Radio => {
                self.queue_clear_upcoming();
                self.radio_force = true;
                self.radio_busy = false;
                self.maybe_radio();
                self.toast("Starting radio…");
            }
            PAct::Keep => {
                if let Some(id) = self.current.as_ref().and_then(|t| t.yt_id().map(|s| s.to_string())) {
                    if !self.is_kept(&id) {
                        self.toggle_keep(&id);
                    }
                } else {
                    self.toast("Only YouTube songs need keeping - local files are already offline");
                }
            }
            PAct::Fullscreen => {
                let ctx = self.ctx.clone();
                self.set_fullscreen_viz(&ctx, true);
            }
            PAct::LookClassic => self.set_look(Look::Classic),
            PAct::LookTerminal => self.set_look(Look::Terminal),
            PAct::LookBoxed => self.set_look(Look::Boxed),
            PAct::LookOriginal => self.set_look(Look::Original),
            PAct::ClearQueue => {
                self.cfg.queue.clear();
                self.cfg.queue_idx = None;
                self.dirty = true;
            }
            PAct::Like => {
                if let Some(t) = self.current.clone() {
                    self.add_to_playlist(0, t);
                }
            }
            PAct::SleepOff => self.set_sleep_timer(0),
            PAct::Sleep15 => self.set_sleep_timer(15),
            PAct::Sleep30 => self.set_sleep_timer(30),
            PAct::Sleep60 => self.set_sleep_timer(60),
            PAct::Sleep90 => self.set_sleep_timer(90),
            PAct::Goto(t) => self.tab = t,
        }
    }

    fn run_palette(&mut self, i: usize, mode: u8) {
        let Some(item) = self.pal_items.get(i).cloned() else { return };
        self.pal_open = false;
        if mode != 0 {
            // Shift+Enter = add to queue, Alt+Enter = play next
            let tracks = self.item_tracks(&item);
            if !tracks.is_empty() {
                self.queue_tracks(tracks, mode == 2);
                return;
            }
        }
        match item {
            PItem::Recent(ri) => {
                if let Some(t) = self.cfg.recent.get(ri).cloned() {
                    self.play_list(vec![t], 0);
                }
            }
            PItem::Action(_, a) => self.run_action(a),
            PItem::Track(ti) => {
                // play it inside its album so the rest of the album follows
                if let Some(al) = self.albums.iter().find(|a| a.tracks.contains(&ti)) {
                    let start = al.tracks.iter().position(|&x| x == ti).unwrap_or(0);
                    let tracks: Vec<Track> = al.tracks.iter().map(|&x| self.library[x].clone()).collect();
                    self.play_list(tracks, start);
                } else {
                    let t = self.library[ti].clone();
                    self.play_list(vec![t], 0);
                }
            }
            PItem::Album(ai) => {
                self.tab = Tab::Albums;
                self.album_open = Some(ai);
            }
            PItem::Artist(ai) => {
                self.tab = Tab::Artists;
                self.artist_open = Some(ai);
            }
            PItem::Playlist(pi) => {
                self.tab = Tab::Playlists;
                self.pl_sel = pi;
            }
            PItem::Yt(q) => {
                self.tab = Tab::YouTube;
                self.yt_query = q;
                self.yt_search();
            }
        }
    }

    pub(super) fn ui_palette(&mut self, ctx: &egui::Context) {
        if !self.pal_open {
            return;
        }
        let th = self.cfg.theme.clone();
        let acc = col(self.accent_rgb());
        let screen = ctx.content_rect();
        ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::unique("pal_bg")))
            .rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(150));

        let (down, up, enter, esc, mode) = ctx.input_mut(|i| {
            let down = i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) | i.consume_key(egui::Modifiers::CTRL, Key::N) | i.consume_key(egui::Modifiers::CTRL, Key::J);
            let up = i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) | i.consume_key(egui::Modifiers::CTRL, Key::P) | i.consume_key(egui::Modifiers::CTRL, Key::K);
            let (e0, e1, e2) = (i.consume_key(egui::Modifiers::NONE, Key::Enter), i.consume_key(egui::Modifiers::SHIFT, Key::Enter), i.consume_key(egui::Modifiers::ALT, Key::Enter));
            (down, up, e0 | e1 | e2, i.consume_key(egui::Modifiers::NONE, Key::Escape), if e1 { 1u8 } else if e2 { 2 } else { 0 })
        });
        if esc {
            self.pal_open = false;
            return;
        }
        let n = self.pal_items.len();
        let mut moved = false;
        if down && n > 0 {
            self.pal_sel = (self.pal_sel + 1).min(n - 1);
            moved = true;
        }
        if up {
            self.pal_sel = self.pal_sel.saturating_sub(1);
            moved = true;
        }
        let mut run: Option<usize> = if enter && n > 0 { Some(self.pal_sel.min(n - 1)) } else { None };
        let mut click_run = false;
        let mut query_changed = false;
        let sel = self.pal_sel;
        let mut hover_sel: Option<usize> = None;

        egui::Area::new(egui::Id::unique("pal"))
            .anchor(Align2::CENTER_TOP, vec2(0.0, screen.height() * 0.15))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let pal_frame = Frame::new()
                    .fill(col(th.surface))
                    .stroke(Stroke::new(if th.tui { 2.0 } else { 1.0 }, col(theme::mix(th.border, ui::rgb_of(acc), 0.45))))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                    ui.set_width(900.0);
                    {
                        // accent hairline across the top edge
                        let r = ui.max_rect().expand(14.0);
                        ui::grad_h(&ui.painter().with_clip_rect(r.expand(2.0)), egui::Rect::from_min_size(r.min, vec2(r.width(), 2.0)), acc, ui::with_alpha(acc, 0.0));
                    }
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.pal_q)
                            .hint_text("Fuzzy search   >command   @artist   #album   /youtube")
                            .desired_width(f32::INFINITY)
                            .font(egui::TextStyle::Heading),
                    );
                    r.request_focus();
                    query_changed = r.changed();
                    ui.add_space(8.0);
                    ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(vec2(600.0, 430.0), Layout::top_down(Align::Min), |ui| {
                    egui::ScrollArea::vertical().max_height(420.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (i, item) in self.pal_items.iter().enumerate() {
                            let (main, sub, kind) = label(item, &self.library, &self.albums, &self.artists, &self.cfg.playlists, &self.cfg.recent);
                            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                            let p = ui.painter_at(rect);
                            if i == sel {
                                ui::grad_h(&p, rect, ui::with_alpha(acc, 0.24), ui::with_alpha(acc, 0.02));
                                p.rect_filled(egui::Rect::from_min_size(rect.min, vec2(3.0, rect.height())), CornerRadius::ZERO, acc);
                                if moved {
                                    resp.scroll_to_me(None);
                                }
                            }
                            let tcol = col(th.text);
                            let g = ui::fit(&p, &main, FontId::proportional(15.0 * th.font_scale), tcol, rect.width() * 0.55, 1);
                            let gw = g.size().x;
                            p.galley(egui::pos2(rect.left() + 16.0, rect.center().y - g.size().y / 2.0), g, tcol);
                            if !sub.is_empty() {
                                let sg = ui::fit(&p, &sub, FontId::proportional(12.5 * th.font_scale), col(th.muted), rect.width() * 0.3, 1);
                                p.galley(egui::pos2(rect.left() + 28.0 + gw, rect.center().y - sg.size().y / 2.0), sg, col(th.muted));
                            }
                            {
                                // kind tag: sharp outlined chip
                                let kc = if i == sel { acc } else { col(th.muted) };
                                let kg = p.layout_no_wrap(kind.to_string(), FontId::monospace(9.0 * th.font_scale), kc);
                                let kw = kg.size().x + 12.0;
                                let kr = egui::Rect::from_center_size(egui::pos2(rect.right() - 12.0 - kw / 2.0, rect.center().y), vec2(kw, 16.0));
                                p.rect_stroke(kr, CornerRadius::ZERO, Stroke::new(1.0, ui::with_alpha(kc, 0.5)), StrokeKind::Inside);
                                p.galley(egui::pos2(kr.center().x - kg.size().x / 2.0, kr.center().y - kg.size().y / 2.0), kg, kc);
                            }
                            if resp.hovered() && ui.input(|i| i.pointer.delta().length() > 0.0) {
                                hover_sel = Some(i);
                            }
                            if resp.clicked() {
                                run = Some(i);
                                click_run = true;
                            }
                        }
                    });
                    });
                    ui.add_space(8.0);
                    ui.allocate_ui_with_layout(vec2(272.0, 430.0), Layout::top_down(Align::Min), |ui| {
                        if let Some(item) = self.pal_items.get(sel).cloned() {
                            self.palette_preview(ui, &th, acc, &item);
                        }
                    });
                    });
                    ui.add_space(4.0);
                    ui.label(RichText::new("Enter run   Shift+Enter add to queue   Alt+Enter play next   Ctrl+N/P move   Esc close").small().color(col(th.muted)));
                });
                if th.tui {
                    // neon edge, and a legend on the top border like the other boxes
                    let b = pal_frame.response.rect;
                    ui::glow_ring(ui.painter(), b, acc, th.glow_a());
                    let font = FontId::monospace(10.0 * th.font_scale);
                    let g = ui.painter().layout_no_wrap("COMMAND".to_string(), font.clone(), acc);
                    let at = egui::pos2(b.left() + 14.0, b.top());
                    ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(at.x - 5.0, at.y - g.size().y / 2.0 - 1.0), vec2(g.size().x + 10.0, g.size().y + 2.0)), CornerRadius::ZERO, col(th.bg));
                    ui::glow_text(ui.painter(), at, Align2::LEFT_CENTER, "COMMAND", font, acc, th.glow_a());
                }
            });
        if let Some(h) = hover_sel {
            self.pal_sel = h;
        }
        if query_changed {
            self.rebuild_palette();
            self.pal_sel = 0;
        }
        if let Some(i) = run {
            self.run_palette(i, if click_run { 0 } else { mode });
        }
    }

    /// Inline preview of the highlighted result: cover + details / tracklist.
    fn palette_preview(&mut self, ui: &mut egui::Ui, th: &Theme, _acc: Color32, item: &PItem) {
        let tracks = self.item_tracks(item);
        let (title, sub): (String, String) = match item {
            PItem::Track(i) => (self.library[*i].title.clone(), format!("{}  -  {}", self.library[*i].artist, self.library[*i].album)),
            PItem::Recent(i) => self.cfg.recent.get(*i).map(|t| (t.title.clone(), t.artist.clone())).unwrap_or_default(),
            PItem::Album(i) => (self.albums[*i].name.clone(), self.albums[*i].artist.clone()),
            PItem::Artist(i) => (self.artists[*i].name.clone(), format!("{} songs", self.artists[*i].tracks.len())),
            PItem::Playlist(i) => (self.cfg.playlists[*i].name.clone(), format!("{} songs", self.cfg.playlists[*i].tracks.len())),
            PItem::Action(l, _) => (l.to_string(), "Press Enter to run".into()),
            PItem::Yt(q) => (format!("YouTube: {q}"), "Search songs and videos".into()),
        };
        if let Some(first) = tracks.first() {
            let w = ui.available_width().min(200.0);
            let (rect, _) = ui.allocate_exact_size(vec2(w, w), Sense::hover());
            let tex = self.thumbs.get(first);
            let mut who = first.clone();
            who.title = title.clone();
            draw_art(&ui.painter_at(rect), th, rect, tex.as_ref(), Some(&who));
            ui.add_space(8.0);
        }
        ui.add(egui::Label::new(RichText::new(title).size(15.0 * th.font_scale).strong().color(col(th.text))).truncate());
        ui.add(egui::Label::new(RichText::new(sub).size(12.0 * th.font_scale).color(col(th.muted))).truncate());
        if tracks.len() > 1 {
            ui.add_space(6.0);
            let total: f32 = tracks.iter().map(|t| t.duration).sum();
            ui.label(RichText::new(format!("{} songs  -  {}", tracks.len(), fmt_time(total))).size(11.0).color(col(th.muted)));
            for (k, t) in tracks.iter().take(7).enumerate() {
                ui.add(egui::Label::new(RichText::new(format!("{:>2}  {}", k + 1, t.title)).size(11.5 * th.font_scale).color(col(th.text))).truncate());
            }
            if tracks.len() > 7 {
                ui.label(RichText::new(format!("+ {} more", tracks.len() - 7)).size(11.0).color(col(th.muted)));
            }
        }
    }
}

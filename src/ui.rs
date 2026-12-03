//! Reusable widgets: artwork, track rows, hero panel + spectrum, sliders, transport icons.

use eframe::egui::{
    self, text::LayoutJob, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Painter, Pos2,
    Rect, Response, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui,
};

use crate::library::{fmt_time, Track};
use crate::theme::{col, mix, on_color, Rgb, Theme};
use crate::thumbs::Thumbs;

pub fn rgb_of(c: Color32) -> Rgb {
    [c.r(), c.g(), c.b()]
}

pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

// ───────────────────────── sharp-and-sexy drawing kit ─────────────────────────

/// Letter-spaced text (kickers, labels). `pos` is the left edge; returns the width drawn.
pub fn spaced(p: &Painter, pos: Pos2, center_y: bool, text: &str, font: FontId, color: Color32, tracking: f32) -> f32 {
    let galleys: Vec<_> = text.chars().map(|c| p.layout_no_wrap(c.to_string(), font.clone(), color)).collect();
    let total: f32 = galleys.iter().map(|g| g.size().x + tracking).sum::<f32>() - tracking;
    let mut x = pos.x;
    for g in galleys {
        let y = if center_y { pos.y - g.size().y / 2.0 } else { pos.y };
        let w = g.size().x;
        p.galley(Pos2::new(x, y), g, color);
        x += w + tracking;
    }
    total.max(0.0)
}

/// Four sharp corner brackets around `r` (a targeting-reticle look).
pub fn ticks(p: &Painter, r: Rect, len: f32, stroke: Stroke) {
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    for (cx, cy, dx, dy) in [(l, t, 1.0, 1.0), (rt, t, -1.0, 1.0), (l, b, 1.0, -1.0), (rt, b, -1.0, -1.0)] {
        p.line_segment([Pos2::new(cx, cy), Pos2::new(cx + dx * len, cy)], stroke);
        p.line_segment([Pos2::new(cx, cy), Pos2::new(cx, cy + dy * len)], stroke);
    }
}

/// A rectangle with two opposite corners (top-right, bottom-left) cut at 45 degrees.
pub fn chamfer(r: Rect, c: f32) -> Vec<Pos2> {
    let c = c.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    vec![
        Pos2::new(r.left(), r.top()),
        Pos2::new(r.right() - c, r.top()),
        Pos2::new(r.right(), r.top() + c),
        Pos2::new(r.right(), r.bottom()),
        Pos2::new(r.left() + c, r.bottom()),
        Pos2::new(r.left(), r.bottom() - c),
    ]
}

pub fn fill_chamfer(p: &Painter, r: Rect, c: f32, color: Color32) {
    p.add(Shape::convex_polygon(chamfer(r, c), color, Stroke::NONE));
}

pub fn diamond(p: &Painter, c: Pos2, r: f32, color: Color32) {
    p.add(Shape::convex_polygon(
        vec![Pos2::new(c.x, c.y - r), Pos2::new(c.x + r, c.y), Pos2::new(c.x, c.y + r), Pos2::new(c.x - r, c.y)],
        color,
        Stroke::NONE,
    ));
}

/// 1px horizontal hairline that fades out to the right.
pub fn fade_line(p: &Painter, from: Pos2, w: f32, color: Color32) {
    if w > 1.0 {
        grad_h(p, Rect::from_min_size(from, vec2(w, 1.0)), color, with_alpha(color, 0.0));
    }
}

/// Tiny keyboard-key box with a mono label. Returns its width.
pub fn keycap(p: &Painter, th: &Theme, left_center: Pos2, text: &str) -> f32 {
    let g = p.layout_no_wrap(text.to_string(), FontId::monospace(10.0 * th.font_scale), col(th.muted));
    let (w, h) = (g.size().x + 10.0, 16.0);
    let r = Rect::from_min_size(Pos2::new(left_center.x, left_center.y - h / 2.0), vec2(w, h));
    p.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, with_alpha(col(th.muted), 0.45)), StrokeKind::Inside);
    p.galley(Pos2::new(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, col(th.muted));
    w
}

/// Section label: accent square, letter-spaced mono caps, then a hairline that fades away.
pub fn section(ui: &mut Ui, th: &Theme, acc: Color32, text: &str) {
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(Rect::from_center_size(r.left_center() + vec2(2.0, 0.0), vec2(4.0, 4.0)), CornerRadius::ZERO, acc);
    let w = spaced(p, r.left_center() + vec2(14.0, 0.0), true, text, FontId::monospace(10.5 * th.font_scale), col(th.muted), 2.5);
    fade_line(p, Pos2::new(r.left() + 14.0 + w + 12.0, r.center().y), (r.width() - w - 26.0).max(0.0), with_alpha(col(th.border), 0.9));
    ui.add_space(4.0);
}

/// Major divider between page groups: accent tab + hairline fading away, with generous space around it.
pub fn divider(ui: &mut Ui, th: &Theme, acc: Color32) {
    ui.add_space(24.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(Rect::from_min_size(r.min, vec2(44.0, 2.0)), CornerRadius::ZERO, acc);
    grad_h(p, Rect::from_min_size(r.min + vec2(44.0, 0.5), vec2((r.width() - 44.0).max(0.0), 1.0)), col(th.border), with_alpha(col(th.border), 0.0));
    ui.add_space(14.0);
}

/// Shared row backdrop: faint separator, hover wash fading to the right, glowing "now playing" rail.
fn row_bg(p: &Painter, th: &Theme, acc: Color32, rect: Rect, ht: f32, is_cur: bool) {
    fade_line(p, Pos2::new(rect.left() + 16.0, rect.bottom() - 0.5), rect.width() - 16.0, with_alpha(col(th.border), 0.6));
    let inner = rect.shrink2(vec2(0.0, 1.0));
    if ht > 0.0 {
        grad_h(p, inner, with_alpha(col(th.surface2), 0.95 * ht), with_alpha(col(th.surface2), 0.10 * ht));
        if !is_cur {
            p.rect_filled(Rect::from_min_size(rect.min, vec2(2.0, rect.height())), CornerRadius::ZERO, with_alpha(acc, 0.55 * ht));
        }
    }
    if is_cur {
        grad_h(p, inner, with_alpha(acc, 0.20), with_alpha(acc, 0.0));
        grad_h(p, Rect::from_min_size(rect.min, vec2(14.0, rect.height())), with_alpha(acc, 0.30), with_alpha(acc, 0.0));
        p.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), CornerRadius::ZERO, acc);
    }
}

fn hsv(h: f32, s: f32, v: f32) -> Color32 {
    let h = (h % 360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color32::from_rgb(((r + m) * 255.0) as u8, ((g + m) * 255.0) as u8, ((b + m) * 255.0) as u8)
}

/// Stable per-track seed + first letter (for the generated placeholder artwork).
fn seed_of(t: Option<&Track>) -> (u64, char) {
    use std::hash::{Hash, Hasher};
    let Some(t) = t else { return (7, ' ') };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    t.thumb_key().hash(&mut h);
    let ch = t
        .title
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().next().unwrap_or(c))
        .unwrap_or(' ');
    (h.finish(), ch)
}

pub fn grad_rect(p: &Painter, r: Rect, top: Color32, bottom: Color32) {
    if r.height() < 0.5 || r.width() < 0.5 {
        return;
    }
    let mut m = egui::Mesh::default();
    m.colored_vertex(r.left_top(), top);
    m.colored_vertex(r.right_top(), top);
    m.colored_vertex(r.right_bottom(), bottom);
    m.colored_vertex(r.left_bottom(), bottom);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

pub fn grad_h(p: &Painter, r: Rect, left: Color32, right: Color32) {
    if r.height() < 0.5 || r.width() < 0.5 {
        return;
    }
    let mut m = egui::Mesh::default();
    m.colored_vertex(r.left_top(), left);
    m.colored_vertex(r.right_top(), right);
    m.colored_vertex(r.right_bottom(), right);
    m.colored_vertex(r.left_bottom(), left);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

/// Cover-cropped artwork, or a generated gradient placeholder (unique per track) when there is none.
pub fn draw_art(p: &Painter, th: &Theme, _acc: Color32, rect: Rect, tex: Option<&TextureHandle>, who: Option<&Track>) {
    match tex {
        Some(t) => {
            let ts = t.size_vec2();
            let (ta, ra) = (ts.x / ts.y, rect.width() / rect.height());
            let uv = if ta > ra {
                let w = ra / ta;
                Rect::from_min_max(Pos2::new((1.0 - w) / 2.0, 0.0), Pos2::new((1.0 + w) / 2.0, 1.0))
            } else {
                let h = ta / ra;
                Rect::from_min_max(Pos2::new(0.0, (1.0 - h) / 2.0), Pos2::new(1.0, (1.0 + h) / 2.0))
            };
            p.add(egui::epaint::RectShape::filled(rect, CornerRadius::ZERO, Color32::WHITE).with_texture(t.id(), uv));
        }
        None => {
            let (seed, ch) = seed_of(who);
            let h1 = (seed % 360) as f32;
            let h2 = h1 + 25.0 + ((seed / 360) % 50) as f32;
            let c1 = hsv(h1, 0.50, 0.46);
            let c2 = hsv(h2, 0.60, 0.18);
            let mid = col(mix(rgb_of(c1), rgb_of(c2), 0.5));
            let mut m = egui::Mesh::default();
            m.colored_vertex(rect.left_top(), c1);
            m.colored_vertex(rect.right_top(), mid);
            m.colored_vertex(rect.right_bottom(), c2);
            m.colored_vertex(rect.left_bottom(), mid);
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            p.add(Shape::mesh(m));
            if ch != ' ' {
                p.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    ch.to_string(),
                    FontId::proportional(rect.width().min(rect.height()) * 0.46),
                    Color32::from_white_alpha(80),
                );
            }
        }
    }
    if rect.width() >= 28.0 {
        p.rect_stroke(rect, CornerRadius::ZERO, Stroke::new(1.0, Color32::from_white_alpha(22)), StrokeKind::Inside);
    }
    if th.border_w >= 2.0 {
        p.rect_stroke(rect, CornerRadius::ZERO, th.stroke(), StrokeKind::Inside);
    }
}

pub fn fit(p: &Painter, text: &str, font: FontId, color: Color32, w: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, w.max(10.0));
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = rows == 1; // multi-line titles wrap on words, single-line ones truncate
    p.layout_job(job)
}

#[derive(Clone, Copy, PartialEq)]
pub enum RowMode {
    Library,
    Playlist,
    Queue,
}

pub enum RowAct {
    Play,
    PlayNext,
    Enqueue,
    AddToPlaylist(usize),
    Remove,
    MoveUp,
    MoveDown,
    OpenWeb,
}

fn menu(resp: &Response, t: &Track, pls: &[String], mode: RowMode) -> Option<RowAct> {
    let mut act = None;
    resp.context_menu(|ui| {
        if ui.button("Play").clicked() {
            act = Some(RowAct::Play);
            ui.close();
        }
        if ui.button("Play next").clicked() {
            act = Some(RowAct::PlayNext);
            ui.close();
        }
        if ui.button("Add to queue").clicked() {
            act = Some(RowAct::Enqueue);
            ui.close();
        }
        if !pls.is_empty() {
            ui.menu_button("Add to playlist", |ui| {
                for (i, n) in pls.iter().enumerate() {
                    if ui.button(n).clicked() {
                        act = Some(RowAct::AddToPlaylist(i));
                        ui.close();
                    }
                }
            });
        }
        if mode != RowMode::Library && ui.button("Remove").clicked() {
            act = Some(RowAct::Remove);
            ui.close();
        }
        if mode == RowMode::Queue {
            if ui.button("Move up").clicked() {
                act = Some(RowAct::MoveUp);
                ui.close();
            }
            if ui.button("Move down").clicked() {
                act = Some(RowAct::MoveDown);
                ui.close();
            }
        }
        if t.is_yt() && ui.button("Open on YouTube").clicked() {
            act = Some(RowAct::OpenWeb);
            ui.close();
        }
    });
    act
}

/// Three tiny animated bars - "this one is playing".
pub fn eq_glyph(p: &Painter, c: Pos2, acc: Color32, t: f32, playing: bool) {
    for i in 0..3 {
        let h = if playing { 4.0 + 10.0 * ((t * (4.0 + i as f32 * 1.7) + i as f32 * 1.3).sin().abs()) } else { 5.0 };
        let x = c.x + (i as f32 - 1.0) * 5.0;
        p.rect_filled(Rect::from_min_max(Pos2::new(x - 1.5, c.y + 7.0 - h), Pos2::new(x + 1.5, c.y + 7.0)), CornerRadius::ZERO, acc);
    }
}

/// One track row (numbered). Painted by hand so it stays fast in virtualized lists.
#[allow(clippy::too_many_arguments)]
pub fn track_row(
    ui: &mut Ui,
    th: &Theme,
    acc: Color32,
    thumbs: &mut Thumbs,
    t: &Track,
    is_cur: bool,
    playing: bool,
    pls: &[String],
    mode: RowMode,
    num: Option<usize>,
) -> Option<RowAct> {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 56.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter_at(rect);
    let hov = resp.hovered();

    let ht = ui.ctx().animate_bool_with_time(resp.id.with("hov"), hov, 0.12);
    row_bg(&p, th, acc, rect, ht, is_cur);

    let tm = ui.input(|i| i.time) as f32;
    if is_cur {
        eq_glyph(&p, Pos2::new(rect.left() + 26.0, rect.center().y), acc, tm, playing);
    } else if let Some(n) = num {
        p.text(
            Pos2::new(rect.left() + 20.0, rect.center().y),
            Align2::LEFT_CENTER,
            format!("{n:02}"),
            FontId::monospace(11.5 * th.font_scale),
            col(th.muted),
        );
    }

    let art = Rect::from_min_size(rect.min + vec2(54.0, 8.0), vec2(40.0, 40.0));
    let tex = thumbs.get(t);
    draw_art(&p, th, acc, art, tex.as_ref(), Some(t));
    if is_cur {
        ticks(&p, art.expand(3.0), 5.0, Stroke::new(1.0, acc));
    }

    let tx = art.right() + 14.0;
    let text_w = rect.right() - tx - 84.0;
    let tcol = if is_cur { acc } else { col(th.text) };
    let title = fit(&p, &t.title, FontId::proportional(14.5 * th.font_scale), tcol, text_w, 1);
    p.galley(Pos2::new(tx, rect.top() + 10.0), title, tcol);
    let sub = if t.is_yt() { t.artist.clone() } else { format!("{} - {}", t.artist, t.album) };
    let subg = fit(&p, &sub, FontId::proportional(12.0 * th.font_scale), col(th.muted), text_w, 1);
    p.galley(Pos2::new(tx, rect.top() + 31.0), subg, col(th.muted));
    p.text(
        Pos2::new(rect.right() - 16.0, rect.center().y),
        Align2::RIGHT_CENTER,
        fmt_time(t.duration),
        FontId::monospace(12.0 * th.font_scale),
        col(th.muted),
    );

    let mut act = menu(&resp, t, pls, mode);
    if resp.clicked() {
        act = Some(RowAct::Play);
    }
    act
}

/// YouTube result row: 16:9 thumbnail on the left, title / channel on the right.
#[allow(clippy::too_many_arguments)]
pub fn yt_row(ui: &mut Ui, th: &Theme, acc: Color32, thumbs: &mut Thumbs, t: &Track, is_cur: bool, playing: bool, pls: &[String]) -> Option<RowAct> {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 88.0), Sense::click());
    let p = ui.painter_at(rect);
    let hov = resp.hovered();
    let ht = ui.ctx().animate_bool_with_time(resp.id.with("hov"), hov, 0.12);
    row_bg(&p, th, acc, rect, ht, is_cur);
    let art = Rect::from_min_size(rect.min + vec2(20.0, 10.0), vec2(124.0, 68.0));
    let tex = thumbs.get(t);
    draw_art(&p, th, acc, art, tex.as_ref(), Some(t));
    if is_cur {
        ticks(&p, art.expand(3.0), 6.0, Stroke::new(1.0, acc));
    }
    if hov {
        p.rect_filled(art, CornerRadius::ZERO, Color32::from_black_alpha(110));
        let c = art.center();
        let u = 13.0;
        p.add(Shape::convex_polygon(
            vec![Pos2::new(c.x - u * 0.7, c.y - u), Pos2::new(c.x + u * 1.1, c.y), Pos2::new(c.x - u * 0.7, c.y + u)],
            Color32::WHITE,
            Stroke::NONE,
        ));
    }
    if t.duration > 0.0 {
        let tag = Rect::from_min_size(Pos2::new(art.right() - 46.0, art.bottom() - 19.0), vec2(42.0, 15.0));
        p.rect_filled(tag, CornerRadius::ZERO, Color32::from_black_alpha(200));
        p.text(tag.center(), Align2::CENTER_CENTER, fmt_time(t.duration), FontId::monospace(11.0), Color32::WHITE);
    }
    let tx = art.right() + 16.0;
    let text_w = rect.right() - tx - 60.0;
    let tcol = if is_cur { acc } else { col(th.text) };
    let title = fit(&p, &t.title, FontId::proportional(14.5 * th.font_scale), tcol, text_w, 2);
    let h = title.size().y;
    p.galley(Pos2::new(tx, rect.top() + 14.0), title, tcol);
    let sub = fit(&p, &t.artist, FontId::proportional(12.0 * th.font_scale), col(th.muted), text_w, 1);
    p.galley(Pos2::new(tx, rect.top() + 18.0 + h), sub, col(th.muted));
    if is_cur {
        let tm = ui.input(|i| i.time) as f32;
        eq_glyph(&p, Pos2::new(rect.right() - 30.0, rect.center().y), acc, tm, playing);
    }

    let mut act = menu(&resp, t, pls, RowMode::Library);
    if resp.clicked() {
        act = Some(RowAct::Play);
    }
    act
}

/// The wordmark: a sharp accent square with a play cut-out + letter-spaced MUTUBE.
pub fn logo(ui: &mut Ui, th: &Theme, acc: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
    let p = ui.painter_at(rect.expand2(vec2(30.0, 0.0)));
    let m = Rect::from_min_size(rect.min + vec2(0.0, 22.0), vec2(28.0, 28.0));
    // soft square glow behind the mark
    for (grow, a) in [(10.0, 0.05), (6.0, 0.08), (3.0, 0.12)] {
        fill_chamfer(&p, m.expand(grow), 7.0 + grow * 0.6, with_alpha(acc, a));
    }
    fill_chamfer(&p, m, 7.0, acc);
    let c = m.center();
    let u = 7.0;
    p.add(Shape::convex_polygon(
        vec![Pos2::new(c.x - u * 0.6, c.y - u), Pos2::new(c.x + u, c.y), Pos2::new(c.x - u * 0.6, c.y + u)],
        on_color(rgb_of(acc)),
        Stroke::NONE,
    ));
    let font = FontId::monospace(19.0 * th.font_scale);
    let mut x = m.right() + 14.0;
    for (i, ch) in "MUTUBE".chars().enumerate() {
        let color = if i < 2 { col(th.text) } else { acc };
        p.text(Pos2::new(x, m.center().y), Align2::LEFT_CENTER, ch.to_string(), font.clone(), color);
        x += 15.5 * th.font_scale;
    }
}

// Slim horizontal slider with a gradient fill. `continuous` returns a value every frame while dragging;
// otherwise only on release/click (used for seeking).
thread_local! {
    static BEAT: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}

/// Beat pulse (0..1) for this frame; transport buttons read it to pulse in time with the music.
pub fn set_beat(b: f32) {
    BEAT.with(|c| c.set(b));
}

pub fn bar(ui: &mut Ui, th: &Theme, acc: Color32, frac: f32, size: egui::Vec2, continuous: bool) -> Option<f32> {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let mut shown = frac.clamp(0.0, 1.0);
    let mut out = None;
    // pointer position, with a fallback for the release frame of a click
    let ptr = resp.interact_pointer_pos().or_else(|| ui.input(|i| i.pointer.latest_pos()));
    let pos_frac = |_: &Response| ptr.map(|p| ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0));
    if resp.dragged() || resp.clicked() {
        if let Some(f) = pos_frac(&resp) {
            shown = f;
            if continuous {
                out = Some(f);
            }
        }
    }
    if !continuous && (resp.drag_stopped() || resp.clicked()) {
        out = pos_frac(&resp);
    }
    let p = ui.painter_at(rect.expand(8.0));
    // eased value: seeks and volume jumps glide instead of snapping; dragging stays immediate
    let shown = if th.motion && !resp.dragged() {
        ui.ctx().animate_value_with_time(resp.id.with("val"), shown, 0.10)
    } else {
        ui.ctx().animate_value_with_time(resp.id.with("val"), shown, 0.0)
    };
    let hv = ui.ctx().animate_bool_with_time(resp.id.with("bar"), resp.hovered() || resp.dragged(), 0.12);
    let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 2.0 + 2.0 * hv));
    p.rect_filled(track, CornerRadius::ZERO, col(mix(th.surface2, th.muted, 0.18)));
    let x = track.left() + track.width() * shown;
    let cy = track.center().y;
    let fill = Rect::from_min_max(track.min, Pos2::new(x, track.bottom()));
    if fill.width() > 0.5 {
        // soft bloom under the filled part, then the gradient itself
        p.rect_filled(fill.expand2(vec2(0.0, 3.0)), CornerRadius::ZERO, with_alpha(acc, 0.10 + 0.08 * hv));
        grad_h(&p, fill, col(mix(rgb_of(acc), th.bg, 0.6)), acc);
    }
    let grab = ui.ctx().animate_bool_with_time(resp.id.with("grab"), resp.dragged(), 0.16);
    // head: a bright tip that opens into a diamond on hover / drag
    p.rect_filled(Rect::from_center_size(Pos2::new(x, cy), vec2(2.0, 8.0)), CornerRadius::ZERO, with_alpha(col(th.text), 1.0 - hv));
    if hv > 0.0 {
        diamond(&p, Pos2::new(x, cy), 3.5 + 3.0 * hv + 2.0 * grab, with_alpha(col(th.text), hv));
    }
    if grab > 0.0 {
        p.rect_filled(Rect::from_center_size(Pos2::new(x, cy), vec2(20.0 * grab, 20.0 * grab)), CornerRadius::ZERO, with_alpha(acc, 0.20 * grab));
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Play,
    Pause,
    Next,
    Prev,
}

/// Flat square transport button. `primary` = filled with the accent colour and a soft square glow.
/// Hover animates a subtle lift; primary buttons get a soft outer pulse.
pub fn icon_btn(ui: &mut Ui, th: &Theme, acc: Color32, icon: Icon, size: f32, primary: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let c = rect.center();
    let hv = ui.ctx().animate_bool_with_time(resp.id.with("ib"), resp.hovered() || resp.is_pointer_button_down_on(), 0.12);
    if primary {
        // chamfered accent slab with glow rings that swell on hover and on the beat
        let beat = if th.beat_ui && th.motion { BEAT.with(|c| c.get()) } else { 0.0 };
        let boost = 1.0 + hv * 0.35 + beat * 1.1;
        for (grow, a) in [(9.0, 0.05), (6.0, 0.08), (3.0, 0.14)] {
            let g = grow * boost;
            fill_chamfer(p, rect.expand(g), 8.0 + g * 0.6, with_alpha(acc, (a * boost).min(0.6)));
        }
        let main = rect.expand(beat * 1.6);
        fill_chamfer(p, main, 8.0, acc);
        // crisp highlight along the top edge
        p.line_segment([main.left_top() + vec2(1.0, 0.5), main.right_top() + vec2(-9.0, 0.5)], Stroke::new(1.0, Color32::from_white_alpha(70)));
    } else if hv > 0.0 {
        p.rect_filled(rect, CornerRadius::ZERO, with_alpha(acc, 0.10 * hv));
        p.rect_filled(Rect::from_center_size(Pos2::new(c.x, rect.bottom() - 1.5), vec2(14.0 * hv, 2.0)), CornerRadius::ZERO, acc);
    }
    let ink = if primary { on_color(rgb_of(acc)) } else { col(mix(th.text, th.muted, 1.0 - hv * 0.35)) };
    let pulse = if th.beat_ui && th.motion { BEAT.with(|c| c.get()) } else { 0.0 };
    let u = size * 0.2 * (1.0 + hv * 0.06 + if primary { pulse * 0.05 } else { pulse * 0.03 });
    match icon {
        Icon::Play => {
            p.add(Shape::convex_polygon(
                vec![Pos2::new(c.x - u * 0.7, c.y - u * 1.1), Pos2::new(c.x + u * 1.2, c.y), Pos2::new(c.x - u * 0.7, c.y + u * 1.1)],
                ink,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x - u * 0.55, c.y), vec2(u * 0.55, u * 2.1)), CornerRadius::ZERO, ink);
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x + u * 0.55, c.y), vec2(u * 0.55, u * 2.1)), CornerRadius::ZERO, ink);
        }
        Icon::Next => {
            p.add(Shape::convex_polygon(
                vec![Pos2::new(c.x - u, c.y - u * 0.9), Pos2::new(c.x + u * 0.6, c.y), Pos2::new(c.x - u, c.y + u * 0.9)],
                ink,
                Stroke::NONE,
            ));
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x + u * 0.95, c.y), vec2(u * 0.4, u * 1.8)), CornerRadius::ZERO, ink);
        }
        Icon::Prev => {
            p.add(Shape::convex_polygon(
                vec![Pos2::new(c.x + u, c.y - u * 0.9), Pos2::new(c.x - u * 0.6, c.y), Pos2::new(c.x + u, c.y + u * 0.9)],
                ink,
                Stroke::NONE,
            ));
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x - u * 0.95, c.y), vec2(u * 0.4, u * 1.8)), CornerRadius::ZERO, ink);
        }
    }
    resp
}

/// Spectrum styles:
/// 0 = filled mountain, 1 = bars + reflection, 2 = mirror, 3 = LED blocks,
/// 4 = neon glow tubes, 5 = circular ring, 6 = oscilloscope waveform.
pub fn spectrum(p: &Painter, th: &Theme, acc: Color32, area: Rect, bars: &[f32], peaks: &[f32]) {
    let n = bars.len();
    if n < 2 {
        return;
    }
    let a = rgb_of(acc);
    let hi = col(mix(a, [255, 255, 255], 0.35));
    let lo = col(mix(a, th.bg, 0.55));
    if th.viz_style == 6 {
        crate::viz2::waveform(p, area, acc, crate::viz2::second(acc));
        return;
    }
    match th.viz_style {
        0 => {
            // filled mountain range: vertical gradient fill + a bright ridge line
            let step = area.width() / (n as f32 - 1.0);
            let mut m = egui::Mesh::default();
            let mut ridge = Vec::with_capacity(n);
            for (i, &v) in bars.iter().enumerate() {
                let x = area.left() + i as f32 * step;
                let y = area.bottom() - (v * area.height()).max(1.0);
                ridge.push(Pos2::new(x, y));
                m.colored_vertex(Pos2::new(x, y), with_alpha(acc, 0.85));
                m.colored_vertex(Pos2::new(x, area.bottom()), with_alpha(acc, 0.04));
            }
            for i in 0..(n as u32 - 1) {
                m.add_triangle(2 * i, 2 * i + 1, 2 * i + 2);
                m.add_triangle(2 * i + 1, 2 * i + 3, 2 * i + 2);
            }
            p.add(Shape::mesh(m));
            p.add(Shape::line(ridge, Stroke::new(2.0, hi)));
        }
        1 => {
            let gap = 2.0;
            let bw = ((area.width() - gap * (n as f32 - 1.0)) / n as f32).max(1.5);
            let refl = area.height() * 0.22;
            let base = area.bottom() - refl;
            let h_max = area.height() - refl;
            for (i, &v) in bars.iter().enumerate() {
                let x = area.left() + i as f32 * (bw + gap);
                let h = (v * h_max).max(1.5);
                grad_rect(p, Rect::from_min_max(Pos2::new(x, base - h), Pos2::new(x + bw, base)), hi, lo);
                // faint reflection
                let rh = (h * 0.35).min(refl);
                grad_rect(p, Rect::from_min_max(Pos2::new(x, base + 1.0), Pos2::new(x + bw, base + 1.0 + rh)), with_alpha(acc, 0.22), with_alpha(acc, 0.0));
                let pk = peaks.get(i).copied().unwrap_or(v).max(v);
                if pk > 0.04 {
                    p.rect_filled(Rect::from_min_size(Pos2::new(x, base - pk * h_max - 3.0), vec2(bw, 1.5)), CornerRadius::ZERO, with_alpha(hi, 0.7));
                }
            }
        }
        2 => {
            let gap = 2.0;
            let bw = ((area.width() - gap * (n as f32 - 1.0)) / n as f32).max(1.5);
            let mid = area.center().y;
            for (i, &v) in bars.iter().enumerate() {
                let x = area.left() + i as f32 * (bw + gap);
                let h = (v * area.height() * 0.5).max(1.5);
                grad_rect(p, Rect::from_min_max(Pos2::new(x, mid - h), Pos2::new(x + bw, mid)), hi, lo);
                grad_rect(p, Rect::from_min_max(Pos2::new(x, mid), Pos2::new(x + bw, mid + h)), lo, hi);
            }
        }
        3 => {
            let gap = 2.0;
            let bw = ((area.width() - gap * (n as f32 - 1.0)) / n as f32).max(1.5);
            let seg = 5.0;
            let rows = (area.height() / (seg + 2.0)).floor().max(1.0) as usize;
            for (i, &v) in bars.iter().enumerate() {
                let x = area.left() + i as f32 * (bw + gap);
                let lit = (v * rows as f32).round() as usize;
                for r in 0..lit.min(rows) {
                    let y = area.bottom() - (r as f32 + 1.0) * (seg + 2.0) + 2.0;
                    let t = r as f32 / rows as f32;
                    p.rect_filled(Rect::from_min_size(Pos2::new(x, y), vec2(bw, seg)), CornerRadius::ZERO, col(mix(rgb_of(lo), rgb_of(hi), t)));
                }
            }
        }
        4 => {
            // Glow: thin neon tubes with a white-hot tip and a bloom that is strongest at the tip, standing on a glowing
            // base line. Deliberately nothing like Bars (wide solid gradient bars with a reflection and peak caps).
            let step = area.width() / n as f32;
            let core = (step * 0.22).clamp(1.5, 3.5);
            let k = (step / 9.0).clamp(0.35, 1.0); // tame the bloom when the tubes are packed tightly
            let base = area.bottom();
            for (grow, a) in [(7.0, 0.05), (3.5, 0.10)] {
                p.rect_filled(Rect::from_min_max(Pos2::new(area.left(), base - 1.0 - grow), Pos2::new(area.right(), base)), CornerRadius::ZERO, with_alpha(acc, a));
            }
            p.rect_filled(Rect::from_min_max(Pos2::new(area.left(), base - 1.0), Pos2::new(area.right(), base)), CornerRadius::ZERO, with_alpha(hi, 0.75));
            for (i, &v) in bars.iter().enumerate() {
                let cx = area.left() + (i as f32 + 0.5) * step;
                let h = (v * (area.height() - 4.0)).max(2.0);
                let top = base - h;
                for (g, a) in [(8.0, 0.05), (5.0, 0.09), (2.5, 0.15)] {
                    let r = Rect::from_min_max(Pos2::new(cx - core / 2.0 - g, top - g), Pos2::new(cx + core / 2.0 + g, base));
                    grad_rect(p, r, with_alpha(acc, a * k * (0.45 + v)), with_alpha(acc, 0.0));
                }
                grad_rect(p, Rect::from_min_max(Pos2::new(cx - core / 2.0, top), Pos2::new(cx + core / 2.0, base)), Color32::WHITE, with_alpha(lo, 0.30));
                let tip = Rect::from_center_size(Pos2::new(cx, top), vec2(core + 2.0, core + 2.0));
                p.rect_filled(tip.expand(3.0), CornerRadius::ZERO, with_alpha(acc, 0.22 * k));
                p.rect_filled(tip, CornerRadius::ZERO, Color32::WHITE);
            }
        }
        _ => {
            // Ring: lows at the top, mirrored left and right so it is seamless (the highs meet at the bottom)
            let cx = area.center().x;
            let cy = area.center().y;
            let r_outer = area.width().min(area.height()) * 0.48;
            let r_inner = r_outer * 0.42;
            let width = (std::f32::consts::PI * r_inner / n as f32 * 0.8).clamp(1.2, 3.5);
            for (i, &v) in bars.iter().enumerate() {
                let f = (i as f32 + 0.5) / n as f32;
                let len = r_inner + v * (r_outer - r_inner);
                let t = v.clamp(0.0, 1.0);
                let color = with_alpha(col(mix(rgb_of(lo), rgb_of(hi), t)), 0.35 + 0.65 * t);
                for side in [1.0f32, -1.0] {
                    let ang = -std::f32::consts::FRAC_PI_2 + side * f * std::f32::consts::PI;
                    let (s, c) = ang.sin_cos();
                    p.line_segment([Pos2::new(cx + c * r_inner, cy + s * r_inner), Pos2::new(cx + c * len, cy + s * len)], Stroke::new(width, color));
                }
            }
            // subtle centre disc
            p.circle_filled(Pos2::new(cx, cy), r_inner * 0.55, with_alpha(acc, 0.08));
            p.circle_stroke(Pos2::new(cx, cy), r_inner * 0.55, Stroke::new(1.0, with_alpha(acc, 0.25)));
        }
    }
}

/// The big "now playing" artwork with the spectrum drawn over its lower half.
#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub fn hero(
    ui: &mut Ui,
    th: &Theme,
    acc: Color32,
    tex: Option<&TextureHandle>,
    who: Option<&Track>,
    bars: &[f32],
    peaks: &[f32],
    show_viz: bool,
    size: egui::Vec2,
) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(rect);
    draw_art(&p, th, acc, rect, tex, who);

    // Soft vignette + top fade for readable overlays
    grad_rect(&p, Rect::from_min_size(rect.min, vec2(rect.width(), 64.0)), Color32::from_black_alpha(190), Color32::TRANSPARENT);
    grad_h(&p, Rect::from_min_size(rect.min, vec2(48.0, rect.height())), Color32::from_black_alpha(90), Color32::TRANSPARENT);
    grad_h(&p, Rect::from_min_max(Pos2::new(rect.right() - 48.0, rect.top()), rect.right_bottom()), Color32::TRANSPARENT, Color32::from_black_alpha(90));

    // Accent pill for "NOW PLAYING"
    let label = "NOW PLAYING";
    let font = FontId::proportional(10.0 * th.font_scale);
    let pill_w = 92.0 * th.font_scale;
    let pill = Rect::from_min_size(rect.left_top() + vec2(14.0, 14.0), vec2(pill_w, 20.0));
    // soft glow behind the pill
    p.rect_filled(pill.expand(3.0), CornerRadius::ZERO, with_alpha(acc, 0.22));
    p.rect_filled(pill, CornerRadius::ZERO, with_alpha(acc, 0.94));
    p.text(pill.center(), Align2::CENTER_CENTER, label, font, on_color(rgb_of(acc)));

    // Title overlay when we have a track (keeps meta readable even with heavy viz)
    if let Some(t) = who {
        let title_font = FontId::proportional(15.0 * th.font_scale);
        let sub_font = FontId::proportional(12.0 * th.font_scale);
        let title_y = if show_viz { rect.top() + rect.height() * 0.36 } else { rect.bottom() - 48.0 };
        // scrim behind text
        let scrim = Rect::from_min_max(
            Pos2::new(rect.left(), title_y - 8.0),
            Pos2::new(rect.right(), title_y + 40.0),
        );
        grad_rect(&p, scrim, Color32::from_black_alpha(140), Color32::TRANSPARENT);
        let tg = fit(&p, &t.title, title_font, Color32::WHITE, rect.width() - 28.0, 1);
        p.galley(Pos2::new(rect.left() + 14.0, title_y), tg, Color32::WHITE);
        let sub = if t.is_yt() { t.artist.clone() } else { format!("{} · {}", t.artist, t.album) };
        let sg = fit(&p, &sub, sub_font, with_alpha(Color32::WHITE, 0.78), rect.width() - 28.0, 1);
        p.galley(Pos2::new(rect.left() + 14.0, title_y + 20.0), sg, with_alpha(Color32::WHITE, 0.78));
    }

    if show_viz {
        let scrim = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + rect.height() * 0.42), rect.right_bottom());
        grad_rect(&p, scrim, Color32::TRANSPARENT, Color32::from_black_alpha(235));
        let area = Rect::from_min_max(
            Pos2::new(rect.left() + 14.0, rect.top() + rect.height() * 0.52),
            Pos2::new(rect.right() - 14.0, rect.bottom() - 12.0),
        );
        spectrum(&p, th, acc, area, bars, peaks);
    }
    // hairline border with slight accent tint
    p.rect_stroke(rect, CornerRadius::ZERO, Stroke::new(1.0, with_alpha(col(mix(th.border, rgb_of(acc), 0.25)), 0.85)), StrokeKind::Inside);
}

/// Sharp "working..." indicator: three squares pulsing in turn (replaces egui's round spinner).
pub fn loading(ui: &mut Ui, acc: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(34.0, 16.0), Sense::hover());
    let t = ui.input(|i| i.time) as f32;
    for i in 0..3 {
        let a = ((t * 4.0 - i as f32).sin() * 0.5 + 0.5).clamp(0.15, 1.0);
        let c = Color32::from_rgba_unmultiplied(acc.r(), acc.g(), acc.b(), (a * 255.0) as u8);
        ui.painter().rect_filled(Rect::from_min_size(Pos2::new(rect.left() + i as f32 * 12.0, rect.top() + 3.0), vec2(8.0, 10.0)), CornerRadius::ZERO, c);
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
}

/// Vertical slider for the equalizer. Double-click resets to 0. Returns true when the value changed.
pub fn vslider(ui: &mut Ui, th: &Theme, acc: Color32, value: &mut f32, min: f32, max: f32, size: egui::Vec2, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let mut changed = false;
    if resp.double_clicked() {
        *value = 0.0;
        changed = true;
    } else if resp.dragged() || resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let t = 1.0 - ((p.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
            let mut v = ((min + t * (max - min)) * 2.0).round() / 2.0;
            if v.abs() < 0.4 {
                v = 0.0;
            }
            if (v - *value).abs() > f32::EPSILON {
                *value = v;
                changed = true;
            }
        }
    }
    let p = ui.painter_at(rect.expand(4.0));
    let cx = rect.center().x;
    let track = Rect::from_min_max(Pos2::new(cx - 2.0, rect.top()), Pos2::new(cx + 2.0, rect.bottom()));
    p.rect_filled(track, CornerRadius::ZERO, col(th.surface2));
    let y_of = |v: f32| rect.bottom() - (v - min) / (max - min) * rect.height();
    let zero = y_of(0.0);
    p.rect_filled(Rect::from_center_size(Pos2::new(cx, zero), vec2(14.0, 1.0)), CornerRadius::ZERO, col(th.muted));
    let y = y_of(*value);
    let a = if enabled { acc } else { col(th.muted) };
    let (top, bot) = if y < zero { (y, zero) } else { (zero, y) };
    p.rect_filled(Rect::from_min_max(Pos2::new(cx - 2.0, top), Pos2::new(cx + 2.0, bot)), CornerRadius::ZERO, a);
    let hv = ui.ctx().animate_bool_with_time(resp.id.with("vs"), resp.hovered() || resp.dragged(), 0.1);
    let w = 18.0 + 4.0 * hv;
    p.rect_filled(Rect::from_center_size(Pos2::new(cx, y), vec2(w, 7.0)), CornerRadius::ZERO, col(th.text));
    changed
}

/// Album card: square cover, title, artist, track count. Click = open, right-click = more.
/// Returns an action: 0 open, 1 play, 2 shuffle, 3 add to queue.
#[allow(clippy::too_many_arguments)]
pub fn album_card(ui: &mut Ui, th: &Theme, acc: Color32, thumbs: &mut Thumbs, first: &Track, title: &str, artist: &str, n_tracks: usize, w: f32, is_current: bool) -> Option<u8> {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, w + 62.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter_at(rect.expand(16.0));
    let ht0 = if th.motion { ui.ctx().animate_bool_with_time(resp.id.with("lift"), resp.hovered(), 0.16) } else { 0.0 };
    // hover: card scales up a touch, lifts, and gets a soft accent glow
    let base_art = Rect::from_min_size(rect.min, vec2(w, w));
    let art = Rect::from_center_size(base_art.center() - vec2(0.0, 5.0 * ht0), base_art.size() * (1.0 + 0.045 * ht0));
    for i in 1..=4 {
        p.rect_filled(art.expand(i as f32 * 4.0), CornerRadius::ZERO, with_alpha(acc, 0.07 * ht0 * (5 - i) as f32 / 4.0));
    }
    let tex = thumbs.get(first);
    // placeholder initial comes from the album title (the cover itself is shared per album)
    let mut who = first.clone();
    who.title = title.to_string();
    draw_art(&p, th, acc, art, tex.as_ref(), Some(&who));
    let ht = ui.ctx().animate_bool_with_time(resp.id.with("alb"), resp.hovered(), 0.14);
    if ht > 0.0 {
        // Lifted overlay + soft accent ring
        p.rect_filled(art, CornerRadius::ZERO, Color32::from_black_alpha((110.0 * ht) as u8));
        p.rect_stroke(art.expand(1.0 * ht), CornerRadius::ZERO, Stroke::new(1.5, with_alpha(acc, 0.55 * ht)), StrokeKind::Outside);
        let c = art.center();
        let u = 16.0 + 2.0 * ht;
        // soft glow behind play triangle
        let chip = Rect::from_center_size(c, vec2(46.0 + 4.0 * ht, 46.0 + 4.0 * ht));
        fill_chamfer(&p, chip, 10.0, with_alpha(Color32::BLACK, 0.55 * ht));
        p.add(Shape::closed_line(chamfer(chip, 10.0), Stroke::new(1.0, with_alpha(acc, 0.9 * ht))));
        ticks(&p, art.shrink(6.0), 8.0, Stroke::new(1.0, with_alpha(acc, 0.9 * ht)));
        p.add(Shape::convex_polygon(
            vec![Pos2::new(c.x - u * 0.7, c.y - u), Pos2::new(c.x + u * 1.1, c.y), Pos2::new(c.x - u * 0.7, c.y + u)],
            with_alpha(Color32::WHITE, 0.9 * ht),
            Stroke::NONE,
        ));
    }
    if is_current {
        p.rect_stroke(art, CornerRadius::ZERO, Stroke::new(2.5, acc), StrokeKind::Inside);
        // tiny accent bar under art
        p.rect_filled(Rect::from_min_size(Pos2::new(art.left(), art.bottom() - 3.0), vec2(art.width(), 3.0)), CornerRadius::ZERO, acc);
    }
    let tcol = if is_current { acc } else { col(th.text) };
    let t1 = fit(&p, title, FontId::proportional(14.0 * th.font_scale), tcol, w, 1);
    p.galley(Pos2::new(rect.left(), art.bottom() + 8.0), t1, tcol);
    let t2 = fit(&p, artist, FontId::proportional(12.0 * th.font_scale), col(th.muted), w, 1);
    p.galley(Pos2::new(rect.left(), art.bottom() + 28.0), t2, col(th.muted));
    p.text(
        Pos2::new(rect.left(), art.bottom() + 46.0),
        Align2::LEFT_TOP,
        format!("{n_tracks} tracks"),
        FontId::proportional(11.0 * th.font_scale),
        col(th.muted),
    );
    let mut act = None;
    resp.context_menu(|ui| {
        if ui.button("Play").clicked() {
            act = Some(1);
            ui.close();
        }
        if ui.button("Shuffle").clicked() {
            act = Some(2);
            ui.close();
        }
        if ui.button("Add to queue").clicked() {
            act = Some(3);
            ui.close();
        }
    });
    if resp.clicked() {
        act = Some(0);
    }
    act
}

/// Shimmering placeholder block shown while content is loading (scanning, searching YouTube, fetching lyrics).
pub fn skeleton(ui: &mut Ui, th: &Theme, time: f32, size: egui::Vec2) -> Rect {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    skeleton_at(ui.painter(), th, time, rect);
    rect
}

pub fn skeleton_at(p: &Painter, th: &Theme, time: f32, rect: Rect) {
    let base = col(mix(th.surface, th.surface2, 0.6));
    p.rect_filled(rect, CornerRadius::ZERO, base);
    // a soft highlight sweeping left to right
    let phase = (time * 0.9) % 1.6 - 0.3;
    let cx = rect.left() + rect.width() * phase;
    let hw = (rect.width() * 0.28).max(30.0);
    let hl = Rect::from_min_max(Pos2::new((cx - hw).max(rect.left()), rect.top()), Pos2::new((cx + hw).min(rect.right()), rect.bottom()));
    if hl.width() > 1.0 && hl.max.x > rect.left() && hl.min.x < rect.right() {
        let c = with_alpha(col(th.text), 0.07);
        grad_h(&p.with_clip_rect(rect), Rect::from_min_max(hl.min, Pos2::new(cx, hl.max.y)), Color32::TRANSPARENT, c);
        grad_h(&p.with_clip_rect(rect), Rect::from_min_max(Pos2::new(cx, hl.min.y), hl.max), c, Color32::TRANSPARENT);
    }
}

/// Eased 0..1 curve (ease-out cubic).
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

//! Sound tab: 10-band equalizer + automatic volume levelling.

use super::*;

pub(super) const PRESETS: [(&str, [f32; 10]); 8] = [
    ("Flat", [0.0; 10]),
    ("Bass boost", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Treble boost", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 3.0, 5.0, 6.0]),
    ("Vocal", [-2.0, -2.0, -1.0, 1.0, 3.0, 4.0, 3.0, 1.0, 0.0, -1.0]),
    ("Rock", [5.0, 4.0, 2.0, -1.0, -2.0, -1.0, 2.0, 4.0, 5.0, 5.0]),
    ("Electronic", [5.0, 4.0, 1.0, 0.0, -2.0, 2.0, 1.0, 2.0, 4.0, 5.0]),
    ("Acoustic", [4.0, 4.0, 3.0, 1.0, 1.0, 1.0, 3.0, 3.0, 3.0, 2.0]),
    ("Loudness", [6.0, 4.0, 0.0, 0.0, -1.0, 0.0, -1.0, 0.0, 3.0, 5.0]),
];

impl App {
    /// Send the current EQ / levelling settings to the audio thread.
    pub(super) fn push_dsp(&self) {
        self.with_player(|p| {
            p.dsp().set(self.cfg.eq.on, self.cfg.eq.level, &self.cfg.eq.bands, self.cfg.eq.preamp);
        });
    }

    pub(super) fn ui_sound(&mut self, ui: &mut egui::Ui) {
        let th = self.cfg.theme.clone();
        let acc = col(self.accent_rgb());
        let mut changed = false;
        self.header(ui, "Sound", "Equalizer and automatic volume levelling");

        let gain_db = self.with_player(|p| p.dsp().level_gain_db()).unwrap_or(0.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal(|ui| {
                changed |= ui.checkbox(&mut self.cfg.eq.on, "Equalizer").changed();
                ui.add_space(18.0);
                changed |= ui.checkbox(&mut self.cfg.eq.level, "Volume levelling").changed();
                if self.cfg.eq.level {
                    ui.label(RichText::new(format!("   gain {:+.1} dB", gain_db)).small().color(acc));
                }
            });
            ui.label(
                RichText::new("Levelling smooths out loud and quiet songs so you don't reach for the volume key.")
                    .small()
                    .color(col(th.muted)),
            );
            ui.add_space(12.0);

            // presets
            ui.horizontal_wrapped(|ui| {
                for (name, g) in PRESETS {
                    let sel = self.cfg.eq.preset == name;
                    if ui.add(egui::Button::new(name).selected(sel)).clicked() {
                        self.cfg.eq.bands = g;
                        self.cfg.eq.preset = name.to_string();
                        self.cfg.eq.on = true;
                        changed = true;
                    }
                }
            });
            ui.add_space(12.0);

            // response curve
            let w = ui.available_width().min(820.0);
            let (rect, _) = ui.allocate_exact_size(vec2(w, 150.0), Sense::hover());
            let p = ui.painter_at(rect);
            p.rect_filled(rect, CornerRadius::ZERO, col(th.surface));
            let range = 15.0;
            let y_of = |db: f32| rect.center().y - db / range * (rect.height() * 0.5 - 8.0);
            for db in [-12.0f32, -6.0, 0.0, 6.0, 12.0] {
                let y = y_of(db);
                let c = if db == 0.0 { col(th.muted) } else { col(theme::mix(th.surface, th.border, 0.8)) };
                p.line_segment([egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)], Stroke::new(1.0, c));
                p.text(egui::pos2(rect.left() + 6.0, y - 2.0), Align2::LEFT_BOTTOM, format!("{db:+.0}"), FontId::monospace(10.0), col(th.muted));
            }
            let on = self.cfg.eq.on;
            let curve_col = if on { acc } else { col(th.muted) };
            let n = 140;
            let mut pts = Vec::with_capacity(n);
            let mut mesh = egui::Mesh::default();
            for i in 0..n {
                let t = i as f32 / (n as f32 - 1.0);
                let f = 20.0 * (1000.0f32).powf(t); // 20 Hz .. 20 kHz
                let db = dsp::response_db(&self.cfg.eq.bands, self.cfg.eq.preamp, f).clamp(-range, range);
                let pt = egui::pos2(rect.left() + t * rect.width(), y_of(db));
                pts.push(pt);
                mesh.colored_vertex(pt, ui::with_alpha(curve_col, 0.35));
                mesh.colored_vertex(egui::pos2(pt.x, y_of(0.0)), ui::with_alpha(curve_col, 0.02));
            }
            for i in 0..(n as u32 - 1) {
                mesh.add_triangle(2 * i, 2 * i + 1, 2 * i + 2);
                mesh.add_triangle(2 * i + 1, 2 * i + 3, 2 * i + 2);
            }
            p.add(egui::Shape::mesh(mesh));
            p.add(egui::Shape::line(pts, Stroke::new(2.0, curve_col)));
            p.rect_stroke(rect, CornerRadius::ZERO, Stroke::new(1.0, col(th.border)), StrokeKind::Inside);
            ui.add_space(14.0);

            // sliders: preamp + 10 bands
            let enabled = self.cfg.eq.on;
            // slider width adapts so all 11 sliders always fit the available width
            let sw = ((ui.available_width() - 14.0 - 11.0 * 10.0) / 11.0).clamp(28.0, 52.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.vertical(|ui| {
                    ui.set_width(sw);
                    ui.label(RichText::new(format!("{:+.1}", self.cfg.eq.preamp)).monospace().small());
                    if ui::vslider(ui, &th, acc, &mut self.cfg.eq.preamp, -12.0, 12.0, vec2(sw, 180.0), enabled) {
                        changed = true;
                        self.cfg.eq.preset = "Custom".into();
                    }
                    ui.label(RichText::new("PRE").small().color(col(th.muted)));
                });
                ui.add_space(14.0);
                for i in 0..10 {
                    ui.vertical(|ui| {
                        ui.set_width(sw);
                        ui.label(RichText::new(format!("{:+.1}", self.cfg.eq.bands[i])).monospace().small());
                        if ui::vslider(ui, &th, acc, &mut self.cfg.eq.bands[i], -12.0, 12.0, vec2(sw, 180.0), enabled) {
                            changed = true;
                            self.cfg.eq.preset = "Custom".into();
                        }
                        ui.label(RichText::new(dsp::BAND_LABELS[i]).small().color(col(th.muted)));
                    });
                }
            });
            ui.add_space(8.0);
            ui.label(RichText::new("Drag a band, double-click to reset it.").small().color(col(th.muted)));
        });
        if changed {
            self.push_dsp();
            self.dirty = true;
        }
    }
}

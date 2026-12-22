//! What held each session back.

use egui::{Align2, Mesh, Pos2, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

use super::kit::*;
use super::ready::lanes;
use super::theme::*;
use super::{App, Sheet};
use crate::fmt::{clock, day, delta, gb, pct, span, stop, time_of_day, unix_now};
use crate::i18n::t;
use crate::session::{Limit, Sample, Session};
use crate::tf;

#[derive(Default)]
pub struct Shown {
    /// Start time of the session on show.
    pub pick: Option<u64>,
}

impl App {
    pub(super) fn sessions_view(&mut self, ui: &mut Ui) {
        if self.sessions.is_empty() {
            say(ui, t("Ingen økter ennå", "No sessions yet"), bold(30.0), TEXT);
            ui.add_space(4.0);
            ui.scope(|ui| {
                ui.set_max_width(ui.available_width().min(560.0));
                note(ui, t(
                    "La Freeplay stå åpent, gjerne minimert, mens du spiller. Når spillet lukkes, får du vite om det var skjermkortet, prosessoren eller minnet som holdt igjen.",
                    "Leave Freeplay open, minimised if you like, while you play. When the game closes you will see whether the graphics card, the processor or memory held it back.",
                ));
            });
            ui.add_space(14.0);
            heading(ui, t("Dette får du svar på", "What you will find out"));
            ui.add_space(2.0);
            let w = ui.available_width().min(860.0);
            for (what, then) in [
                (t("Skjermkort", "Graphics card"), t("Satte farten. Lavere oppløsning eller skygger gir flere bilder.", "Set the pace. Lower resolution or shadows give more frames.")),
                (t("Prosessor", "Processor"), t("Én tråd var full. Grafikkinnstillinger hjelper lite.", "One thread was full. Graphics settings help little.")),
                (t("Skjermminne", "Video memory"), t("Ble fullt. Lavere teksturkvalitet fjerner rykk.", "Filled up. Lower texture quality removes stutter.")),
                ("RAM", t("Ble fullt. Da hjelper det å lukke apper.", "Filled up. Then closing apps helps.")),
                (t("Kraft til overs", "Power to spare"), t("Ingenting var fullt. Spillet eller en bildegrense styrte farten.", "Nothing was full. The game or a frame limit set the pace.")),
            ] {
                let (r, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
                name(&resp, format!("{what}: {then}"));
                ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
                text(ui, r.left_center(), Align2::LEFT_CENTER, what, medium(15.0), TEXT);
                let lw = (w * 0.3).clamp(112.0, 180.0);
                let g = ui.painter().layout(then.to_string(), body(if w < 560.0 { 13.0 } else { 15.0 }), DIM, w - lw);
                ui.painter().galley(pos2(r.left() + lw, r.center().y - g.size().y / 2.0), g, DIM);
            }
            return;
        }
        let pick = self.shown.pick.filter(|p| self.sessions.iter().any(|s| s.begun == *p)).unwrap_or(self.sessions[0].begun);
        let x = self.sessions.iter().find(|s| s.begun == pick).cloned().unwrap();
        let w = ui.available_width();
        if w >= 900.0 {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.vertical(|ui| {
                    ui.set_width(240.0);
                    ui.add_space(6.0);
                    self.session_list(ui, pick);
                });
                ui.add_space(44.0);
                ui.vertical(|ui| {
                    ui.set_width(w - 284.0);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    self.session_detail(ui, &x);
                });
            });
        } else {
            self.session_detail(ui, &x);
            ui.add_space(20.0);
            heading(ui, t("Alle økter", "All sessions"));
            self.session_list(ui, pick);
        }
    }

    fn session_list(&mut self, ui: &mut Ui, pick: u64) {
        let now = unix_now();
        for s in &self.sessions {
            let on = s.begun == pick;
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
            let sub = format!("{}, {}", day(s.begun, now), span(s.secs as f64));
            resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, format!("{}, {sub}", s.name)));
            if on || resp.hovered() {
                ui.painter().rect_filled(r, 2, if on { PANEL } else { BASE.lerp_to_gamma(PANEL, 0.5) });
            }
            if on {
                ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0, GAME);
            }
            fit_text(ui, pos2(r.left() + 16.0, r.center().y - 9.0), r.width() - 24.0, &s.name, medium(15.0), TEXT);
            fit_text(ui, pos2(r.left() + 16.0, r.center().y + 9.5), r.width() - 24.0, &sub, body(13.0), DIM);
            if resp.has_focus() {
                ui.painter().rect_stroke(r, 2, Stroke::new(1.5, TEXT), StrokeKind::Inside);
            }
            if resp.clicked() {
                self.shown.pick = Some(s.begun);
            }
        }
    }

    fn session_detail(&mut self, ui: &mut Ui, x: &Session) {
        let v = x.verdict();
        note(ui, format!("{}, {} {}, {}", x.name, day(x.begun, unix_now()), time_of_day(x.begun), span(x.secs as f64)));
        say(ui, v.title.clone(), bold(30.0), TEXT);
        ui.scope(|ui| {
            ui.set_max_width(ui.available_width().min(680.0));
            say(ui, v.text.clone(), body(16.0), TEXT);
        });
        ui.add_space(10.0);
        lanes(ui, &x.samples, v.limit, true);
        if !v.tips.is_empty() {
            ui.add_space(12.0);
            heading(ui, t("Hva som hjelper", "What helps"));
            ui.scope(|ui| {
                ui.set_max_width(ui.available_width().min(680.0));
                for tip in &v.tips {
                    say(ui, tip.clone(), body(15.0), TEXT);
                }
            });
        }
        ui.add_space(16.0);
        heading(ui, t("Skjermkort og travleste tråd", "Graphics card and busiest thread"));
        curves(ui, &x.samples);

        ui.add_space(16.0);
        heading(ui, t("Mest brukt", "Most used"));
        let prev = self.sessions.iter().find(|s| s.game == x.game && s.begun < x.begun);
        self.peaks(ui, x, prev);
        if !x.events.is_empty() {
            ui.add_space(16.0);
            heading(ui, t("Underveis", "Along the way"));
            for e in x.events.iter().take(12) {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                let s = e.text();
                name(&resp, format!("{} {s}", clock(e.t as f64)));
                text(ui, r.left_center() + vec2(56.0, 0.0), Align2::RIGHT_CENTER, &clock(e.t as f64), medium(14.0), DIM);
                fit_text(ui, r.left_center() + vec2(72.0, 0.0), r.width() - 72.0, &s, body(15.0), TEXT);
            }
        }
        ui.add_space(14.0);
        ui.scope(|ui| {
            ui.set_max_width(ui.available_width().min(680.0));
            say(ui, t(
                "Slik er dommen satt: Hvert sekund ser Freeplay hva som var fullt. Bilder i sekundet måles ikke, fordi Windows krever utvidede rettigheter for det.",
                "How the verdict is made: every second Freeplay looks at what was full. Frames per second are not measured, because Windows requires extra rights for that.",
            ), body(13.0), DIM);
        });
        if button(ui, t("Slett økten …", "Delete session …"), Look::Quiet).clicked() {
            self.sheet = Some(Sheet::Forget(x.begun));
        }
    }

    fn peaks(&self, ui: &mut Ui, x: &Session, prev: Option<&Session>) {
        let top = |s: &Session, l: Limit| s.shares().iter().find(|v| v.0 == l).map_or(0.0, |v| v.1 as f64);
        let mut rows: Vec<(String, String, String)> = vec![(
            tf!("RAM i {}", "RAM in {}", x.name),
            gb(x.peak.ram),
            prev.map_or(String::new(), |p| delta(x.peak.ram as i64 - p.peak.ram as i64)),
        )];
        if x.vram_total > 0 {
            rows.push((tf!("Skjermminne i {}", "Video memory in {}", x.name), gb(x.peak.vram), prev.map_or(String::new(), |p| delta(x.peak.vram as i64 - p.peak.vram as i64))));
            let v = x.samples.iter().map(|s| s.vram).max().unwrap_or(0);
            rows.push((t("Skjermminne i alt", "Video memory in all").into(), tf!("{} av {}", "{} of {}", gb(v), gb(x.vram_total)), String::new()));
        }
        let v = x.samples.iter().map(|s| s.ram).max().unwrap_or(0);
        rows.push((t("RAM i alt", "RAM in all").into(), tf!("{} av {}", "{} of {}", gb(v), gb(x.ram_total)), String::new()));
        if let Some(p) = prev {
            rows.push((t("Skjermkortet satte farten", "Graphics card set the pace").into(), pct(top(x, Limit::Gpu)), tf!("{} sist", "{} last time", pct(top(p, Limit::Gpu)))));
        }
        let w = ui.available_width().min(620.0);
        for (a, b, c) in rows {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
            name(&resp, format!("{a}: {b} {c}"));
            ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, LINE));
            fit_text(ui, r.left_center(), w - 230.0, &a, body(15.0), DIM);
            text(ui, pos2(r.right() - 100.0, r.center().y), Align2::RIGHT_CENTER, &b, medium(15.0), TEXT);
            text(ui, r.right_center(), Align2::RIGHT_CENTER, &c, body(14.0), DIM);
        }
        if let Some(p) = prev {
            note(ui, stop(tf!("Til høyre: endring fra forrige økt, {}", "On the right: change from the session before, {}", day(p.begun, unix_now()))));
        }
    }
}

/// Two shares of 100 % on one axis, named where they end.
fn curves(ui: &mut Ui, samples: &[Sample]) {
    let w = ui.available_width();
    let (all, r) = ui.allocate_exact_size(vec2(w, 158.0), Sense::hover());
    let (gpu, cpu) = (t("Skjermkort", "Graphics"), t("Tråd", "Thread"));
    let avg = |f: fn(&Sample) -> f32| samples.iter().map(f).sum::<f32>() / samples.len().max(1) as f32;
    name(&r, tf!("Snitt: skjermkort {} %, travleste tråd {} %", "Average: graphics card {}%, busiest thread {}%", avg(|s| s.gpu).round(), avg(|s| s.thread).round()));
    let plot = Rect::from_min_max(pos2(all.left() + 44.0, all.top() + 8.0), pos2(all.right() - 86.0, all.bottom() - 22.0));
    for (v, y) in [(1.0, plot.top()), (0.5, plot.center().y), (0.0, plot.bottom())] {
        ui.painter().hline(plot.x_range(), y, Stroke::new(1.0, LINE));
        text(ui, pos2(plot.left() - 8.0, y), Align2::RIGHT_CENTER, &pct(v), body(13.0), DIM);
    }
    if samples.len() < 2 {
        return;
    }
    let n = samples.len();
    let at = |i: f32, v: f32| pos2(plot.left() + i / (n - 1) as f32 * plot.width(), plot.bottom() - (v / 100.0).clamp(0.0, 1.0) * plot.height());
    // The average of what falls within three points on screen, so the line shows the trend.
    let step = (n as f32 / (plot.width() / 3.0)).ceil().max(1.0) as usize;
    let line = |f: fn(&Sample) -> f32| -> Vec<Pos2> {
        samples.chunks(step).enumerate().map(|(k, c)| at((k * step) as f32 + (c.len() - 1) as f32 / 2.0, c.iter().map(f).sum::<f32>() / c.len() as f32)).collect()
    };
    let (a, b) = (line(|s| s.gpu), line(|s| s.thread));
    let mut m = Mesh::default();
    for p in &a {
        let i = m.vertices.len() as u32;
        m.colored_vertex(*p, BLOCK.gamma_multiply(0.10));
        m.colored_vertex(pos2(p.x, plot.bottom()), BLOCK.gamma_multiply(0.10));
        if i >= 2 {
            m.add_triangle(i - 2, i - 1, i);
            m.add_triangle(i - 1, i, i + 1);
        }
    }
    ui.painter().add(Shape::mesh(m));
    ui.painter().add(Shape::line(b.clone(), Stroke::new(2.0, DRAFT)));
    ui.painter().add(Shape::line(a.clone(), Stroke::new(2.0, BLOCK)));
    // Names at the ends, pushed apart when the lines finish close together.
    let (mut ya, mut yb) = (a.last().unwrap().y, b.last().unwrap().y);
    if (ya - yb).abs() < 18.0 {
        let mid = (ya + yb) / 2.0;
        let s = if ya <= yb { 9.0 } else { -9.0 };
        (ya, yb) = (mid - s, mid + s);
    }
    text(ui, pos2(plot.right() + 10.0, ya), Align2::LEFT_CENTER, gpu, medium(14.0), BLOCK);
    text(ui, pos2(plot.right() + 10.0, yb), Align2::LEFT_CENTER, cpu, medium(14.0), DIM);
    text(ui, pos2(plot.left(), plot.bottom() + 4.0), Align2::LEFT_TOP, &clock(samples[0].t as f64), body(13.0), DIM);
    text(ui, pos2(plot.right(), plot.bottom() + 4.0), Align2::RIGHT_TOP, &clock(samples[n - 1].t as f64), body(13.0), DIM);
    if let Some(p) = r.hover_pos().filter(|p| plot.x_range().contains(p.x)) {
        let i = (((p.x - plot.left()) / plot.width()) * (n - 1) as f32).round() as usize;
        let s = &samples[i.min(n - 1)];
        ui.painter().vline(p.x, plot.y_range(), Stroke::new(1.0, TEXT));
        r.on_hover_text_at_pointer(tf!("{}\n{gpu} {} %\n{cpu} {} %", "{}\n{gpu} {}%\n{cpu} {}%", clock(s.t as f64), s.gpu.round(), s.thread.round()));
    }
}

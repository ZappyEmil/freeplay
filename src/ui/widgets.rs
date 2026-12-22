use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    WidgetInfo, Role, pos2, vec2,
};

use super::theme::*;
use crate::fmt::gb;
use crate::model::{Kind, Ledger, Snapshot};

pub struct Seg {
    pub size: u64,
    pub color: Color32,
    pub label: String,
    pub tip: String,
    pub hatched: bool,
    /// Del av plassen planen ville frigjort.
    pub planned: bool,
}

impl Seg {
    pub fn new(size: u64, color: Color32, label: impl Into<String>, tip: impl Into<String>) -> Self {
        Self { size, color, label: label.into(), tip: tip.into(), hatched: false, planned: false }
    }
}

pub fn text(ui: &Ui, pos: Pos2, a: Align2, s: &str, f: FontId, c: Color32) -> Rect {
    ui.painter().text(pos, a, s, f, c)
}

/// Kutter teksten med ellipse når den ikke får plass.
pub fn fit_text(ui: &Ui, pos: Pos2, max: f32, s: &str, f: FontId, c: Color32) {
    if max < 12.0 {
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_owned(), f, c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max);
    let g = ui.painter().layout_job(job);
    let p = pos2(pos.x, pos.y - g.size().y / 2.0);
    ui.painter().galley(p, g, c);
}

pub fn hatch(ui: &Ui, r: Rect, c: Color32) {
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let mut x = r.left() - r.height();
    while x < r.right() {
        p.line_segment([pos2(x, r.bottom()), pos2(x + r.height(), r.top())], Stroke::new(1.5, c));
        x += 7.0;
    }
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(PANEL)
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn title(ui: &mut Ui, s: &str) {
    ui.label(egui::RichText::new(s).font(bold(15.0)));
}
pub fn note(ui: &mut Ui, s: impl Into<String>) -> Response {
    ui.label(egui::RichText::new(s).font(body(13.0)).color(DIM))
}
/// Venstrestilt etikett med fast bredde, så verdiene ved siden av står på linje.
pub fn field(ui: &mut Ui, w: f32, s: &str) {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
    fit_text(ui, r.left_center(), w, s, body(13.0), DIM);
    resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, s));
}
pub fn primary(ui: &mut Ui, s: &str) -> Response {
    ui.add(egui::Button::new(egui::RichText::new(s).font(bold(14.0)).color(INK)).fill(APPS))
}

/// Kapasitet fra null til fullt. Den tomme enden er spillrommet.
pub struct Strip<'a> {
    pub name: &'a str,
    pub right: String,
    pub total: u64,
    pub segs: Vec<Seg>,
    /// Plass som kan brukes, også filbuffer som frigis.
    pub open: u64,
    pub need: Option<u64>,
}

pub fn strip(ui: &mut Ui, s: Strip) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 54.0), Sense::hover());
    text(ui, rect.left_top(), Align2::LEFT_TOP, s.name, bold(14.0), TEXT);
    text(ui, rect.right_top(), Align2::RIGHT_TOP, &s.right, body(13.0), DIM);
    let bar = Rect::from_min_max(pos2(rect.left(), rect.top() + 24.0), pos2(rect.right(), rect.top() + 52.0));
    ui.painter().rect_filled(bar, 5, RAISED);
    let r = ui.interact(bar, ui.scope_id().with(("strip", s.name)), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{}: {}", s.name.trim_end_matches(':'), s.right)));
    if s.total == 0 {
        return;
    }
    let px = |b: u64| (b as f64 / s.total as f64 * bar.width() as f64) as f32;
    let hover = r.hover_pos();
    let mut x = bar.left();
    let mut tip: Option<String> = None;
    for g in s.segs.iter().filter(|g| g.size > 0) {
        let next = (x + px(g.size)).min(bar.right());
        let hit = Rect::from_min_max(pos2(x, bar.top()), pos2(next, bar.bottom()));
        // To punkt luft skiller naboer. Svært smale deler får likevel synes.
        let gap = if hit.width() > 5.0 { 2.0 } else { 0.0 };
        let seg = Rect::from_min_max(hit.min, pos2(hit.right() - gap, hit.bottom()));
        let hot = hover.is_some_and(|p| hit.contains(p));
        if hot {
            tip = Some(format!("{}\n{}", g.tip, gb(g.size)));
        }
        let c = if hot { g.color.lerp_to_gamma(Color32::WHITE, 0.18) } else { g.color };
        let cr = CornerRadius::same(if seg.width() > 10.0 { 4 } else { 1 });
        if g.planned {
            ui.painter().rect_filled(seg, cr, c.gamma_multiply(0.22));
            ui.painter().rect_stroke(seg, cr, Stroke::new(1.5, c), StrokeKind::Inside);
        } else if g.hatched {
            ui.painter().rect_filled(seg, cr, c.gamma_multiply(0.35));
            hatch(ui, seg, c);
        } else {
            ui.painter().rect_filled(seg, cr, c);
        }
        // Under et behov skal bare behovets egen tekst stå.
        let covered = s.need.is_some_and(|n| n > 0 && bar.right() - px(n) < seg.right());
        if !g.label.is_empty() && !covered {
            let dark = g.planned || g.hatched || g.color == CACHE || g.color == RAISED || g.color == UNKNOWN;
            let col = if dark { TEXT } else { INK };
            let gal = ui.painter().layout_no_wrap(g.label.clone(), body(12.5), col);
            if gal.size().x + 16.0 <= seg.width() {
                ui.painter().galley(pos2(seg.left() + 8.0, seg.center().y - gal.size().y / 2.0), gal, col);
            }
        }
        x = next;
    }
    if let Some(need) = s.need.filter(|n| *n > 0) {
        // Behovet tegnes fra høyre, der plassen er ledig, og viser direkte om det går klar av det som er i bruk.
        let left = (bar.right() - px(need)).max(bar.left());
        let nr = Rect::from_min_max(pos2(left, bar.top()), bar.right_bottom());
        ui.painter().rect_filled(nr, 4, PANEL.gamma_multiply(0.55));
        hatch(ui, nr, NEED.gamma_multiply(0.75));
        ui.painter().rect_stroke(nr, 4, Stroke::new(2.0, NEED), StrokeKind::Inside);
        let over = need > s.open;
        let label = if over { format!("Mangler {}", gb(need - s.open)) } else { format!("Plass til {}", gb(need)) };
        let g = ui.painter().layout_no_wrap(label, bold(12.5), TEXT);
        if g.size().x + 20.0 < nr.width() {
            let at = pos2(nr.right() - g.size().x - 10.0, nr.center().y - g.size().y / 2.0);
            ui.painter().rect_filled(Rect::from_min_size(at, g.size()).expand2(vec2(5.0, 1.0)), 4, PANEL);
            ui.painter().galley(at, g, TEXT);
        }
    }
    if let (Some(t), false) = (tip, hover.is_none()) {
        r.on_hover_text_at_pointer(t);
    } else if hover.is_some() {
        r.on_hover_text_at_pointer("Ledig");
    }
}

pub fn legend(ui: &mut Ui, items: &[(Color32, &str, bool)]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(16.0, 4.0);
        for (c, s, hatched) in items {
            // Farge og tekst er ett felt, så linjeskift aldri skiller dem.
            let text = ui.painter().layout_no_wrap(s.to_string(), body(13.0), DIM);
            let (all, resp) = ui.allocate_exact_size(vec2(18.0 + text.size().x, 20.0), Sense::hover());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, *s));
            let r = egui::Rect::from_center_size(all.left_center() + vec2(6.0, 0.0), vec2(12.0, 12.0));
            ui.painter().galley(egui::pos2(all.left() + 18.0, all.center().y - text.size().y / 2.0), text, DIM);
            ui.painter().rect_filled(r, 3, if *hatched { c.gamma_multiply(0.35) } else { *c });
            if *hatched {
                hatch(ui, r, *c);
            }
        }
    });
}

/// Deler et regnskap opp i segmenter, med de største appene for seg.
pub fn ledger_segs(s: &Snapshot, l: &Ledger, get: fn(&crate::model::Family) -> u64, planned: impl Fn(&str) -> bool) -> Vec<Seg> {
    let mut v = vec![];
    let mut fams: Vec<_> = s.families.iter().filter(|f| f.kind == Kind::App && get(f) > 0).collect();
    fams.sort_by_key(|f| (std::cmp::Reverse(planned(&f.key)), std::cmp::Reverse(get(f))));
    let raw: u64 = fams.iter().map(|f| get(f)).sum();
    let scale = if raw > l.apps { l.apps as f64 / raw as f64 } else { 1.0 };
    let (mut rest, mut n) = (0u64, 0);
    // Planlagte apper legges ytterst mot det ledige, så gevinsten grenser til spillrommet.
    let (plan, other): (Vec<_>, Vec<_>) = fams.into_iter().partition(|f| planned(&f.key));
    for f in &other {
        let b = (get(f) as f64 * scale) as u64;
        if b * 60 > l.total {
            v.push(Seg::new(b, APPS, f.name.clone(), f.name.clone()));
        } else {
            rest += b;
            n += 1;
        }
    }
    v.push(Seg::new(rest, APPS, "Andre apper", format!("{n} mindre apper")));
    v.push(Seg::new(
        l.windows + l.services + l.kernel + l.modified,
        WINDOWS,
        "Windows og tjenester",
        "Windows, drivere og bakgrunnstjenester",
    ));
    v.push(Seg {
        hatched: true,
        ..Seg::new(l.unexplained, UNKNOWN, "Uten kjent eier", "I bruk, men ikke knyttet til én prosess. Oftest delt minne og drivere")
    });
    for f in plan {
        let b = (get(f) as f64 * scale) as u64;
        v.push(Seg { planned: true, ..Seg::new(b, APPS, f.name.clone(), format!("{} · frigis i planen", f.name)) });
    }
    if l.cache > 0 {
        v.push(Seg::new(l.cache, CACHE, "Filbuffer, frigis ved behov", "Nylig leste filer. Windows gir plassen fra seg straks noen trenger den"));
    }
    v
}

/// Liten linjegraf fra 0 til 100 % med egen peker.
pub fn spark(ui: &mut Ui, name: &str, vals: &[f32], h: f32, unit: impl Fn(f32) -> String, max: f32, x_label: impl Fn(usize) -> String) {
    let w = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(vec2(w, h + 22.0), Sense::hover());
    let last = vals.last().copied().unwrap_or(0.0);
    text(ui, rect.left_top(), Align2::LEFT_TOP, name, body(13.0), DIM);
    text(ui, rect.right_top(), Align2::RIGHT_TOP, &unit(last), bold(14.0), TEXT);
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{name}: {}", unit(last))));
    let plot = Rect::from_min_max(pos2(rect.left(), rect.top() + 24.0), rect.right_bottom());
    ui.painter().hline(plot.x_range(), plot.bottom(), Stroke::new(1.0, LINE));
    ui.painter().hline(plot.x_range(), plot.top(), Stroke::new(1.0, LINE));
    if vals.len() < 2 || max <= 0.0 {
        return;
    }
    // Lange økter tegnes med topp per bildepunkt, så korte hopp ikke forsvinner.
    let step = vals.len().div_ceil(plot.width().max(2.0) as usize).max(1);
    let pts: Vec<Pos2> = vals
        .chunks(step)
        .enumerate()
        .map(|(i, c)| {
            let v = c.iter().copied().fold(0.0, f32::max);
            let t = (i * step) as f32 / (vals.len() - 1) as f32;
            pos2(plot.left() + t.min(1.0) * plot.width(), plot.bottom() - (v / max).clamp(0.0, 1.0) * plot.height())
        })
        .collect();
    let mut m = Mesh::default();
    let wash = APPS.gamma_multiply(0.12);
    for p in &pts {
        let i = m.vertices.len() as u32;
        m.colored_vertex(*p, wash);
        m.colored_vertex(pos2(p.x, plot.bottom()), wash);
        if i >= 2 {
            m.add_triangle(i - 2, i - 1, i);
            m.add_triangle(i - 1, i, i + 1);
        }
    }
    ui.painter().add(Shape::mesh(m));
    ui.painter().add(Shape::line(pts, Stroke::new(2.0, APPS)));
    if let Some(p) = r.hover_pos().filter(|p| p.y >= plot.top()) {
        let t = ((p.x - plot.left()) / plot.width()).clamp(0.0, 1.0);
        let i = (t * (vals.len() - 1) as f32).round() as usize;
        let at = pos2(plot.left() + i as f32 / (vals.len() - 1) as f32 * plot.width(), plot.bottom() - (vals[i] / max).clamp(0.0, 1.0) * plot.height());
        ui.painter().vline(at.x, plot.y_range(), Stroke::new(1.0, DIM));
        ui.painter().circle(at, 4.0, APPS, Stroke::new(2.0, PANEL));
        r.on_hover_text_at_pointer(format!("{}\n{}", unit(vals[i]), x_label(i)));
    }
}

pub fn cores(ui: &mut Ui, v: &[f32]) {
    let w = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(vec2(w, 62.0), Sense::hover());
    let top = v.iter().copied().fold(0.0, f32::max);
    text(ui, rect.left_top(), Align2::LEFT_TOP, "Tråder", body(13.0), DIM);
    text(ui, rect.right_top(), Align2::RIGHT_TOP, &format!("travleste {top:.0} %"), body(13.0), DIM);
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("Travleste tråd {top:.0} %")));
    let plot = Rect::from_min_max(pos2(rect.left(), rect.top() + 24.0), rect.right_bottom());
    let slot = plot.width() / v.len().max(1) as f32;
    let mut tip = None;
    for (i, c) in v.iter().enumerate() {
        let x = plot.left() + i as f32 * slot;
        let bw = (slot - 2.0).min(24.0);
        let full = Rect::from_min_max(pos2(x, plot.top()), pos2(x + bw, plot.bottom()));
        ui.painter().rect_filled(full, 2, RAISED);
        let h = (c / 100.0 * plot.height()).max(1.0);
        ui.painter().rect_filled(Rect::from_min_max(pos2(x, plot.bottom() - h), full.max), 2, APPS);
        if r.hover_pos().is_some_and(|p| p.x >= x && p.x < x + slot) {
            tip = Some(format!("Tråd {}: {c:.0} %", i + 1));
        }
    }
    if let Some(t) = tip {
        r.on_hover_text_at_pointer(t);
    }
}

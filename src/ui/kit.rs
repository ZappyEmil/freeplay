//! Controls and drawing shared by every view.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use egui::{Align2, Color32, FontId, Id, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

use super::theme::*;
use crate::fmt::gb;
use crate::i18n::t;

/// Follows "Show animations in Windows".
pub static MOTION: AtomicBool = AtomicBool::new(true);

/// Something happened that deserves to be seen moving. Called when the user does something.
pub fn stir(ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(Id::unique("stir"), now));
}

/// Moves a number to its new value over a quarter of a second, if the user caused the change.
/// What is measured changes every second, and simply appears.
pub fn glide(ui: &Ui, id: Id, to: f32) -> f32 {
    #[derive(Clone, Copy)]
    struct G(f32, f32, f64);
    const SECS: f64 = 0.26;
    if !MOTION.load(Relaxed) {
        return to;
    }
    let now = ui.input(|i| i.time);
    let at = |g: G| {
        let x = ((now - g.2) / SECS).clamp(0.0, 1.0) as f32;
        g.0 + (g.1 - g.0) * (1.0 - (1.0 - x).powi(3))
    };
    let stirred = ui.data(|d| d.get_temp::<f64>(Id::unique("stir"))).is_some_and(|t| now - t < 0.5);
    let old = ui.data(|d| d.get_temp::<G>(id));
    let g = match old {
        None => G(to, to, now - SECS),
        Some(g) if stirred && (g.1 - to).abs() > 2.0 => G(at(g), to, now),
        Some(g) if now - g.2 >= SECS => G(to, to, g.2),
        Some(g) => G(g.0, to, g.2),
    };
    ui.data_mut(|d| d.insert_temp(id, g));
    if now - g.2 < SECS && g.0 != g.1 {
        ui.request_repaint();
    }
    at(g)
}

pub fn text(ui: &Ui, pos: Pos2, a: Align2, s: &str, f: FontId, c: Color32) -> Rect {
    ui.painter().text(pos, a, s, f, c)
}

/// Cuts the text with an ellipsis when it does not fit. Returns where it ended.
pub fn fit_text(ui: &Ui, pos: Pos2, max: f32, s: &str, f: FontId, c: Color32) -> f32 {
    if max < 10.0 {
        return pos.x;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_owned(), f, c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max);
    let g = ui.painter().layout_job(job);
    let (w, h) = (g.size().x, g.size().y);
    ui.painter().galley(pos2(pos.x, pos.y - h / 2.0), g, c);
    pos.x + w
}

pub fn width(ui: &Ui, s: &str, f: FontId) -> f32 {
    ui.painter().layout_no_wrap(s.to_owned(), f, TEXT).size().x
}

pub fn say(ui: &mut Ui, s: impl Into<String>, f: FontId, c: Color32) -> Response {
    ui.label(egui::RichText::new(s).font(f).color(c))
}
pub fn heading(ui: &mut Ui, s: impl Into<String>) {
    say(ui, s, bold(17.0), TEXT);
}
pub fn note(ui: &mut Ui, s: impl Into<String>) -> Response {
    say(ui, s, body(14.0), DIM)
}

/// Text drawn by hand still has to reach a screen reader.
pub fn name(r: &Response, s: impl Into<String>) {
    let s = s.into();
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &s));
}

fn focus(ui: &Ui, r: &Response, rect: Rect) {
    if r.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), 4, Stroke::new(1.5, TEXT), StrokeKind::Outside);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    /// The one thing to do here.
    Main,
    Plain,
    /// Text only until the pointer is on it.
    Quiet,
}

pub fn button(ui: &mut Ui, s: &str, look: Look) -> Response {
    // Quiet buttons line up with the text above them.
    let pad = if look == Look::Quiet { 0.0 } else { 14.0 };
    let w = width(ui, s, medium(15.0)) + pad * 2.0;
    let (rect, r) = ui.allocate_exact_size(vec2(w, if look == Look::Quiet { 28.0 } else { 34.0 }), Sense::click());
    paint_button(ui, rect, r, s, look)
}

/// A button at a fixed place, for rows laid out by hand. `id` keeps equal texts apart.
pub fn button_at(ui: &Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, s: &str, look: Look) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    paint_button(ui, rect, r, s, look)
}

fn paint_button(ui: &Ui, rect: Rect, r: Response, s: &str, look: Look) -> Response {
    let on = ui.is_enabled();
    r.widget_info(|| WidgetInfo::labeled(Role::Button, on, s));
    let (hot, down) = (r.hovered() && on, r.is_pointer_button_down_on());
    let (fill, edge, ink) = match look {
        Look::Main => (if hot { Color32::WHITE } else { TEXT }, Color32::TRANSPARENT, INK),
        Look::Plain => (if hot { HOVER } else { RAISED }, HOVER, TEXT),
        Look::Quiet => (Color32::TRANSPARENT, Color32::TRANSPARENT, if hot { TEXT } else { DIM }),
    };
    let fade = if on { 1.0 } else { 0.45 };
    ui.painter().rect(rect, 3, fill.gamma_multiply(fade), Stroke::new(1.0, edge), StrokeKind::Inside);
    let at = rect.center() + vec2(0.0, if down { 1.0 } else { 0.0 });
    let t = text(ui, at, Align2::CENTER_CENTER, s, medium(15.0), ink.gamma_multiply(fade));
    if look == Look::Quiet {
        ui.painter().hline(t.x_range(), t.bottom() - 1.0, Stroke::new(1.0, if hot { TEXT } else { HOVER }));
    }
    focus(ui, &r, rect);
    if on { r.on_hover_cursor(egui::CursorIcon::PointingHand) } else { r }
}

/// Pick one. Returns true when it changed.
pub fn choose<T: PartialEq + Copy>(ui: &mut Ui, now: &mut T, all: &[(T, &str)]) -> bool {
    let mut hit = false;
    let pad = 13.0;
    let sizes: Vec<f32> = all.iter().map(|o| width(ui, o.1, medium(14.0)) + pad * 2.0).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(sizes.iter().sum(), 30.0), Sense::hover());
    ui.painter().rect(rect, 3, PANEL, Stroke::new(1.0, HOVER), StrokeKind::Inside);
    let mut x = rect.left();
    for ((v, s), w) in all.iter().zip(sizes) {
        let r = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
        x += w;
        let resp = ui.interact(r, ui.scope_id().with(("choose", rect.left() as i32, s)), Sense::click());
        let on = *v == *now;
        resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, *s));
        if on {
            ui.painter().rect_filled(r, 3, HOVER);
        }
        text(ui, r.center(), Align2::CENTER_CENTER, s, medium(14.0), if on || resp.hovered() { TEXT } else { DIM });
        focus(ui, &resp, r);
        if resp.clicked() && !on {
            *now = *v;
            hit = true;
        }
    }
    hit
}

/// A tick box drawn in a row the caller has already made.
pub fn tick(ui: &Ui, center: Pos2, on: bool, hot: bool) {
    let r = Rect::from_center_size(center, vec2(18.0, 18.0));
    if on {
        ui.painter().rect_filled(r, 3, TEXT);
        let p = [r.min + vec2(4.5, 9.5), r.min + vec2(7.8, 12.8), r.min + vec2(13.8, 5.8)];
        ui.painter().line(p.to_vec(), Stroke::new(2.0, INK));
    } else {
        ui.painter().rect_stroke(r, 3, Stroke::new(1.5, if hot { TEXT } else { DRAFT }), StrokeKind::Inside);
    }
}

pub fn check(ui: &mut Ui, on: &mut bool, s: &str) -> bool {
    let w = ui.available_width().min(width(ui, s, body(15.0)) + 30.0);
    let g = ui.painter().layout(s.to_owned(), body(15.0), TEXT, w - 28.0);
    let (rect, r) = ui.allocate_exact_size(vec2(w, g.size().y.max(24.0)), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, s));
    tick(ui, pos2(rect.left() + 9.0, rect.top() + 12.0), *on, r.hovered());
    ui.painter().galley(pos2(rect.left() + 28.0, rect.top() + 2.0), g, TEXT);
    focus(ui, &r, rect);
    if r.clicked() {
        *on = !*on;
    }
    r.clicked()
}

/// Slanted lines: known only as an estimate, or as a sum without an owner.
pub fn hatch(ui: &Ui, r: Rect, step: f32, s: Stroke) {
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let mut x = r.left() - r.height();
    while x < r.right() {
        p.line_segment([pos2(x, r.bottom()), pos2(x + r.height(), r.top())], s);
        x += step;
    }
}

/// A dimension line between two walls, as on a drawing, with its measure underneath.
pub fn dimension(ui: &Ui, x0: f32, x1: f32, y: f32, label: &str, c: Color32, bounds: (f32, f32)) {
    let p = ui.painter();
    let s = Stroke::new(1.0, c);
    for x in [x0, x1] {
        p.vline(x, (y - 7.0)..=(y + 4.0), s);
    }
    if x1 - x0 > 3.0 {
        p.hline(x0..=x1, y, s);
    }
    if x1 - x0 > 16.0 {
        for (x, d) in [(x0, 1.0), (x1, -1.0)] {
            p.add(egui::Shape::convex_polygon(vec![pos2(x, y), pos2(x + 7.0 * d, y - 2.6), pos2(x + 7.0 * d, y + 2.6)], c, Stroke::NONE));
        }
    }
    let w = width(ui, label, medium(14.0));
    let x = ((x0 + x1) / 2.0 - w / 2.0).clamp(bounds.0, (bounds.1 - w).max(bounds.0));
    text(ui, pos2(x, y + 5.0), Align2::LEFT_TOP, label, medium(14.0), c);
}

/// Something standing in a room.
#[derive(Clone)]
pub struct Block {
    pub key: String,
    pub name: String,
    pub size: u64,
    pub fixed: bool,
    /// Part of the size that no program is listed for.
    pub unknown: u64,
}

pub struct Room<'a> {
    pub name: &'a str,
    pub total: u64,
    /// Left for Windows at the far wall.
    pub reserve: u64,
    pub blocks: Vec<Block>,
    pub game: Option<Want<'a>>,
    /// What is missing before anything is closed.
    pub now: u64,
}

pub struct Want<'a> {
    pub name: &'a str,
    pub size: u64,
    /// Guessed, not measured.
    pub guess: bool,
}

/// Draws a room to scale. When the game does not fit it goes straight through the wall.
pub fn room(ui: &mut Ui, id: &str, m: &Room, hot: &mut Option<String>) {
    let full = ui.available_width();
    let side = full >= 640.0;
    let lw = if side { 128.0 } else { 0.0 };
    let top = if side { 6.0 } else { 26.0 };
    let (all, r) = ui.allocate_exact_size(vec2(full, top + 46.0 + 36.0), Sense::hover());
    let used: u64 = m.blocks.iter().map(|b| b.size).sum();
    let want = m.game.as_ref().map_or(0, |g| g.size);
    let end = used + want;
    let edge = m.total.saturating_sub(m.reserve);
    let summary = match &m.game {
        Some(_) if end > edge => crate::tf!("{}: mangler {}", "{}: {} short", m.name, gb(end - edge)),
        Some(_) => crate::tf!("{}: {} til overs", "{}: {} to spare", m.name, gb(edge - end)),
        None => crate::tf!("{}: {} ledig av {}", "{}: {} free of {}", m.name, gb(m.total.saturating_sub(used)), gb(m.total)),
    };
    name(&r, summary);
    let cap = gb(m.total);
    let now = (m.now > 0 && end <= edge).then(|| crate::tf!("mangler {} nå", "{} short now", gb(m.now)));
    if side {
        let y = all.top() + top + if now.is_some() { 14.0 } else { 23.0 };
        text(ui, pos2(all.left(), y), Align2::LEFT_BOTTOM, m.name, medium(15.0), TEXT);
        text(ui, pos2(all.left(), y + 1.0), Align2::LEFT_TOP, &cap, body(13.0), DIM);
        if let Some(s) = &now {
            text(ui, pos2(all.left(), y + 18.0), Align2::LEFT_TOP, s, medium(13.0), SHORT);
        }
    } else {
        let n = text(ui, all.left_top(), Align2::LEFT_TOP, m.name, medium(15.0), TEXT);
        if let Some(s) = &now {
            text(ui, pos2(n.right() + 12.0, all.top() + 1.0), Align2::LEFT_TOP, s, medium(13.0), SHORT);
        }
        text(ui, all.right_top(), Align2::RIGHT_TOP, &cap, body(13.0), DIM);
    }
    if m.total == 0 {
        return;
    }
    let x0 = all.left() + lw + 3.0;
    let span = all.right() - x0 - 6.0;
    let base = ui.scope_id().with(("room", id));
    // Zooms out just enough to show the part that sticks out.
    let scale = glide(ui, base.with("scale"), span / (m.total.max(end) as f64 / (1 << 20) as f64) as f32) as f64 / (1 << 20) as f64;
    let px = |b: u64| (b as f64 * scale) as f32;
    let (y0, y1) = (all.top() + top, all.top() + top + 46.0);
    let wall = x0 + px(m.total);
    ui.painter().rect_filled(Rect::from_min_max(pos2(x0, y0), pos2(wall, y1)), 0, PANEL);
    if m.reserve > 0 {
        hatch(ui, Rect::from_min_max(pos2(x0 + px(edge), y0), pos2(wall, y1)), 6.0, Stroke::new(1.0, HOVER));
    }

    let pointer = ui.rect_contains_pointer(all).then(|| ui.input(|i| i.pointer.hover_pos())).flatten().filter(|p| p.y >= y0 && p.y <= y1);
    let mut x = x0;
    let mut tip: Option<String> = None;
    for b in &m.blocks {
        let w = glide(ui, base.with(&b.key), px(b.size));
        if w < 0.3 {
            x += w;
            continue;
        }
        let cell = Rect::from_min_max(pos2(x, y0), pos2(x + w, y1));
        x += w;
        if pointer.is_some_and(|p| cell.contains(p)) {
            let what = if b.fixed { t("Windows, drivere og tjenester", "Windows, drivers and services") } else { &b.name };
            tip = Some(if b.unknown > 200 << 20 {
                crate::tf!("{what}\n{}\nAv dette er {} uten oppgitt eier, for eksempel delt minne.", "{what}\n{}\nOf this, {} has no listed owner, such as shared memory.", gb(b.size), gb(b.unknown))
            } else {
                format!("{what}\n{}", gb(b.size))
            });
            if !b.key.starts_with('#') {
                *hot = Some(b.key.clone());
            }
        }
        let gap = if w > 5.0 { 2.0 } else { 0.0 };
        let r = Rect::from_min_max(cell.min, pos2(cell.right() - gap, y1));
        let lit = hot.as_ref() == Some(&b.key);
        let c = match (b.fixed, lit) {
            (true, _) => FIXED,
            (_, true) => Color32::WHITE,
            _ => BLOCK,
        };
        ui.painter().rect_filled(r, 1, c);
        let ink = if b.fixed { TEXT } else { INK };
        // Half a word says nothing, so a name is shown whole or nearly so.
        let full = width(ui, &b.name, medium(13.0));
        if r.width() - 14.0 >= full.min(84.0) {
            fit_text(ui, pos2(r.left() + 8.0, r.center().y), r.width() - 12.0, &b.name, medium(13.0), ink);
        }
    }
    let start = x;
    if let Some(g) = &m.game {
        let w = glide(ui, base.with("game"), px(g.size));
        let r = Rect::from_min_max(pos2(start, y0 - 3.0), pos2(start + w, y1 + 3.0));
        if g.guess {
            ui.painter().rect_filled(r, 1, GAME.lerp_to_gamma(BASE, 0.72));
            hatch(ui, r, 9.0, Stroke::new(2.0, GAME.gamma_multiply(0.45)));
            ui.painter().rect_stroke(r, 1, Stroke::new(2.0, GAME), StrokeKind::Inside);
        } else {
            ui.painter().rect_filled(r, 1, GAME);
        }
        let line = format!("{}{}", if g.guess { "≈ " } else { "" }, gb(g.size));
        let (nw, lw) = (width(ui, g.name, bold(14.0)), width(ui, &line, medium(14.0)));
        let ink = if g.guess { TEXT } else { INK };
        let room = r.width() - 16.0;
        if g.guess && room > 40.0 {
            // A calm ground under the letters, so the hatching does not run through them.
            let ground = if room >= nw + lw + 10.0 {
                Rect::from_min_size(pos2(r.left() + 5.0, r.center().y - 11.0), vec2(nw + lw + 18.0, 22.0))
            } else {
                Rect::from_center_size(r.center(), vec2((lw + 12.0).min(r.width() - 8.0), 22.0))
            };
            ui.painter().rect_filled(ground, 2, GAME.lerp_to_gamma(BASE, 0.80));
        }
        if room >= nw + lw + 10.0 {
            text(ui, pos2(r.left() + 9.0, r.center().y), Align2::LEFT_CENTER, g.name, bold(14.0), ink);
            text(ui, pos2(r.left() + 19.0 + nw, r.center().y), Align2::LEFT_CENTER, &line, medium(14.0), ink);
        } else if room >= lw - 8.0 {
            text(ui, r.center(), Align2::CENTER_CENTER, &line, medium(14.0), ink);
        }
        x = r.right();
        if pointer.is_some_and(|p| r.contains(p)) {
            let how = if g.guess { t("anslag", "estimate") } else { t("målt", "measured") };
            tip = Some(format!("{}\n{} ({how})", g.name, gb(g.size)));
        }
    }
    // Walls and floor last, so whatever sticks out visibly breaks through.
    let s = Stroke::new(2.0, TEXT);
    ui.painter().vline(x0 - 2.0, (y0 - 6.0)..=(y1 + 1.0), s);
    ui.painter().hline((x0 - 3.0)..=(wall + 1.0), y1 + 1.0 + if m.game.is_some() { 3.0 } else { 1.0 }, Stroke::new(1.0, DRAFT));
    if x > wall + 1.0 {
        ui.painter().vline(wall, (y0 - 8.0)..=(y1 + 6.0), Stroke::new(3.0, SHORT));
    } else {
        ui.painter().vline(wall, (y0 - 6.0)..=(y1 + 1.0), s);
    }
    let bounds = (x0, all.right());
    let y = y1 + 13.0;
    let lim = x0 + px(edge);
    match &m.game {
        Some(_) if end > edge => dimension(ui, lim, x.max(lim), y, &crate::tf!("mangler {}", "{} short", gb(end - edge)), SHORT, bounds),
        Some(_) => dimension(ui, x, lim, y, &crate::tf!("{} til overs", "{} to spare", gb(edge - end)), TEXT, bounds),
        None => dimension(ui, x, wall, y, &crate::tf!("{} ledig", "{} free", gb(m.total.saturating_sub(used))), TEXT, bounds),
    }
    if tip.is_none() && pointer.is_some_and(|p| p.x > lim && p.x < wall) && m.reserve > 0 {
        tip = Some(crate::tf!("{} holdes av til Windows", "{} kept for Windows", gb(m.reserve)));
    }
    if let Some(s) = tip {
        r.on_hover_text_at_pointer(s);
    }
}

/// A tile with the first letter, for programs without an icon.
pub fn letter(ui: &Ui, r: Rect, name: &str) {
    ui.painter().rect_filled(r, 3, HOVER);
    let c = name.chars().next().unwrap_or('?').to_uppercase().to_string();
    text(ui, r.center(), Align2::CENTER_CENTER, &c, bold(r.height() * 0.58), TEXT);
}

pub fn arrow(ui: &Ui, at: Pos2, down: bool, c: Color32) {
    let p = if down {
        vec![at + vec2(-4.0, -2.0), at + vec2(0.0, 2.5), at + vec2(4.0, -2.0)]
    } else {
        vec![at + vec2(-2.0, -4.0), at + vec2(2.5, 0.0), at + vec2(-2.0, 4.0)]
    };
    ui.painter().line(p, Stroke::new(1.5, c));
}

pub fn rule(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, LINE));
}

//! Everything that is running, gathered into apps.

use egui::{Align2, Key, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

use super::kit::*;
use super::ready::blocks;
use super::theme::*;
use super::{App, Sheet};
use crate::act::Place;
use crate::fmt::{MB, dec, delta, gb, span};
use crate::i18n::t;
use crate::model::{Family, Kind, Snapshot};
use crate::tf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Ram,
    Vram,
    Cpu,
    Gpu,
    Io,
    Name,
}

#[derive(Default)]
pub struct AppsState {
    pub find: String,
    pub sort: Sort,
    /// Services and Windows too.
    pub all: bool,
    pub open: Option<String>,
}

/// Column, label, right edge measured from the right.
fn columns(w: f32, card: bool) -> Vec<(Sort, &'static str, f32)> {
    let mut v = vec![(Sort::Cpu, t("Prosessor", "Processor"), 0.0)];
    if w >= 640.0 {
        v.insert(0, (Sort::Gpu, t("Skjermkort", "Graphics"), 0.0));
    }
    if w >= 860.0 {
        v.push((Sort::Io, "Disk", 0.0));
    }
    if card {
        v.insert(0, (Sort::Vram, if w < 640.0 { "VRAM" } else { t("Skjermminne", "Video mem.") }, 0.0));
    }
    v.insert(0, (Sort::Ram, "RAM", 0.0));
    let step = if w < 640.0 { 88.0 } else { 104.0 };
    let n = v.len();
    for (i, c) in v.iter_mut().enumerate() {
        c.2 = (n - 1 - i) as f32 * step + 12.0;
    }
    v
}

fn small(v: f32) -> String {
    if v < 0.05 { "–".into() } else { crate::fmt::pct(v as f64 / 100.0) }
}

impl App {
    pub(super) fn apps_view(&mut self, ui: &mut Ui, s: &Snapshot) {
        say(ui, t("Hva som er åpent nå", "What is open now"), bold(30.0), TEXT);
        ui.add_space(8.0);
        let mut hot = self.hot.take();
        room(ui, "apps-ram", &Room { name: "RAM", total: s.mem.total, reserve: 0, blocks: blocks(s, &s.ram, |f| f.ram, |_| false, None), game: None, now: 0 }, &mut hot);
        if let Some(c) = s.own_vram() {
            room(ui, "apps-vram", &Room { name: t("Skjermminne", "Video memory"), total: c.total, reserve: 0, blocks: blocks(s, &s.vram, |f| f.vram, |_| false, None), game: None, now: 0 }, &mut hot);
        }
        self.hot = hot;
        note(ui, tf!(
            "Av ledig RAM er {} filer Windows har lest før og gir fra seg med en gang noen trenger plassen. Å tømme det gir ingenting.",
            "Of the free RAM, {} is files Windows has read before and hands over the moment someone needs the room. Clearing it gains nothing.",
            gb(s.ram.cache)
        ));
        if !s.missing.is_empty() {
            note(ui, tf!("Windows svarte ikke på: {}. De tallene mangler.", "Windows did not answer: {}. Those figures are missing.", s.missing.join(", ")));
        }
        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            let e = egui::TextEdit::singleline(&mut self.apps.find).hint_text(t("Søk etter app", "Find an app")).desired_width(200.0).margin(egui::Margin::symmetric(10, 7));
            let r = ui.add(e);
            if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                self.apps.find.clear();
            }
            check(ui, &mut self.apps.all, t("Vis også Windows og tjenester", "Show Windows and services too"));
        });
        ui.add_space(6.0);

        let w = ui.available_width();
        let cols = columns(w, s.own_vram().is_some());
        let (h, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
        let mut head = |ui: &mut Ui, sort: Sort, label: &str, right: Option<f32>| {
            let on = self.apps.sort == sort;
            let f = if on { bold(13.0) } else { body(13.0) };
            let lw = width(ui, label, f.clone());
            let r = match right {
                Some(x) => Rect::from_min_max(pos2(x - lw - 14.0, h.top()), pos2(x + 4.0, h.bottom())),
                None => Rect::from_min_size(pos2(h.left() + 44.0, h.top()), vec2(lw + 18.0, h.height())),
            };
            let resp = ui.interact(r, ui.scope_id().with(("sort", sort as u8)), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, tf!("Sorter etter {label}", "Sort by {label}")));
            let c = if on || resp.hovered() { TEXT } else { DIM };
            let x = right.unwrap_or(h.left() + 48.0 + lw);
            text(ui, pos2(x, h.center().y), Align2::RIGHT_CENTER, label, f, c);
            if on {
                arrow(ui, pos2(x - lw - 8.0, h.center().y), true, c);
            }
            if resp.clicked() {
                self.apps.sort = sort;
            }
        };
        head(ui, Sort::Name, t("Navn", "Name"), None);
        for (sort, label, off) in &cols {
            head(ui, *sort, label, Some(h.right() - off));
        }

        let find = self.apps.find.to_lowercase();
        let mut list: Vec<&Family> = s
            .families
            .iter()
            .filter(|f| self.apps.all || f.kind == Kind::App)
            .filter(|f| find.is_empty() || f.name.to_lowercase().contains(&find) || f.key.contains(&find))
            .collect();
        match self.apps.sort {
            Sort::Ram => {}
            Sort::Vram => list.sort_by_key(|f| std::cmp::Reverse(f.vram)),
            Sort::Cpu => list.sort_by(|a, b| b.cpu.total_cmp(&a.cpu)),
            Sort::Gpu => list.sort_by(|a, b| b.gpu.total_cmp(&a.gpu)),
            Sort::Io => list.sort_by(|a, b| b.io.total_cmp(&a.io)),
            Sort::Name => list.sort_by_key(|f| f.name.to_lowercase()),
        }
        if list.is_empty() {
            ui.add_space(12.0);
            note(ui, tf!("Ingen åpne apper heter noe med «{}».", "No open app matches “{}”.", self.apps.find));
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for f in list {
                self.family_row(ui, s, f, &cols);
            }
        });
    }

    fn family_row(&mut self, ui: &mut Ui, s: &Snapshot, f: &Family, cols: &[(Sort, &'static str, f32)]) {
        let w = ui.available_width();
        let open = self.apps.open.as_ref() == Some(&f.key);
        let (r, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click());
        if !ui.is_rect_visible(r) && !open {
            return;
        }
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, open, format!("{}, {} RAM", f.name, gb(f.ram))));
        if ui.rect_contains_pointer(r) {
            self.hot = Some(f.key.clone());
        }
        if open || self.hot.as_ref() == Some(&f.key) {
            ui.painter().rect_filled(r, 2, PANEL);
        }
        if !open {
            ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
        }
        arrow(ui, pos2(r.left() + 9.0, r.center().y), open, DIM);
        self.icons.draw(ui, pos2(r.left() + 32.0, r.center().y), f.path.as_deref(), &f.name);
        let limit = r.right() - cols[0].2 - 72.0;
        let end = fit_text(ui, pos2(r.left() + 52.0, r.center().y), limit - r.left() - 52.0, &f.name, medium(15.0), TEXT);
        let first = self.live.lock().unwrap().first.get(&f.key).copied();
        let grown = first.map_or(0, |x| f.ram.saturating_sub(x.1));
        let tag = if grown > 300 * MB {
            delta(grown as i64)
        } else if f.startup && f.closable() {
            t("starter med Windows", "starts with Windows").to_string()
        } else {
            String::new()
        };
        if end + 14.0 + width(ui, &tag, body(13.0)) < limit {
            text(ui, pos2(end + 12.0, r.center().y + 0.5), Align2::LEFT_CENTER, &tag, body(13.0), DIM);
        }
        for (c, _, off) in cols {
            let v = match c {
                Sort::Ram => gb(f.ram),
                Sort::Vram => if f.vram < MB { "–".into() } else { gb(f.vram) },
                Sort::Cpu => small(f.cpu),
                Sort::Gpu => small(f.gpu),
                Sort::Io => if f.io < 1e5 { "–".into() } else { format!("{} MB/s", dec(f.io / MB as f64, 1)) },
                Sort::Name => continue,
            };
            let on = self.apps.sort == *c;
            text(ui, pos2(r.right() - off, r.center().y), Align2::RIGHT_CENTER, &v, if on { medium(15.0) } else { body(15.0) }, if v == "–" { FIXED } else if on { TEXT } else { DIM });
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(r, 2, Stroke::new(1.5, TEXT), StrokeKind::Inside);
        }
        if resp.clicked() {
            self.apps.open = if open { None } else { Some(f.key.clone()) };
        }
        if open {
            egui::Frame::new().fill(PANEL).inner_margin(egui::Margin { left: 52, right: 16, top: 2, bottom: 16 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(18.0, 6.0);
                self.family_detail(ui, s, f, first);
            });
        }
    }

    fn family_detail(&mut self, ui: &mut Ui, s: &Snapshot, f: &Family, first: Option<(std::time::Instant, u64)>) {
        let what = match f.kind {
            Kind::App if f.is_work() => t("App du kan lukke. Kan ha ulagret arbeid eller en jobb i gang.", "An app you can close. May have unsaved work or a job running."),
            Kind::App => t("App du kan lukke.", "An app you can close."),
            Kind::Service => t("Tjeneste som starter med Windows. Spillrom foreslår aldri å stoppe slike.", "A service that starts with Windows. Spillrom never suggests stopping these."),
            Kind::System => t("Del av Windows.", "Part of Windows."),
        };
        note(ui, what);
        if let Some((at, ram)) = first {
            let secs = s.at.saturating_duration_since(at).as_secs_f64();
            if secs >= 60.0 {
                note(ui, tf!("{} RAM på {}. Reserverer {} i alt.", "{} RAM in {}. Reserves {} in total.", delta(f.ram as i64 - ram as i64), span(secs), gb(f.commit)));
            }
        }
        ui.add_space(4.0);
        // Equal helpers are one line, with how many there are.
        let mut by: Vec<(String, usize, u64, u64)> = vec![];
        for p in &f.procs {
            match by.iter_mut().find(|x| x.0 == p.name) {
                Some(x) => (x.1, x.2, x.3) = (x.1 + 1, x.2 + p.ram, x.3 + p.vram),
                None => by.push((p.name.clone(), 1, p.ram, p.vram)),
            }
        }
        by.sort_by_key(|x| std::cmp::Reverse(x.2));
        let n = by.len();
        for (name, k, ram, vram) in by.into_iter().take(8) {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(620.0), 22.0), Sense::hover());
            let left = if k > 1 { format!("{name} × {k}") } else { name };
            fit_text(ui, r.left_center(), r.width() - 190.0, &left, body(14.0), DIM);
            text(ui, pos2(r.right() - 90.0, r.center().y), Align2::RIGHT_CENTER, &gb(ram), body(14.0), DIM);
            if vram > MB {
                text(ui, r.right_center(), Align2::RIGHT_CENTER, &gb(vram), body(14.0), DIM);
            }
        }
        if n > 8 {
            note(ui, tf!("og {} til", "and {} more", n - 8));
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if f.closable() {
                if button(ui, t("Be appen lukke seg …", "Ask the app to close …"), Look::Plain).clicked() {
                    self.sheet = Some(Sheet::Close(vec![f.key.clone()]));
                }
                let mine = self.settings.keep.contains(&f.key);
                let l = if mine { t("Kan foreslås igjen", "Allow suggestions again") } else { t("Aldri foreslå å lukke", "Never suggest closing") };
                if button(ui, l, Look::Quiet).clicked() {
                    if !self.settings.keep.remove(&f.key) {
                        self.settings.keep.insert(f.key.clone());
                    }
                    self.planned = None;
                    self.save();
                }
            }
            if let Some(d) = f.path.as_ref().and_then(|p| p.rsplit_once('\\')).filter(|_| f.kind != Kind::System)
                && button(ui, t("Åpne mappen", "Open folder"), Look::Quiet).clicked()
            {
                self.open(Place::Folder(d.0.into()));
            }
            if f.kind == Kind::App
                && let Some(p) = f.path.as_ref().filter(|p| f.windowed && crate::model::known(&f.key).is_none() && !self.games.iter().any(|g| g.owns(p)) && !f.is_work())
                && button(ui, t("Dette er et spill", "This is a game"), Look::Quiet).clicked()
            {
                self.add_game(p);
                self.view = super::View::Ready;
            }
        });
    }
}

use std::collections::HashSet;

use eframe::egui::{self, Align, Align2, Color32, Layout, Rect, RichText, ScrollArea, Sense, Ui, WidgetInfo, Role, pos2, vec2};

use super::theme::*;
use super::widgets::*;
use super::{App, View};
use crate::fit::{self, Need};
use crate::fmt::{clock, count, dec, delta, gb, rate};
use crate::model::{self, Family, GB, Kind, Level, Snapshot};
use crate::plan::What;
use crate::session::Session;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Col {
    Name,
    Ram,
    Commit,
    Vram,
    Cpu,
    Gpu,
    Io,
}

pub struct AppsState {
    pub sort: Col,
    pub desc: bool,
    pub filter: String,
    pub open: HashSet<String>,
    pub all: bool,
}

impl Default for AppsState {
    fn default() -> Self {
        Self { sort: Col::Ram, desc: true, filter: String::new(), open: HashSet::new(), all: false }
    }
}

fn scroll(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, add);
}

fn level_mark(ui: &mut Ui, l: Level) {
    let (c, t) = match l {
        Level::Pressed => (BAD, "Trangt"),
        Level::Watch => (WARN, "Følg med"),
        Level::Info => (DIM, "Greit å vite"),
    };
    let (r, _) = ui.allocate_exact_size(vec2(96.0, 20.0), Sense::hover());
    ui.painter().circle_filled(pos2(r.left() + 5.0, r.center().y), 4.0, c);
    text(ui, pos2(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, t, body(13.0), c);
}

impl App {
    fn strips(&self, ui: &mut Ui, s: &Snapshot) {
        let need = |b: u64, reserve: u64| (b > 0).then_some(b + reserve);
        let planned = |k: &str| self.plan.has_app(k);
        let gain = self.plan.gain(s);
        strip(ui, Strip {
            name: "Minne (RAM)",
            right: format!("{} kan brukes av {}", gb(s.mem.available), gb(s.mem.total)),
            total: s.ram.total,
            segs: ledger_segs(s, &s.ram, |f| f.ram, planned),
            open: s.mem.available + gain.ram,
            need: need(self.need.ram, fit::RAM_RESERVE),
        });
        ui.add_space(8.0);
        if let Some(g) = &s.gpu {
            strip(ui, Strip {
                name: "Skjermminne (VRAM)",
                right: format!("{} ledig av {}", gb(g.total.saturating_sub(g.used)), gb(g.total)),
                total: s.vram.total,
                segs: ledger_segs(s, &s.vram, |f| f.vram, planned),
                open: g.total.saturating_sub(g.used) + gain.vram,
                need: need(self.need.vram, fit::VRAM_RESERVE),
            });
        } else {
            note(ui, "Skjermminnet kan ikke leses på denne maskinen.");
        }
        ui.add_space(8.0);
        strip(ui, Strip {
            name: "Reservert minne (RAM og sidefil)",
            right: format!("{} igjen av {}", gb(s.commit.free), gb(s.commit.total)),
            total: s.commit.total,
            segs: ledger_segs(s, &s.commit, |f| f.commit, planned),
            open: s.commit.free + gain.commit,
            need: need(self.need.ram, 0),
        });
        ui.add_space(8.0);
        Self::ledger_legend(ui);
    }

    fn disk_strips(&self, ui: &mut Ui, s: &Snapshot) {
        for v in s.volumes.iter().filter(|v| v.total > 20 * GB as u64) {
            strip(ui, Strip {
                name: &format!("Disk {}:", v.letter),
                right: format!("{} ledig av {}", gb(v.free), gb(v.total)),
                total: v.total,
                segs: self.disk.segments(v, &self.plan),
                open: v.free,
                need: None,
            });
            ui.add_space(8.0);
        }
        legend(ui, &[
            (APPS, "Filer og programmer", false),
            (REBUILD, "Kan gjenskapes", false),
            (REVIEW, "Se på selv", false),
            (UNKNOWN, "Windows, eller ikke skannet", false),
            (UNKNOWN, "Ikke lesbart", true),
            (RAISED, "Ledig", false),
        ]);
    }

    fn ledger_legend(ui: &mut Ui) {
        legend(ui, &[
            (APPS, "Apper", false),
            (WINDOWS, "Windows og tjenester", false),
            (UNKNOWN, "Uten kjent eier", true),
            (CACHE, "Filbuffer, frigis ved behov", false),
            (RAISED, "Ledig", false),
        ]);
    }

    pub(super) fn now(&mut self, ui: &mut Ui, s: &Snapshot) {
        let hist = self.live.lock().unwrap().history.clone();
        let found = model::diagnose(s, &hist);
        let worst = found.iter().find(|f| f.level > Level::Info);
        scroll(ui, "nå", |ui| {
            ui.label(RichText::new(worst.map_or("Det er god plass på maskinen nå", |f| &f.title)).font(bold(26.0)));
            note(ui, worst.map_or_else(
                || format!("{} minne og {} skjermminne kan tas i bruk.", gb(s.mem.available), gb(s.vram.free)),
                |f| f.detail.clone(),
            ));
            if let Some(l) = self.plan_line(s) {
                note(ui, l);
            }
            ui.add_space(12.0);
            card(ui, |ui| {
                self.strips(ui, s);
            });
            ui.add_space(12.0);
            card(ui, |ui| self.disk_strips(ui, s));
            ui.add_space(12.0);
            let load = |ui: &mut Ui| {
                card(ui, |ui| {
                    title(ui, "Belastning siste to minutter");
                    ui.add_space(4.0);
                    let ago = |n: usize| move |i: usize| format!("{} s siden", n - 1 - i);
                    let cpu: Vec<f32> = hist.iter().map(|p| p.cpu).collect();
                    let gpu: Vec<f32> = hist.iter().map(|p| p.gpu).collect();
                    spark(ui, "Prosessor", &cpu, 44.0, |v| format!("{v:.0} %"), 100.0, ago(cpu.len()));
                    ui.add_space(6.0);
                    spark(ui, "Skjermkort", &gpu, 44.0, |v| format!("{v:.0} %"), 100.0, ago(gpu.len()));
                    ui.add_space(6.0);
                    cores(ui, &s.cores);
                });
            };
            let mut open_view = None;
            let list = |ui: &mut Ui| {
                card(ui, |ui| {
                    title(ui, "Største apper nå");
                    ui.add_space(2.0);
                    for f in s.families.iter().filter(|f| f.kind == Kind::App).take(5) {
                        ui.horizontal(|ui| {
                            let w = ui.available_width() - 200.0;
                            let (r, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
                            fit_text(ui, r.left_center(), w, &f.name, body(14.0), TEXT);
                            let (r, _) = ui.allocate_exact_size(vec2(190.0, 22.0), Sense::hover());
                            text(ui, r.left_center() + vec2(84.0, 0.0), Align2::RIGHT_CENTER, &format!("{} RAM", gb(f.ram)), body(13.5), TEXT);
                            text(ui, r.right_center(), Align2::RIGHT_CENTER, &format!("{} VRAM", gb(f.vram)), body(13.5), DIM);
                        });
                    }
                    let other: Vec<_> = found.iter().filter(|f| worst.is_none_or(|w| w.title != f.title)).collect();
                    ui.add_space(8.0);
                    if !other.is_empty() {
                        title(ui, "Verdt å vite");
                        ui.add_space(2.0);
                    }
                    for f in other.into_iter().take(5) {
                        ui.horizontal_top(|ui| {
                            level_mark(ui, f.level);
                            ui.vertical(|ui| {
                                ui.label(&f.title);
                                note(ui, &f.detail);
                            });
                        });
                        ui.add_space(6.0);
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Se appene").clicked() {
                            open_view = Some(View::Apps);
                        }
                        if ui.button("Finn plass på disk").clicked() {
                            open_view = Some(View::Disk);
                        }
                    });
                });
            };
            two_columns(ui, 0.55, list, load);
            if let Some(v) = open_view {
                self.view = v;
            }
        });
    }

    pub(super) fn apps_view(&mut self, ui: &mut Ui, s: &Snapshot) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Apper").font(bold(26.0)));
            ui.add_space(12.0);
            ui.add(egui::TextEdit::singleline(&mut self.apps.filter).hint_text("Søk etter app eller prosess").desired_width(230.0).margin(vec2(10.0, 7.0)));
            ui.checkbox(&mut self.apps.all, "Vis også Windows");
        });
        note(ui, format!(
            "{} prosesser er samlet under appen som startet dem. RAM er det appen bruker alene.{}",
            count(s.proc_count as u64),
            if s.no_path > 0 { format!(" {} kan ikke identifiseres.", s.no_path) } else { String::new() }
        ));
        ui.add_space(8.0);

        let q = self.apps.filter.trim().to_lowercase();
        let mut fams: Vec<&Family> = s
            .families
            .iter()
            .filter(|f| self.apps.all || !q.is_empty() || f.kind != Kind::System)
            .filter(|f| q.is_empty() || f.name.to_lowercase().contains(&q) || f.procs.iter().any(|p| p.name.to_lowercase().contains(&q)))
            .collect();
        let by = self.apps.sort;
        fams.sort_by(|a, b| {
            let o = match by {
                Col::Name => b.name.to_lowercase().cmp(&a.name.to_lowercase()),
                Col::Ram => a.ram.cmp(&b.ram),
                Col::Commit => a.commit.cmp(&b.commit),
                Col::Vram => a.vram.cmp(&b.vram),
                Col::Cpu => a.cpu.total_cmp(&b.cpu),
                Col::Gpu => a.gpu.total_cmp(&b.gpu),
                Col::Io => a.io.total_cmp(&b.io),
            }
            .then_with(|| a.ram.cmp(&b.ram));
            if self.apps.desc { o.reverse() } else { o }
        });

        let w = ui.available_width() - 14.0;
        let mut cols: Vec<(Col, &str, f32)> = vec![(Col::Ram, "RAM", 84.0), (Col::Vram, "VRAM", 84.0), (Col::Cpu, "CPU", 66.0)];
        if w > 780.0 {
            cols.insert(1, (Col::Commit, "Reservert", 92.0));
            cols.push((Col::Gpu, "GPU", 66.0));
            cols.push((Col::Io, "Disk", 92.0));
        }
        const PLAN_W: f32 = 112.0;
        let name_w = w - cols.iter().map(|c| c.2).sum::<f32>() - PLAN_W;

        let (head, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
        let mut x = head.left();
        for (c, label, cw) in std::iter::once((Col::Name, "App", name_w)).chain(cols.iter().copied()) {
            let r = Rect::from_min_size(pos2(x, head.top()), vec2(cw, 28.0));
            let resp = ui.interact(r, ui.scope_id().with(("sort", label)), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Sorter etter {label}")));
            let on = self.apps.sort == c;
            let col = if on || resp.hovered() { TEXT } else { DIM };
            let right = c != Col::Name;
            let anchor = if right { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER };
            let at = if right { r.right_center() } else { r.left_center() + vec2(26.0, 0.0) };
            let tr = text(ui, at, anchor, label, if on { bold(13.0) } else { body(13.0) }, col);
            if on {
                let cx = if right { tr.left() - 9.0 } else { tr.right() + 9.0 };
                arrow(ui, pos2(cx, r.center().y), if self.apps.desc { Dir::Down } else { Dir::Up }, col);
            }
            if resp.clicked() {
                if on {
                    self.apps.desc = !self.apps.desc;
                } else {
                    (self.apps.sort, self.apps.desc) = (c, true);
                }
            }
            x += cw;
        }
        ui.painter().hline(head.x_range(), head.bottom(), egui::Stroke::new(1.0, LINE));
        if fams.is_empty() {
            ui.add_space(20.0);
            ui.label("Ingen apper passer til søket.");
            return;
        }

        enum Row<'a> {
            Fam(&'a Family),
            Proc(&'a model::Proc),
        }
        let mut rows = vec![];
        for f in fams {
            rows.push(Row::Fam(f));
            if self.apps.open.contains(&f.key) {
                rows.extend(f.procs.iter().map(Row::Proc));
            }
        }
        let top = s.families.iter().map(|f| f.ram).max().unwrap_or(1).max(1);
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().auto_shrink(false).show_rows(ui, 38.0, rows.len(), |ui, range| {
            for row in &rows[range] {
                let (rect, _) = ui.allocate_exact_size(vec2(w, 38.0), Sense::hover());
                let (vals, name, fam) = match row {
                    Row::Fam(f) => ((f.ram, f.commit, f.vram, f.cpu, f.gpu, f.io), f.name.clone(), Some(*f)),
                    Row::Proc(p) => ((p.ram, p.commit, p.vram, p.cpu, p.gpu, p.io), format!("{}  ·  {}", p.name, p.pid), None),
                };
                let mid = rect.center().y;
                let left = Rect::from_min_size(rect.min, vec2(w - PLAN_W, 38.0));
                let id = match row {
                    Row::Fam(f) => ui.scope_id().with(("fam", &f.key)),
                    Row::Proc(p) => ui.scope_id().with(("proc", p.pid)),
                };
                let r = ui.interact(left, id, if fam.is_some() { Sense::click() } else { Sense::hover() });
                if r.hovered() {
                    ui.painter().rect_filled(rect, 6, PANEL);
                }
                let mut nx = rect.left() + 26.0;
                if let Some(f) = fam {
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{}, {} RAM", f.name, gb(f.ram))));
                    let open = self.apps.open.contains(&f.key);
                    arrow(ui, pos2(rect.left() + 11.0, mid), if open { Dir::Down } else { Dir::Right }, DIM);
                    // Tynn strek: andel av den største appen.
                    let max = (name_w - 60.0).max(20.0);
                    let bar = Rect::from_min_size(pos2(nx, rect.bottom() - 5.0), vec2(max * f.ram as f32 / top as f32, 2.0));
                    ui.painter().rect_filled(bar, 1, if f.kind == Kind::App { APPS } else { WINDOWS });
                    if r.clicked() && !self.apps.open.remove(&f.key) {
                        self.apps.open.insert(f.key.clone());
                    }
                } else {
                    nx += 18.0;
                }
                fit_text(ui, pos2(nx, mid - if fam.is_some() { 2.0 } else { 0.0 }), rect.left() + name_w - nx - 14.0, &name, body(14.0), if fam.is_some() { TEXT } else { DIM });
                let mut x = rect.left() + name_w;
                let blank = |b: u64| if b < 1 << 20 { "–".into() } else { gb(b) };
                let p = |v: f32| if v < 0.1 { "–".into() } else { format!("{} %", dec(v as f64, 1)) };
                for (c, _, cw) in &cols {
                    x += cw;
                    let t = match c {
                        Col::Ram => gb(vals.0),
                        Col::Commit => blank(vals.1),
                        Col::Vram => blank(vals.2),
                        Col::Cpu => p(vals.3),
                        Col::Gpu => p(vals.4),
                        _ => rate(vals.5),
                    };
                    text(ui, pos2(x, mid), Align2::RIGHT_CENTER, &t, body(13.5), if *c == self.apps.sort && fam.is_some() { TEXT } else { DIM });
                }
                match row {
                    Row::Fam(f) => {
                        let why = match f.kind {
                            Kind::App => format!("{} prosesser. Klikk for å se dem.", f.procs.len()),
                            Kind::Service => "Bakgrunnstjeneste. Styres i appens egne innstillinger, derfor ikke med i planer.".into(),
                            Kind::System => "Del av Windows. Kan ikke legges i en plan.".into(),
                        };
                        r.on_hover_text(why);
                        if f.closable() {
                            let b = Rect::from_center_size(pos2(rect.right() - 48.0, mid), vec2(92.0, 28.0));
                            let on = self.plan.has_app(&f.key);
                            let mut side = ui.new_child(egui::UiBuilder::new().id_salt(("plan", &f.key)).max_rect(b).layout(Layout::centered_and_justified(egui::Direction::LeftToRight)));
                            if side.add(egui::Button::new(RichText::new(if on { "I planen" } else { "Til plan" }).font(body(13.0))).selected(on)).clicked() {
                                self.plan.toggle_app(f);
                            }
                        }
                    }
                    Row::Proc(p) => {
                        r.on_hover_text(p.path.as_deref().unwrap_or("Windows oppgir ikke stien til denne prosessen."));
                    }
                }
            }
        });
    }

    pub(super) fn fit_view(&mut self, ui: &mut Ui, s: &Snapshot) {
        scroll(ui, "plass", |ui| {
            let m = fit::margin(s, self.need);
            let empty = self.need == Need::default();
            let head = if empty {
                "Hva trenger spillet?"
            } else if m.fits() {
                "Det er plass nå"
            } else {
                "Det er ikke plass ennå"
            };
            ui.label(RichText::new(head).font(bold(26.0)));
            note(ui, "Velg hvor mye minne spillet bør få. Spillrom holder av 1,5 GB RAM og 0,5 GB skjermminne til Windows i tillegg.");
            ui.add_space(12.0);
            card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (n, ram, vram) in [("Lett", 6.0, 4.0), ("Krevende", 14.0, 10.0), ("Svært krevende", 20.0, 14.0)] {
                        let v = Need { ram: (ram * GB) as u64, vram: (vram * GB) as u64 };
                        if ui.add(egui::Button::new(n).selected(self.need == v)).on_hover_text(format!("{ram:.0} GB RAM og {vram:.0} GB skjermminne")).clicked() {
                            self.need = v;
                        }
                    }
                    if !empty && ui.button("Nullstill").clicked() {
                        self.need = Need::default();
                    }
                });
                note(ui, "Nivåene er grove utgangspunkt, ikke krav fra bestemte spill. Kjør en økt for å måle ditt eget spill.");
                ui.add_space(6.0);
                let vmax = s.gpu.as_ref().map_or(0.0, |g| g.total as f64 / GB);
                for (name, v, max) in [("RAM", &mut self.need.ram, s.mem.total as f64 / GB), ("Skjermminne", &mut self.need.vram, vmax)] {
                    ui.horizontal(|ui| {
                        field(ui, 96.0, name);
                        let mut g = *v as f64 / GB;
                        let sl = egui::Slider::new(&mut g, 0.0..=max.floor()).step_by(0.5).custom_formatter(|v, _| format!("{} GB", dec(v, 1)));
                        if ui.add(sl).changed() {
                            *v = (g * GB) as u64;
                        }
                    });
                }
            });
            ui.add_space(12.0);
            card(ui, |ui| {
                self.strips(ui, s);
            });
            if empty {
                return;
            }
            ui.add_space(12.0);
            card(ui, |ui| {
                if m.fits() {
                    title(ui, "Du trenger ikke lukke noe");
                    note(ui, format!("Etter spillet er det fortsatt omtrent {} RAM og {} skjermminne til overs.", gb(m.ram as u64), gb(m.vram as u64)));
                    return;
                }
                let sug = fit::suggest(s, self.need, &self.keep);
                let lack: Vec<String> = [("RAM", m.ram), ("skjermminne", m.vram), ("reservert minne", m.commit)]
                    .iter()
                    .filter(|x| x.1 < 0)
                    .map(|x| format!("{} {}", gb(x.1.unsigned_abs()), x.0))
                    .collect();
                title(ui, &match (sug.close.len(), sug.after.fits()) {
                    (0, _) => "Å lukke apper hjelper ikke nok".to_string(),
                    (1, true) => "Det holder å lukke én app".into(),
                    (n, true) => format!("Det holder å lukke {n} apper"),
                    (n, false) => format!("Selv om du lukker {n} apper, blir det for trangt"),
                });
                note(ui, format!("Det mangler {}.", lack.join(" og ")));
                if sug.after.fits() && sug.close.iter().any(|k| s.family(k).is_some_and(Family::is_work)) {
                    note(ui, "Å lukke alle andre apper er ikke nok, derfor er en app med mulig ulagret arbeid med.");
                }
                ui.add_space(6.0);
                for k in &sug.close {
                    let Some(f) = s.family(k) else { continue };
                    let narrow = ui.available_width() < 640.0;
                    let warn = |ui: &mut Ui| ui.label(RichText::new("Kan ha ulagret arbeid").color(WARN).font(body(13.0)));
                    ui.horizontal(|ui| {
                        let w = if narrow { 130.0 } else { 190.0 };
                        let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
                        fit_text(ui, r.left_center(), w - 4.0, &f.name, bold(14.0), TEXT);
                        note(ui, format!("{} RAM, {} skjermminne", gb(f.ram), gb(f.vram)));
                        if f.is_work() && !narrow {
                            warn(ui);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Behold").on_hover_text("Finn en løsning uten denne").clicked() {
                                self.keep.insert(f.key.clone());
                            }
                        });
                    });
                    if f.is_work() && narrow {
                        warn(ui);
                    }
                }
                if !sug.after.fits() {
                    note(ui, "Prøv et lavere behov, for eksempel lavere teksturkvalitet hvis det er skjermminne som mangler.");
                }
                if !self.keep.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        note(ui, "Beholdes:");
                        let mut names: Vec<_> = self.keep.iter().cloned().collect();
                        names.sort();
                        for k in names {
                            let n = s.family(&k).map_or(k.clone(), |f| f.name.clone());
                            if ui.button(n).on_hover_text("Klikk for å la den foreslås igjen").clicked() {
                                self.keep.remove(&k);
                            }
                        }
                    });
                }
                let new: Vec<_> = sug.close.iter().filter(|k| !self.plan.has_app(k)).cloned().collect();
                if !sug.close.is_empty() {
                    ui.add_space(6.0);
                    if new.is_empty() {
                        if ui.button("Åpne planen").clicked() {
                            self.view = View::Plan;
                        }
                    } else if primary(ui, "Legg forslaget i planen").clicked() {
                        for k in new {
                            if let Some(f) = s.family(&k) {
                                self.plan.toggle_app(f);
                            }
                        }
                    }
                }
            });
        });
    }

    pub(super) fn session_view(&mut self, ui: &mut Ui, s: &Snapshot) {
        let ses = self.live.lock().unwrap().session.clone();
        scroll(ui, "økt", |ui| {
            let running = ses.as_ref().is_some_and(|x| x.running);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(match &ses {
                    Some(x) if running => format!("Måler økten, {}", clock(x.duration())),
                    Some(x) => format!("Økten varte i {}", clock(x.duration())),
                    None => "Mål en spilløkt".into(),
                }).font(bold(26.0)));
            });
            note(ui, "Start målingen, spill som vanlig, og se etterpå hva spillet brukte og hva som forstyrret. Målingen fortsetter når vinduet er skjult, i opptil fire timer.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if running {
                    if primary(ui, "Stopp målingen").clicked()
                        && let Some(x) = &mut self.live.lock().unwrap().session
                    {
                        x.running = false;
                    }
                } else if primary(ui, if ses.is_some() { "Start ny måling" } else { "Start målingen" }).clicked() {
                    self.live.lock().unwrap().session = Some(Session::new(std::time::Instant::now()));
                }
                if let Some(x) = ses.as_ref().filter(|x| !x.running && !x.samples.is_empty())
                    && ui.button("Lagre rapport").clicked()
                {
                    let r = x.report();
                    self.save_report("okt", &r);
                }
            });
            let Some(x) = ses.filter(|x| !x.samples.is_empty()) else { return };
            ui.add_space(12.0);
            if let Some((_, t)) = x.main_app() {
                card(ui, |ui| {
                    title(ui, &format!("{} var mest i forgrunnen", t.name));
                    note(ui, format!("Brukte på det meste {} RAM og {} skjermminne.", gb(t.peak_ram), gb(t.peak_vram)));
                    if ui.button("Bruk toppen som behov").clicked() {
                        let half = |b: u64| (b as f64 / GB * 2.0).ceil() / 2.0 * GB;
                        self.need = Need { ram: half(t.peak_ram) as u64, vram: half(t.peak_vram) as u64 };
                        self.view = View::Fit;
                    }
                });
                ui.add_space(12.0);
            }
            card(ui, |ui| {
                let col = |f: fn(&crate::session::Sample) -> f32| -> Vec<f32> { x.samples.iter().map(f).collect() };
                let at = |i: usize| clock(x.samples[i].t);
                let pct = |v: f32| format!("{v:.0} %");
                let g = |v: f32| format!("{} GB", dec(v as f64, 1));
                ui.spacing_mut().item_spacing.y = 14.0;
                spark(ui, "Prosessor", &col(|p| p.cpu), 40.0, pct, 100.0, at);
                spark(ui, "Travleste tråd", &col(|p| p.core), 40.0, pct, 100.0, at);
                spark(ui, "Skjermkort", &col(|p| p.gpu), 40.0, pct, 100.0, at);
                spark(ui, "Minne i bruk", &col(|p| (p.ram as f64 / GB) as f32), 40.0, g, (s.mem.total as f64 / GB) as f32, at);
                if let Some(gpu) = &s.gpu {
                    spark(ui, "Skjermminne i bruk", &col(|p| (p.vram as f64 / GB) as f32), 40.0, g, (gpu.total as f64 / GB) as f32, at);
                }
            });
            ui.add_space(12.0);
            two_columns(ui, 0.5, |ui| {
                card(ui, |ui| {
                    title(ui, "Hendelser");
                    if x.events.is_empty() {
                        note(ui, "Ingenting forstyrret så langt.");
                    }
                    for e in x.events.iter().rev().take(14) {
                        ui.horizontal_top(|ui| {
                            field(ui, 52.0, &clock(e.t));
                            ui.add(egui::Label::new(&e.text).wrap());
                        });
                    }
                });
            }, |ui| {
                card(ui, |ui| {
                    title(ui, "Endret minnebruk siden start");
                    let grown: Vec<_> = x.growth().into_iter().filter(|g| g.1.unsigned_abs() > 20 << 20).take(8).collect();
                    if grown.is_empty() {
                        note(ui, "Ingen app har endret seg mer enn 20 MB.");
                    }
                    for (t, d) in grown {
                        ui.horizontal(|ui| {
                            ui.label(&t.name);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(delta(d)).font(bold(14.0))));
                        });
                    }
                });
            });
        });
    }

    pub(super) fn plan_view(&mut self, ui: &mut Ui, s: &Snapshot) {
        scroll(ui, "plan", |ui| {
            ui.label(RichText::new("Plan").font(bold(26.0)));
            note(ui, "Dette er en forhåndsvisning. Spillrom utfører ikke noe av det. Tallene er anslag, og apper kan starte seg selv igjen.");
            ui.add_space(12.0);
            if self.plan.items.is_empty() {
                card(ui, |ui| {
                    title(ui, "Planen er tom");
                    note(ui, "Legg til apper eller funn på disken, så ser du samlet gevinst her.");
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Velg apper").clicked() {
                            self.view = View::Apps;
                        }
                        if ui.button("Skann en disk").clicked() {
                            self.view = View::Disk;
                        }
                    });
                });
                return;
            }
            card(ui, |ui| {
                self.strips(ui, s);
                note(ui, "Omriss viser plass planen anslår at blir ledig.");
            });
            if self.plan.items.iter().any(|i| matches!(i.what, What::Files { .. })) {
                ui.add_space(12.0);
                card(ui, |ui| self.disk_strips(ui, s));
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if primary(ui, "Lagre planen som tekst").clicked() {
                    let t = self.plan.text(s);
                    self.save_report("plan", &t);
                }
                if ui.button("Tøm listen").on_hover_text("Fjerner bare punktene fra planen").clicked() {
                    self.plan.items.clear();
                }
            });
            ui.add_space(8.0);
            let mut remove = None;
            for (n, i) in self.plan.items.iter().enumerate() {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        title(ui, &i.title);
                        let gain = match &i.what {
                            What::Close { key } => s.family(key).map_or("kjører ikke lenger".into(), |f| format!("ca. {} RAM, {} VRAM", gb(f.ram), gb(f.vram))),
                            What::Files { bytes, volume, .. } => format!("ca. {} på {volume}:", gb(*bytes)),
                        };
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Fjern fra plan").clicked() {
                                remove = Some(n);
                            }
                            ui.label(gain);
                        });
                    });
                    if let What::Files { path, .. } = &i.what {
                        ui.add(egui::Label::new(RichText::new(path).font(body(13.0)).color(DIM)).wrap());
                    }
                    for (k, v) in [("Følge", &i.consequence), ("Slik gjør du det", &i.how), ("Angre", &i.undo)] {
                        ui.horizontal_top(|ui| {
                            field(ui, 104.0, k);
                            ui.add(egui::Label::new(RichText::new(v).font(body(13.5))).wrap());
                        });
                    }
                });
                ui.add_space(8.0);
            }
            if let Some(n) = remove {
                self.plan.items.remove(n);
            }
        });
    }
}

#[derive(Clone, Copy)]
pub enum Dir {
    Up,
    Down,
    Right,
}

pub fn arrow(ui: &Ui, c: egui::Pos2, d: Dir, col: Color32) {
    let p = match d {
        Dir::Down => [vec2(-4.0, -2.0), vec2(0.0, 2.0), vec2(4.0, -2.0)],
        Dir::Up => [vec2(-4.0, 2.0), vec2(0.0, -2.0), vec2(4.0, 2.0)],
        Dir::Right => [vec2(-2.0, -4.0), vec2(2.0, 0.0), vec2(-2.0, 4.0)],
    };
    ui.painter().add(egui::Shape::line(p.iter().map(|v| c + *v).collect(), egui::Stroke::new(1.6, col)));
}

/// To kolonner når det er bredde nok, ellers under hverandre.
pub fn two_columns(ui: &mut Ui, share: f32, a: impl FnOnce(&mut Ui), b: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    if w < 820.0 {
        a(ui);
        ui.add_space(12.0);
        b(ui);
        return;
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let wa = (w - 12.0) * share;
        ui.allocate_ui_with_layout(vec2(wa, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            a(ui);
        });
        ui.allocate_ui_with_layout(vec2(w - 12.0 - wa, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            b(ui);
        });
    });
}

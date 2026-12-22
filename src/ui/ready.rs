//! Does the game fit, and what has to go if it does not.

use std::collections::HashSet;
use std::time::Duration;

use egui::{Align2, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

use super::kit::*;
use super::theme::*;
use super::{App, Basis, OTHER, Sheet, View, names};
use crate::act::Place;
use crate::fit::{self, Margin, Need};
use crate::fmt::{clock, day, delta, gb, stop, unix_now};
use crate::games::{Game, Store, Weight};
use crate::i18n::t;
use crate::model::{Family, Kind, Ledger, Snapshot};
use crate::notes::{Go, notes};
use crate::session::{LIMITS, Limit, Sample, limit};
use crate::tf;

/// What stands in a room, biggest last so it borders on the gap. `out` has already left.
pub fn blocks(s: &Snapshot, l: &Ledger, get: fn(&Family) -> u64, out: impl Fn(&str) -> bool, game: Option<&str>) -> Vec<Block> {
    let mut fams: Vec<&Family> = s.families.iter().filter(|f| f.kind == Kind::App && get(f) > 0 && Some(f.key.as_str()) != game).collect();
    fams.sort_by_key(|f| get(f));
    let all: u64 = s.families.iter().filter(|f| f.kind == Kind::App).map(get).sum();
    let scale = if all > l.apps { l.apps as f64 / all as f64 } else { 1.0 };
    let size = |f: &Family| (get(f) as f64 * scale) as u64;
    let fixed = l.windows + l.services + l.kernel + l.modified + l.unexplained;
    let mut v = vec![Block { key: "#fixed".into(), name: "Windows".into(), size: fixed, fixed: true, unknown: l.unexplained }];
    let (small, big): (Vec<_>, Vec<_>) = fams.into_iter().partition(|f| size(f) * 45 < l.total);
    let rest = small.iter().filter(|f| !out(&f.key)).map(|f| size(f)).sum();
    v.push(Block { key: "#rest".into(), name: tf!("{} mindre apper", "{} smaller apps", small.len()), size: rest, fixed: false, unknown: 0 });
    v.extend(big.into_iter().map(|f| Block { key: f.key.clone(), name: f.name.clone(), size: if out(&f.key) { 0 } else { size(f) }, fixed: false, unknown: 0 }));
    v
}

fn commit_blocks(s: &Snapshot, out: impl Fn(&str) -> bool, game: Option<&str>) -> Vec<Block> {
    blocks(s, &s.commit, |f| f.commit, out, game)
}

impl App {
    pub(super) fn ready_view(&mut self, ui: &mut Ui, s: &Snapshot) {
        if self.live.lock().unwrap().rec.is_some() {
            return self.playing_view(ui, s);
        }
        let wide = ui.available_width() >= 1040.0;
        if !wide {
            self.ready_main(ui, s);
            ui.add_space(20.0);
            self.aside(ui, s);
            return;
        }
        let w = ui.available_width();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.vertical(|ui| {
                ui.set_width(w - 348.0);
                ui.spacing_mut().item_spacing.x = 8.0;
                self.ready_main(ui, s);
            });
            ui.add_space(48.0);
            ui.vertical(|ui| {
                ui.set_width(300.0);
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add_space(6.0);
                self.aside(ui, s);
            });
        });
    }

    fn ready_main(&mut self, ui: &mut Ui, s: &Snapshot) {
        self.fresh_banner(ui);
        self.suspect_banner(ui);
        self.game_strip(ui);
        let Some(g) = self.game().cloned() else {
            ui.add_space(20.0);
            say(ui, t("Leter etter spill …", "Looking for games …"), bold(30.0), TEXT);
            return;
        };
        let (need, basis) = self.need(&g, s);
        let keep = self.keep_for(&g);
        if self.planned.as_ref() != Some(&(g.id.clone(), need)) {
            self.planned = Some((g.id.clone(), need));
            self.out = fit::suggest(s, need, &keep).close.into_iter().collect();
            self.more = false;
            self.touched = false;
        }
        let now = fit::margin(s, need);
        let with = |out: &std::collections::BTreeSet<String>| out.iter().filter_map(|k| s.family(k)).fold(now, |m, f| Margin {
            ram: m.ram + f.ram as i64,
            commit: m.commit + f.commit as i64,
            vram: m.vram + if s.own_vram().is_some() { f.vram as i64 } else { 0 },
        });
        let mut after = with(&self.out);
        // Other programs come and go while the page is open. The suggestion follows, the user's own marks do not.
        if !self.touched && (now.fits() && !self.out.is_empty() || !after.fits()) {
            self.out = fit::suggest(s, need, &keep).close.into_iter().collect();
            after = with(&self.out);
        }
        let enough = after.fits() || fit::suggest(s, need, &keep).after.fits();

        ui.add_space(8.0);
        let name = self.game_name(&g);
        let gone: Vec<String> = self.out.iter().filter_map(|k| s.family(k)).map(|f| f.name.clone()).collect();
        let head = if now.fits() {
            tf!("{name} får plass", "{name} fits")
        } else if after.fits() {
            {
            let say = |who: String| tf!("{name} får plass når du lukker {who}", "{name} fits once you close {who}");
            let full = say(names(&gone));
            // Names when they fit on the line, otherwise how many.
            if width(ui, &full, bold(30.0)) <= ui.available_width() || gone.len() == 1 { full } else { say(tf!("{} apper", "{} apps", gone.len())) }
        }
        } else {
            tf!("{name} mangler {}", "{name} is {} short", lack(after))
        };
        say(ui, head, bold(30.0), TEXT);
        self.basis_line(ui, &g, basis);
        if !enough {
            note(ui, advice(after));
        }
        ui.add_space(12.0);

        let out = self.out.clone();
        let gone = |k: &str| out.contains(k);
        let guess = matches!(basis, Basis::Guess(_));
        let mut hot = self.hot.take();
        let card = s.own_vram().is_some();
        let ram = need.ram + if card { 0 } else { need.vram };
        room(ui, "ram", &Room {
            name: "RAM",
            total: s.mem.total,
            reserve: fit::RAM_RESERVE,
            blocks: blocks(s, &s.ram, |f| f.ram, gone, None),
            game: Some(Want { name: &name, size: ram, guess }),
            now: (-now.ram).max(0) as u64,
        }, &mut hot);
        if let Some(c) = s.own_vram() {
            room(ui, "vram", &Room {
                name: t("Skjermminne", "Video memory"),
                total: c.total,
                reserve: fit::VRAM_RESERVE,
                blocks: blocks(s, &s.vram, |f| f.vram, gone, None),
                game: Some(Want { name: &name, size: need.vram, guess }),
                now: (-now.vram).max(0) as u64,
            }, &mut hot);
        }
        // Rarely the problem, so only shown when it is.
        let limit = s.mem.commit_limit + s.mem.commit_room;
        if now.commit < (limit / 10) as i64 {
            room(ui, "commit", &Room {
                name: t("Reservert minne", "Reserved memory"),
                total: limit,
                reserve: 0,
                blocks: commit_blocks(s, gone, None),
                game: Some(Want { name: &name, size: need.commit.max(ram), guess }),
                now: (-now.commit).max(0) as u64,
            }, &mut hot);
            note(ui, t("Programmer reserverer mer minne enn de bruker. RAM og sidefil må dekke alt.", "Programs reserve more memory than they use. RAM and the page file must cover it all."));
        }
        self.hot = hot;

        self.asked_line(ui);
        ui.add_space(10.0);
        self.app_list(ui, s, &g, need, now, &keep);
    }

    pub(super) fn keep_for(&self, g: &Game) -> HashSet<String> {
        self.settings.keep.iter().cloned().chain(g.store.launchers().iter().map(|l| l.to_string())).collect()
    }

    fn game_strip(&mut self, ui: &mut Ui) {
        let now = self.game().map(|g| g.id.clone());
        let mut list: Vec<Game> = self.games.iter().filter(|g| g.id != OTHER).cloned().collect();
        let total = list.len();
        // The chosen game stays in view even when it is far down the list.
        if let Some(i) = list.iter().position(|g| Some(&g.id) == now.as_ref()).filter(|i| *i > 2) {
            let g = list.remove(i);
            list.insert(0, g);
        }
        let all = if total > 0 { tf!("Alle spill ({total})", "All games ({total})") } else { t("Velg spill", "Choose game").to_string() };
        let all_w = width(ui, &all, medium(15.0)) + 30.0;
        let mut left = ui.available_width() - all_w;
        let mut pick = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if now.as_deref() == Some(OTHER) {
                let g = self.games.iter().find(|g| g.id == OTHER).cloned().unwrap();
                left -= self.chip(ui, &g, true).rect.width() + 6.0;
            }
            for g in &list {
                let w = width(ui, &g.name, medium(15.0)).min(180.0) + 58.0;
                if left < w {
                    break;
                }
                left -= w + 6.0;
                if self.chip(ui, g, Some(&g.id) == now.as_ref()).clicked() {
                    pick = Some(g.id.clone());
                }
            }
            ui.add_space(8.0);
            if button(ui, &all, Look::Quiet).clicked() {
                self.find.clear();
                self.sheet = Some(Sheet::Games);
            }
        });
        if let Some(id) = pick {
            self.choose_game(&id);
        }
    }

    pub(super) fn choose_game(&mut self, id: &str) {
        self.settings.game = Some(id.into());
        self.asked = None;
        self.save();
    }

    fn chip(&mut self, ui: &mut Ui, g: &Game, on: bool) -> egui::Response {
        let name = self.game_name(g);
        let w = width(ui, &name, medium(15.0)).min(180.0) + 58.0;
        let (r, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click());
        resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, &name));
        let fill = if on { RAISED } else if resp.hovered() { PANEL } else { BASE };
        ui.painter().rect(r, 3, fill, Stroke::new(1.0, if on { HOVER } else { LINE }), StrokeKind::Inside);
        if on {
            ui.painter().rect_filled(Rect::from_min_max(pos2(r.left(), r.top()), pos2(r.left() + 3.0, r.bottom())), 0, GAME);
        }
        let exe = g.exe.as_ref().map(|e| e.to_string_lossy().to_string());
        self.icons.draw(ui, pos2(r.left() + 23.0, r.center().y), exe.as_deref(), &name);
        fit_text(ui, pos2(r.left() + 43.0, r.center().y), w - 53.0, &name, medium(15.0), if on || resp.hovered() { TEXT } else { DIM });
        if resp.has_focus() {
            ui.painter().rect_stroke(r.expand(2.0), 4, Stroke::new(1.5, TEXT), StrokeKind::Outside);
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    fn basis_line(&mut self, ui: &mut Ui, g: &Game, b: Basis) {
        match b {
            Basis::Measured(when) => {
                note(ui, stop(tf!("Målt på denne PC-en {}", "Measured on this PC {}", day(when, unix_now()))));
            }
            Basis::Guess(w) => {
                let why = if g.id == OTHER {
                    t("Hvor krevende er det?", "How demanding is it?").to_string()
                } else if g.bytes > 0 {
                    tf!("Anslag ut fra at spillet tar {} på disken. Måles første gang du spiller.", "Estimate, based on the game taking {} on disk. Measured the first time you play.", gb(g.bytes))
                } else {
                    t("Anslag. Måles første gang du spiller.", "Estimate. Measured the first time you play.").to_string()
                };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    note(ui, why);
                    let mut now = w;
                    let all = [(Weight::Light, t("Lett", "Light")), (Weight::Medium, t("Middels", "Medium")), (Weight::Heavy, t("Tungt", "Heavy"))];
                    if choose(ui, &mut now, &all) {
                        self.settings.weight.insert(g.id.clone(), now);
                        self.save();
                    }
                });
            }
        }
    }

    fn app_list(&mut self, ui: &mut Ui, s: &Snapshot, g: &Game, need: Need, now: Margin, keep: &HashSet<String>) {
        let short = !now.fits();
        // What an app gives counts most where something is missing.
        let worth = |f: &Family| {
            let ram = f.ram as f64 * if now.ram < 0 { 3.0 } else { 1.0 };
            let vram = if s.own_vram().is_some() { f.vram as f64 * if now.vram < 0 { 3.0 } else { 1.0 } } else { 0.0 };
            ram + vram
        };
        let mut list: Vec<&Family> = s.families.iter().filter(|f| f.closable() && f.ram.max(f.vram) > 90 << 20 && !g.owns(f.path.as_deref().unwrap_or(""))).collect();
        list.sort_by(|a, b| {
            let k = |f: &Family| (keep.contains(&f.key), !self.settings.keep.contains(&f.key) && keep.contains(&f.key));
            k(a).cmp(&k(b)).then(worth(b).total_cmp(&worth(a)))
        });
        // Marked apps are never hidden behind "show all".
        let n = list.len();
        if !self.more {
            let mut i = 0;
            list.retain(|f| {
                i += 1;
                i <= 5 || self.out.contains(&f.key)
            });
        }
        let start = |a: &mut Self, ui: &mut Ui, look: Look| {
            let place = match (&g.launch, &g.exe, g.store) {
                (Some(u), ..) => Some(Place::Game(u.clone())),
                (None, Some(e), Store::Gog | Store::Own) => Some(Place::Program(e.to_string_lossy().into())),
                _ => None,
            };
            if let Some(p) = place.filter(|_| g.id != OTHER)
                && button(ui, t("Start spillet", "Start the game"), look).clicked()
            {
                if let (Some(d), Place::Game(_)) = (&a.demo, &p) {
                    d.lock().unwrap().playing = Some(g.id.clone());
                }
                a.open(p);
                if a.settings.auto {
                    a.say(t("Freeplay begynner å måle når spillet er i gang.", "Freeplay starts measuring once the game is running."));
                }
            }
        };
        if !short {
            start(self, ui, Look::Main);
            ui.add_space(14.0);
        }
        heading(ui, if short { t("Hvem skal vike?", "Who gives way?") } else { t("Vil du ha mer luft?", "Want more headroom?") });
        let best: std::collections::BTreeSet<String> = fit::suggest(s, need, keep).close.into_iter().collect();
        note(ui, if short && best == self.out {
            t("Færrest mulig apper er merket. Se plassen endre seg over mens du velger.", "The fewest possible apps are marked. Watch the room above change as you choose.")
        } else if short {
            t("Du har valgt selv. Se plassen endre seg over mens du velger.", "These are your own marks. Watch the room above change as you choose.")
        } else {
            t("Ingenting må lukkes. Merk en app for å se hva den ville gitt.", "Nothing has to close. Mark an app to see what it would give.")
        });
        ui.add_space(4.0);
        let w = ui.available_width();
        let c = Cols::of(w);
        let (h, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
        text(ui, pos2(h.left() + c.ram, h.center().y), Align2::RIGHT_CENTER, "RAM", body(13.0), DIM);
        if s.own_vram().is_some() {
            text(ui, pos2(h.left() + c.vram, h.center().y), Align2::RIGHT_CENTER, if w < 560.0 { "VRAM" } else { t("Skjermminne", "Video mem.") }, body(13.0), DIM);
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for f in &list {
                self.app_row(ui, s, f, &c, keep);
            }
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            let v: Vec<String> = self.out.iter().filter_map(|k| s.family(k)).map(|f| f.name.clone()).collect();
            if !v.is_empty() {
                let keys: Vec<String> = self.out.iter().cloned().collect();
                if button(ui, &tf!("Be {} lukke seg …", "Ask {} to close …", names(&v)), Look::Main).clicked() {
                    self.sheet = Some(Sheet::Close(keys));
                }
            }
            if short {
                start(self, ui, Look::Plain);
            }
            if short && best != self.out && button(ui, t("Tilbake til forslaget", "Back to the suggestion"), Look::Quiet).clicked() {
                self.out = best;
                self.touched = false;
            }
            if n > list.len() || self.more {
                let l = if self.more { t("Vis færre", "Show fewer").to_string() } else { tf!("Vis alle {n}", "Show all {n}") };
                if button(ui, &l, Look::Quiet).clicked() {
                    self.more = !self.more;
                }
            }
        });
    }

    fn app_row(&mut self, ui: &mut Ui, s: &Snapshot, f: &Family, c: &Cols, keep: &HashSet<String>) {
        let mine = self.settings.keep.contains(&f.key);
        let needed = keep.contains(&f.key) && !mine;
        let on = self.out.contains(&f.key);
        let (r, resp) = ui.allocate_exact_size(vec2(c.w, 44.0), if keep.contains(&f.key) { Sense::hover() } else { Sense::click() });
        let sub = if needed {
            t("Spillet trenger den", "The game needs it")
        } else if mine {
            t("Du har valgt å beholde den", "You chose to keep it")
        } else if f.is_work() {
            t("Kan ha ulagret arbeid", "May have unsaved work")
        } else if !f.windowed {
            t("Uten vindu, må lukkes ved klokken", "No window, close it by the clock")
        } else if f.startup {
            t("Starter med Windows", "Starts with Windows")
        } else {
            ""
        };
        let vram = if f.vram > 0 { tf!(", {} skjermminne", ", {} video memory", gb(f.vram)) } else { String::new() };
        resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, format!("{}, {} RAM{vram}", f.name, gb(f.ram))));
        let over = ui.rect_contains_pointer(r);
        if over {
            self.hot = Some(f.key.clone());
        }
        if self.hot.as_ref() == Some(&f.key) {
            ui.painter().rect_filled(r, 2, PANEL);
        }
        ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
        let faint = keep.contains(&f.key);
        let ink = if faint { DIM } else { TEXT };
        if !faint {
            tick(ui, pos2(r.left() + 15.0, r.center().y), on, resp.hovered());
        }
        self.icons.draw(ui, pos2(r.left() + 48.0, r.center().y), f.path.as_deref(), &f.name);
        let tw = c.ram - 74.0 - 66.0;
        if sub.is_empty() {
            fit_text(ui, pos2(r.left() + 70.0, r.center().y), tw, &f.name, medium(15.0), ink);
        } else {
            fit_text(ui, pos2(r.left() + 70.0, r.center().y - 8.5), tw, &f.name, medium(15.0), ink);
            fit_text(ui, pos2(r.left() + 70.0, r.center().y + 9.5), tw, sub, body(13.0), DIM);
        }
        text(ui, pos2(r.left() + c.ram, r.center().y), Align2::RIGHT_CENTER, &gb(f.ram), medium(15.0), ink);
        if s.own_vram().is_some() && f.vram > 0 {
            text(ui, pos2(r.left() + c.vram, r.center().y), Align2::RIGHT_CENTER, &gb(f.vram), medium(15.0), ink);
        }
        if !needed {
            let label = if mine { t("Ikke behold", "Do not keep") } else { t("Behold", "Keep") };
            let bw = width(ui, label, medium(15.0)) + 16.0;
            let b = Rect::from_min_size(pos2(r.right() - bw - 2.0, r.center().y - 14.0), vec2(bw, 28.0));
            if button_at(ui, b, ("keep", &f.key), label, Look::Quiet).clicked() {
                if !self.settings.keep.remove(&f.key) {
                    self.settings.keep.insert(f.key.clone());
                }
                self.planned = None;
                self.save();
                return;
            }
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(r, 2, Stroke::new(1.5, TEXT), StrokeKind::Inside);
        }
        if resp.clicked() {
            self.touched = true;
            if !self.out.remove(&f.key) {
                self.out.insert(f.key.clone());
            }
        }
    }

    /// What happened after the apps were asked.
    fn asked_line(&mut self, ui: &mut Ui) {
        let Some(a) = &self.asked else { return };
        let gone: Vec<String> = a.apps.iter().filter(|x| x.gone).map(|x| x.name.clone()).collect();
        let waiting = a.at.elapsed() < Duration::from_secs(8) && a.apps.iter().any(|x| !x.gone && x.answer.is_ok());
        let mut lines: Vec<(String, bool)> = vec![];
        if !gone.is_empty() {
            let held = a.apps.iter().filter(|x| x.gone).fold((0, 0), |h, x| (h.0 + x.held.0, h.1 + x.held.1));
            // Video memory is only mentioned when these apps had some to give.
            let v = if held.1 > 50 << 20 { tf!(" og {} skjermminne", " and {} video memory", delta(a.gained.1)) } else { String::new() };
            lines.push((tf!("{} er lukket. Målt: {} RAM{v} ledig.", "{} closed. Measured: {} RAM{v} free.", names(&gone), delta(a.gained.0)), true));
            // Other programs do not stand still. Say so instead of blaming the app that closed.
            let less = |got: i64, held: u64| held > 200 << 20 && (got as f64) < held as f64 * 0.6;
            if !waiting && (less(a.gained.0, held.0) || less(a.gained.1, held.1)) {
                let v = if held.1 > 50 << 20 { tf!(" og {} skjermminne", " and {} of video memory", gb(held.1)) } else { String::new() };
                lines.push((tf!("Den holdt {} RAM{v}. Andre programmer har tatt noe av plassen i mellomtiden.", "It held {} of RAM{v}. Other programs have taken some of the room since.", gb(held.0)), false));
            }
        }
        for x in a.apps.iter().filter(|x| !x.gone) {
            lines.push(match &x.answer {
                Err(e) => (format!("{}: {e}", x.name), false),
                Ok(_) if waiting => (tf!("Venter på {} …", "Waiting for {} …", x.name), false),
                Ok(_) => (tf!("{} er fortsatt åpen. Kanskje den spør om noe, eller bare la seg ved klokken.", "{} is still open. It may be asking something, or just moved to the clock.", x.name), false),
            });
        }
        let back: Vec<String> = a.apps.iter().filter(|x| x.gone).filter_map(|x| x.path.clone()).collect();
        if waiting {
            ui.request_repaint_after(Duration::from_millis(500));
        }
        ui.add_space(8.0);
        let mut again = false;
        let mut close = false;
        egui::Frame::new().stroke(Stroke::new(1.0, DRAFT)).corner_radius(3).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (l, strong) in lines {
                say(ui, l, if strong { medium(15.0) } else { body(15.0) }, TEXT);
            }
            if !waiting {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    if !back.is_empty() {
                        again = button(ui, t("Åpne igjen", "Open again"), Look::Plain).clicked();
                    }
                    close = button(ui, t("Skjul", "Hide"), Look::Quiet).clicked();
                });
            }
        });
        if again {
            for p in back {
                self.open(Place::Program(p));
            }
        }
        if again || close {
            self.asked = None;
        }
    }

    fn fresh_banner(&mut self, ui: &mut Ui) {
        let Some(x) = self.fresh.and_then(|b| self.sessions.iter().find(|s| s.begun == b)) else { return };
        let (name, v) = (x.name.clone(), x.verdict());
        let (mut see, mut hide) = (false, false);
        let f = egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::symmetric(18, 14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            say(ui, tf!("Økten i {name} er ferdig", "Your {name} session is done"), body(14.0), DIM);
            say(ui, v.title, bold(19.0), TEXT);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                see = button(ui, t("Se økten", "See the session"), Look::Plain).clicked();
                hide = button(ui, t("Skjul", "Hide"), Look::Quiet).clicked();
            });
        });
        ui.painter().rect_filled(Rect::from_min_size(f.response.rect.min, vec2(3.0, f.response.rect.height())), 0, GAME);
        ui.add_space(12.0);
        if see {
            self.shown.pick = self.fresh;
            self.view = View::Sessions;
        }
        if see || hide {
            self.fresh = None;
        }
    }

    fn suspect_banner(&mut self, ui: &mut Ui) {
        let Some((path, name)) = self.live.lock().unwrap().suspect.clone() else { return };
        ui.horizontal_wrapped(|ui| {
            say(ui, tf!("{name} ser ut som et spill, men er ikke i listen.", "{name} looks like a game, but is not in the list."), body(15.0), TEXT);
            if button(ui, t("Legg til", "Add"), Look::Plain).clicked() {
                self.add_game(&path);
                self.live.lock().unwrap().suspect = None;
            }
            if button(ui, t("Ikke et spill", "Not a game"), Look::Quiet).clicked() {
                self.live.lock().unwrap().suspect = None;
            }
        });
        ui.add_space(8.0);
    }

    pub(super) fn add_game(&mut self, path: &str) {
        let g = crate::games::own(path);
        if !self.games.iter().any(|x| x.id == g.id) {
            self.settings.added.push(path.into());
            self.games.insert(0, g.clone());
            self.live.lock().unwrap().set_games(&self.games);
        }
        self.choose_game(&g.id);
    }

    /// Last session with this game, and what is worth knowing right now.
    fn aside(&mut self, ui: &mut Ui, s: &Snapshot) {
        let last = self.game().and_then(|g| self.sessions.iter().find(|x| x.game == g.id)).cloned();
        if let Some(x) = last {
            heading(ui, t("Sist du spilte", "Last time you played"));
            let v = x.verdict();
            say(ui, v.title, medium(15.0), TEXT);
            if let Some(tip) = v.tips.first() {
                note(ui, tip.clone());
            }
            if button(ui, t("Se økten", "See the session"), Look::Plain).clicked() {
                self.shown.pick = Some(x.begun);
                self.view = View::Sessions;
            }
            ui.add_space(22.0);
        }
        let list = {
            let l = self.live.lock().unwrap();
            notes(s, &l.first, &l.busy)
        };
        if list.is_empty() {
            return;
        }
        heading(ui, t("Verdt å vite", "Worth knowing"));
        for (i, n) in list.into_iter().take(3).enumerate() {
            if i > 0 {
                ui.add_space(4.0);
                rule(ui);
                ui.add_space(4.0);
            }
            say(ui, n.title, medium(15.0), TEXT);
            note(ui, n.text);
            let label = match n.go {
                Go::Startup => t("Åpne oppstartsapper", "Open startup apps"),
                Go::Disk(_) => t("Finn ut hva som tar plass", "See what takes the space"),
                Go::App => t("Se appen", "See the app"),
                Go::None => continue,
            };
            if button(ui, label, Look::Plain).clicked() {
                match n.go {
                    Go::Startup => self.open(Place::StartupApps),
                    Go::Disk(c) => {
                        self.disk.root = Some(format!("{c}:\\"));
                        self.view = View::Disk;
                    }
                    Go::App => {
                        self.apps.open = n.key;
                        self.view = View::Apps;
                    }
                    Go::None => {}
                }
            }
        }
    }

    fn playing_view(&mut self, ui: &mut Ui, s: &Snapshot) {
        let (name, key, secs, peak, samples) = {
            let l = self.live.lock().unwrap();
            let Some(r) = &l.rec else { return };
            (r.name().to_string(), r.key().to_string(), r.secs(), r.peak(), r.recent(180))
        };
        ui.add_space(8.0);
        let front = samples.last().is_some_and(|x| x.front);
        let (head, sub) = if !front {
            (tf!("Måler {name}", "Measuring {name}"), t("Spillet er ikke fremst akkurat nå. Tiden her teller ikke med i dommen.", "The game is not in front right now. This time does not count towards the verdict."))
        } else {
            match limit(s) {
                Limit::Gpu => (tf!("Skjermkortet setter farten i {name}", "The graphics card sets the pace in {name}"), t("Kortet er fullt utnyttet. Det er som regel det du vil ha.", "The card is fully used. That is usually what you want.")),
                Limit::Cpu => (tf!("Prosessoren setter farten i {name}", "The processor sets the pace in {name}"), t("Skjermkortet har mer å gi, men må vente.", "The graphics card has more to give, but has to wait.")),
                Limit::Vram => (tf!("Skjermminnet er fullt i {name}", "Video memory is full in {name}"), t("Senk teksturkvaliteten ett hakk hvis det rykker.", "Lower texture quality one step if it stutters.")),
                Limit::Ram => (tf!("RAM er full i {name}", "RAM is full in {name}"), t("Nesten ingenting er ledig. Da må Windows bruke disken, og det gir rykk.", "Almost nothing is free. Windows then has to use the disk, which causes stutter.")),
                Limit::Open => (tf!("{name} har kraft til overs", "{name} has power to spare"), t("Ingenting er fullt. En bildegrense kan være årsaken.", "Nothing is full. A frame limit may be the reason.")),
            }
        };
        say(ui, head, bold(30.0), TEXT);
        note(ui, sub);
        ui.add_space(12.0);
        let mut hot = self.hot.take();
        let me = s.family(&key);
        let size = |get: fn(&Family) -> u64| me.map_or(0, get);
        room(ui, "ram", &Room {
            name: "RAM",
            total: s.mem.total,
            reserve: 0,
            blocks: blocks(s, &s.ram, |f| f.ram, |_| false, Some(&key)),
            game: Some(Want { name: &name, size: size(|f| f.ram), guess: false }),
            now: 0,
        }, &mut hot);
        if let Some(c) = s.own_vram() {
            room(ui, "vram", &Room {
                name: t("Skjermminne", "Video memory"),
                total: c.total,
                reserve: 0,
                blocks: blocks(s, &s.vram, |f| f.vram, |_| false, Some(&key)),
                game: Some(Want { name: &name, size: size(|f| f.vram), guess: false }),
                now: 0,
            }, &mut hot);
        }
        self.hot = hot;
        ui.add_space(10.0);
        heading(ui, t("Hva som satte farten de siste minuttene", "What set the pace these last minutes"));
        lanes(ui, &samples, None, false);
        ui.add_space(6.0);
        note(ui, tf!(
            "Målt i {}. Mest så langt: {} RAM og {} skjermminne.", "Measured for {}. Most so far: {} RAM and {} video memory.",
            clock(secs as f64), gb(peak.ram), gb(peak.vram)
        ));
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if button(ui, t("Stopp og vis resultatet", "Stop and show the result"), Look::Main).clicked() {
                if let Some(d) = &self.demo {
                    d.lock().unwrap().playing = None;
                }
                let long = secs >= 30.0;
                self.live.lock().unwrap().stop(true);
                if !long {
                    self.say(t("Økten var under et halvt minutt og ble ikke lagret.", "The session was under half a minute and was not kept."));
                }
            }
            note(ui, t("Du kan minimere vinduet. Målingen stopper når spillet lukkes.", "You can minimise the window. Measuring stops when the game closes."));
        });
    }
}

/// Column positions, counted from the left edge of the row.
struct Cols {
    w: f32,
    ram: f32,
    vram: f32,
}

impl Cols {
    fn of(w: f32) -> Self {
        let vram = w - if w < 560.0 { 98.0 } else { 112.0 };
        Self { w, ram: vram - if w < 560.0 { 74.0 } else { 104.0 }, vram }
    }
}

/// The largest shortage, in words.
fn lack(m: Margin) -> String {
    let all = [(m.ram, "RAM"), (m.vram, t("skjermminne", "of video memory")), (m.commit, t("reservert minne", "of reserved memory"))];
    let w = all.iter().min_by_key(|x| x.0).unwrap();
    format!("{} {}", gb((-w.0).max(0) as u64), w.1)
}

/// What helps when closing apps is not enough.
fn advice(m: Margin) -> &'static str {
    if m.vram < 0 && m.vram <= m.ram {
        t("Å lukke apper er ikke nok. Senk teksturkvaliteten i spillet, så går det som regel likevel.", "Closing apps is not enough. Lower texture quality in the game and it usually works anyway.")
    } else if m.ram < 0 {
        t("Å lukke apper er ikke nok. Spillet starter trolig, men Windows må bruke disken, og det gir rykk.", "Closing apps is not enough. The game will probably start, but Windows has to use the disk, which causes stutter.")
    } else {
        t("Å lukke apper er ikke nok. La Windows styre størrelsen på sidefilen.", "Closing apps is not enough. Let Windows manage the size of the page file.")
    }
}

/// One lane per limit, with a mark wherever it applied.
pub fn lanes(ui: &mut Ui, samples: &[Sample], verdict: Option<Limit>, shares: bool) {
    let w = ui.available_width();
    let lw = if w < 560.0 { 112.0 } else { 128.0 };
    let rw = if shares { 52.0 } else { 0.0 };
    let (all, r) = ui.allocate_exact_size(vec2(w, 5.0 * 26.0 + 22.0), Sense::hover());
    let front = samples.iter().filter(|s| s.front).count().max(1) as f32;
    let part = LIMITS.map(|l| samples.iter().filter(|s| s.front && s.limit == l).count() as f32 / front);
    let top = part.iter().copied().fold(0.0, f32::max);
    name(&r, LIMITS.iter().zip(part).map(|(l, p)| format!("{} {}", l.name(), crate::fmt::pct(p as f64))).collect::<Vec<_>>().join(", "));
    let (x0, x1) = (all.left() + lw, all.right() - rw);
    let px = (x1 - x0).max(1.0);
    let n = samples.len().max(1);
    let over = ui.rect_contains_pointer(all).then(|| ui.input(|i| i.pointer.hover_pos())).flatten().filter(|p| p.x >= x0 && p.x < x1);
    for (i, l) in LIMITS.iter().enumerate() {
        let y = all.top() + i as f32 * 26.0;
        let lead = verdict.map_or(part[i] == top && top > 0.0, |v| v == *l);
        text(ui, pos2(all.left(), y + 11.0), Align2::LEFT_CENTER, l.name(), if lead { bold(14.0) } else { body(14.0) }, if lead { TEXT } else { DIM });
        ui.painter().rect_filled(Rect::from_min_max(pos2(x0, y), pos2(x1, y + 22.0)), 0, PANEL);
        let bad = matches!(l, Limit::Vram | Limit::Ram);
        let c = if bad { SHORT } else if lead { TEXT } else { FIXED };
        // Neighbouring seconds merge into one block.
        let mut k = 0;
        while k < samples.len() {
            if samples[k].limit != *l || !samples[k].front {
                k += 1;
                continue;
            }
            let from = k;
            while k < samples.len() && samples[k].limit == *l && samples[k].front {
                k += 1;
            }
            let (a, b) = (x0 + from as f32 / n as f32 * px, x0 + k as f32 / n as f32 * px);
            ui.painter().rect_filled(Rect::from_min_max(pos2(a, y), pos2(b.max(a + 1.0), y + 22.0)), 0, c);
        }
        if shares {
            text(ui, pos2(all.right(), y + 11.0), Align2::RIGHT_CENTER, &crate::fmt::pct(part[i] as f64), if lead { bold(14.0) } else { body(14.0) }, if lead { TEXT } else { DIM });
        }
    }
    let y = all.top() + 5.0 * 26.0;
    if let (Some(a), Some(b)) = (samples.first(), samples.last()) {
        text(ui, pos2(x0, y), Align2::LEFT_TOP, &clock(a.t as f64), body(13.0), DIM);
        text(ui, pos2(x1, y), Align2::RIGHT_TOP, &clock(b.t as f64), body(13.0), DIM);
    }
    if let Some(p) = over
        && let Some(s) = samples.get(((p.x - x0) / px * n as f32) as usize)
    {
        ui.painter().vline(p.x, all.top()..=y - 4.0, Stroke::new(1.0, TEXT));
        let why = if s.front { s.limit.name() } else { t("Spillet var ikke fremst", "The game was not in front") };
        r.on_hover_text_at_pointer(tf!(
            "{}  {why}\nSkjermkort {} %, travleste tråd {} %", "{}  {why}\nGraphics card {}%, busiest thread {}%",
            clock(s.t as f64), s.gpu.round(), s.thread.round()
        ));
    }
}

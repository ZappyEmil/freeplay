//! What covers the window: welcome, settings, choosing a game, and the two confirmations.

use egui::{Align2, Key, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

use super::kit::*;
use super::theme::*;
use super::{App, Basis, OTHER, Sheet, names};
use crate::act::Place;
use crate::fmt::{MB, ago, day, gb, unix_now};
use crate::games::Game;
use crate::i18n::{self, Lang, t};
use crate::model::{Kind, Snapshot};
use crate::scan::days_since;
use crate::tf;

const LICENCES: &str = include_str!("../../THIRD-PARTY-NOTICES.txt");

impl App {
    pub(super) fn show_sheet(&mut self, ui: &mut Ui, s: &Snapshot) {
        let Some(sheet) = self.sheet.clone() else { return };
        let ctx = ui.ctx().clone();
        let screen = ctx.content_rect();
        let must = sheet == Sheet::Welcome;
        let wide: f32 = match sheet {
            Sheet::Games | Sheet::AddGame | Sheet::Licences => 600.0,
            _ => 540.0,
        };
        let back = egui::Area::new(egui::Id::unique("shade")).order(egui::Order::Middle).fixed_pos(screen.min).show(&ctx, |ui| {
            ui.painter().rect_filled(screen, 0, egui::Color32::from_black_alpha(150));
            ui.allocate_rect(screen, Sense::click())
        });
        let mut close = !must && (back.inner.clicked() || ctx.input(|i| i.key_pressed(Key::Escape)));
        // Each kind has its own name, because egui remembers the size by it.
        egui::Area::new(egui::Id::unique(("sheet", std::mem::discriminant(&sheet)))).order(egui::Order::Foreground).default_size(screen.size()).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(&ctx, |ui| {
            egui::Frame::new().fill(BASE).stroke(Stroke::new(1.0, DRAFT)).corner_radius(4).inner_margin(egui::Margin::symmetric(28, 24)).show(ui, |ui| {
                ui.set_width(wide.min(screen.width() - 84.0));
                egui::ScrollArea::vertical().max_height(screen.height() - 110.0).show(ui, |ui| {
                    close |= match &sheet {
                        Sheet::Welcome => self.welcome(ui),
                        Sheet::Settings => self.settings_sheet(ui),
                        Sheet::Games => self.games_sheet(ui, s),
                        Sheet::AddGame => self.add_sheet(ui, s),
                        Sheet::Close(keys) => self.close_sheet(ui, s, keys),
                        Sheet::Recycle(i) => self.recycle_sheet(ui, *i),
                        Sheet::Forget(b) => self.forget_sheet(ui, *b),
                        Sheet::Licences => self.licence_sheet(ui),
                    };
                    ui.add_space(4.0);
                });
            });
        });
        if close && self.sheet.as_ref() == Some(&sheet) {
            self.sheet = None;
        }
    }

    fn languages(&mut self, ui: &mut Ui) {
        let mut l = match self.settings.lang {
            Lang::Auto => if i18n::norwegian() { Lang::No } else { Lang::En },
            l => l,
        };
        if choose(ui, &mut l, &[(Lang::No, "Norsk"), (Lang::En, "English")]) {
            self.settings.lang = l;
            i18n::set(l);
            self.save();
        }
    }

    fn welcome(&mut self, ui: &mut Ui) -> bool {
        self.languages(ui);
        ui.add_space(10.0);
        say(ui, t("Er det plass til spillet?", "Is there room for the game?"), bold(30.0), TEXT);
        ui.add_space(4.0);
        // The whole idea in one picture, with the numbers left out.
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
        name(&resp, t("Tegning av et spill som skyves inn i et ledig rom", "Drawing of a game sliding into a free space"));
        let (y0, y1) = (r.top() + 8.0, r.top() + 46.0);
        let (x0, x1) = (r.left() + 2.0, r.right() - 2.0);
        let at = |f: f32| x0 + (x1 - x0) * f;
        ui.painter().rect_filled(Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)), 0, PANEL);
        for (a, b, c) in [(0.0, 0.12, FIXED), (0.125, 0.21, BLOCK), (0.215, 0.36, BLOCK), (0.365, 0.80, GAME)] {
            ui.painter().rect_filled(Rect::from_min_max(pos2(at(a), y0), pos2(at(b), y1)), 1, c);
        }
        for x in [x0, x1] {
            ui.painter().vline(x, (y0 - 6.0)..=(y1 + 6.0), Stroke::new(2.0, TEXT));
        }
        dimension(ui, at(0.80), x1, y1 + 10.0, "", TEXT, (x0, x1));
        ui.add_space(6.0);
        for (a, b) in [
            (t("Før du spiller", "Before you play"), t("Se om spillet får plass, og hvilke få apper som må lukkes hvis det ikke gjør det.", "See whether the game fits, and the few apps to close if it does not.")),
            (t("Mens du spiller", "While you play"), t("Freeplay måler i bakgrunnen. Det tegner ikke over spillet og rører det ikke.", "Freeplay measures in the background. It never draws over the game or touches it.")),
            (t("Etterpå", "Afterwards"), t("Få vite hva som holdt igjen, og hva som faktisk hjelper.", "Find out what held you back, and what actually helps.")),
        ] {
            say(ui, a, bold(16.0), TEXT);
            note(ui, b);
            ui.add_space(2.0);
        }
        ui.add_space(4.0);
        rule(ui);
        ui.add_space(4.0);
        note(ui, t(
            "Ingenting sendes fra PC-en. Freeplay lukker eller flytter aldri noe uten at du har sagt ja, og bruker ikke administratorrettigheter.",
            "Nothing leaves your PC. Freeplay never closes or moves anything without your yes, and never uses administrator rights.",
        ));
        ui.add_space(4.0);
        let mut auto = self.settings.auto;
        if check(ui, &mut auto, t("Mål spill automatisk når de kjører", "Measure games automatically while they run")) {
            self.set_auto(auto);
        }
        ui.add_space(10.0);
        if button(ui, t("Kom i gang", "Get started"), Look::Main).clicked() {
            self.settings.welcomed = true;
            self.save();
            return true;
        }
        false
    }

    fn set_auto(&mut self, on: bool) {
        self.settings.auto = on;
        self.live.lock().unwrap().auto = on;
        self.save();
    }

    fn settings_sheet(&mut self, ui: &mut Ui) -> bool {
        say(ui, t("Innstillinger", "Settings"), bold(24.0), TEXT);
        ui.add_space(8.0);
        heading(ui, t("Språk", "Language"));
        self.languages(ui);
        ui.add_space(12.0);
        heading(ui, t("Måling", "Measuring"));
        let mut auto = self.settings.auto;
        if check(ui, &mut auto, t("Mål spill automatisk når de kjører", "Measure games automatically while they run")) {
            self.set_auto(auto);
        }
        note(ui, t("Freeplay må være åpent, men kan være minimert.", "Freeplay has to be open, but may be minimised."));
        ui.add_space(12.0);
        if !self.settings.keep.is_empty() {
            heading(ui, t("Foreslås aldri lukket", "Never suggested for closing"));
            let list: Vec<String> = self.settings.keep.iter().cloned().collect();
            for k in list {
                ui.horizontal(|ui| {
                    say(ui, crate::model::pretty(&k), body(15.0), TEXT);
                    ui.push_id(&k, |ui| {
                        if button(ui, t("Fjern", "Remove"), Look::Quiet).clicked() {
                            self.settings.keep.remove(&k);
                            self.planned = None;
                            self.save();
                        }
                    });
                });
            }
            ui.add_space(12.0);
        }
        if !self.settings.added.is_empty() {
            heading(ui, t("Spill du har lagt til", "Games you added"));
            let list = self.settings.added.clone();
            for p in list {
                ui.horizontal(|ui| {
                    say(ui, crate::games::own(&p).name, body(15.0), TEXT);
                    ui.push_id(&p, |ui| {
                        if button(ui, t("Fjern", "Remove"), Look::Quiet).clicked() {
                            let id = crate::games::own(&p).id;
                            self.settings.added.retain(|x| *x != p);
                            self.games.retain(|g| g.id != id);
                            self.live.lock().unwrap().set_games(&self.games);
                            self.save();
                        }
                    });
                });
            }
            ui.add_space(12.0);
        }
        heading(ui, t("Dine data", "Your data"));
        note(ui, t("Innstillinger, økter og mappestørrelser ligger bare på denne PC-en. Slett mappen for å fjerne alt.", "Settings, sessions and folder sizes stay on this PC. Delete the folder to remove everything."));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            if let Some(d) = self.files.dir.clone()
                && button(ui, t("Åpne datamappen", "Open the data folder"), Look::Plain).clicked()
            {
                self.open(Place::Folder(d.to_string_lossy().into()));
            }
            if button(ui, t("Vis velkomsten igjen", "Show the welcome again"), Look::Quiet).clicked() {
                self.sheet = Some(Sheet::Welcome);
            }
        });
        ui.add_space(12.0);
        rule(ui);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            note(ui, concat!("Freeplay ", env!("CARGO_PKG_VERSION")));
            if button(ui, t("Lisenser", "Licences"), Look::Quiet).clicked() {
                self.sheet = Some(Sheet::Licences);
            }
        });
        ui.add_space(6.0);
        button(ui, t("Ferdig", "Done"), Look::Main).clicked()
    }

    fn licence_sheet(&mut self, ui: &mut Ui) -> bool {
        say(ui, t("Lisenser", "Licences"), bold(24.0), TEXT);
        note(ui, t("Freeplay har åpen kildekode, med lisensen MIT eller Apache-2.0. Det er bygget med disse:", "Freeplay is open source, under MIT or Apache-2.0. It is built with these:"));
        ui.add_space(6.0);
        for part in LICENCES.split("\n\n") {
            say(ui, part.trim(), body(13.0), DIM);
        }
        ui.add_space(6.0);
        button(ui, t("Lukk", "Close"), Look::Main).clicked()
    }

    fn games_sheet(&mut self, ui: &mut Ui, s: &Snapshot) -> bool {
        say(ui, t("Velg spill", "Choose game"), bold(24.0), TEXT);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let e = egui::TextEdit::singleline(&mut self.find).hint_text(t("Søk", "Search")).desired_width(220.0).margin(egui::Margin::symmetric(10, 8));
            ui.add(e);
            if button(ui, t("Legg til et spill …", "Add a game …"), Look::Quiet).clicked() {
                self.sheet = Some(Sheet::AddGame);
            }
        });
        ui.add_space(6.0);
        let find = self.find.to_lowercase();
        let list: Vec<Game> = self.games.iter().filter(|g| find.is_empty() || self.game_name(g).to_lowercase().contains(&find)).cloned().collect();
        if self.games.len() <= 1 {
            note(ui, t("Fant ingen spill fra Steam, Epic, GOG, Xbox, Riot eller Roblox. Start spillet og legg det til.", "Found no games from Steam, Epic, GOG, Xbox, Riot or Roblox. Start the game and add it."));
        }
        let mut done = false;
        for g in &list {
            let w = ui.available_width();
            let (r, resp) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
            let title = self.game_name(g);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &title));
            if resp.hovered() {
                ui.painter().rect_filled(r, 2, PANEL);
            }
            ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
            let exe = g.exe.as_ref().map(|e| e.to_string_lossy().to_string());
            self.icons.draw(ui, pos2(r.left() + 18.0, r.center().y), exe.as_deref(), &title);
            let (_, basis) = self.need(g, s);
            let how = match basis {
                Basis::Measured(at) => tf!("målt {}", "measured {}", day(at, unix_now())),
                Basis::Guess(_) => t("anslag", "estimate").into(),
            };
            let sub = if g.id == OTHER {
                t("Se om noe du vurderer å kjøpe, ville fått plass", "See whether something you might buy would fit").to_string()
            } else {
                format!("{}, {how}", g.store.name())
            };
            fit_text(ui, pos2(r.left() + 42.0, r.center().y - 8.5), w - 130.0, &title, medium(15.0), TEXT);
            fit_text(ui, pos2(r.left() + 42.0, r.center().y + 9.5), w - 130.0, &sub, body(13.0), DIM);
            if g.bytes > 0 {
                text(ui, pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, &gb(g.bytes), body(15.0), DIM);
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(r, 2, Stroke::new(1.5, TEXT), StrokeKind::Inside);
            }
            if resp.clicked() {
                self.choose_game(&g.id);
                done = true;
            }
        }
        done
    }

    fn add_sheet(&mut self, ui: &mut Ui, s: &Snapshot) -> bool {
        say(ui, t("Legg til et spill", "Add a game"), bold(24.0), TEXT);
        note(ui, t("Start spillet først. Så velger du det her blant programmene som er åpne.", "Start the game first. Then pick it here among the open programs."));
        ui.add_space(6.0);
        let mut v: Vec<_> = s.families.iter().filter(|f| f.kind == Kind::App && f.windowed && f.path.is_some() && f.key != "freeplay.exe").collect();
        v.sort_by(|a, b| b.gpu.total_cmp(&a.gpu).then(b.vram.cmp(&a.vram)));
        let mut done = false;
        for f in v {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &f.name));
            if resp.hovered() {
                ui.painter().rect_filled(r, 2, PANEL);
            }
            ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
            self.icons.draw(ui, pos2(r.left() + 18.0, r.center().y), f.path.as_deref(), &f.name);
            fit_text(ui, pos2(r.left() + 42.0, r.center().y), r.width() - 150.0, &f.name, medium(15.0), TEXT);
            text(ui, pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, &gb(f.ram), body(15.0), DIM);
            if resp.clicked() {
                self.add_game(f.path.as_deref().unwrap());
                done = true;
            }
        }
        ui.add_space(8.0);
        button(ui, t("Avbryt", "Cancel"), Look::Plain).clicked() || done
    }

    fn close_sheet(&mut self, ui: &mut Ui, s: &Snapshot, keys: &[String]) -> bool {
        let v: Vec<_> = keys.iter().filter_map(|k| s.family(k)).collect();
        if v.is_empty() {
            return true;
        }
        let all: Vec<String> = v.iter().map(|f| f.name.clone()).collect();
        say(ui, tf!("Be {} lukke seg?", "Ask {} to close?", names(&all)), bold(24.0), TEXT);
        note(ui, t(
            "Appene får samme beskjed som når du trykker på krysset. De kan spørre om du vil lagre, og de kan si nei. Freeplay tvinger dem ikke.",
            "The apps get the same message as when you press the X. They can ask you to save, and they can say no. Freeplay never forces them.",
        ));
        ui.add_space(6.0);
        let both = s.own_vram().is_some();
        // Room for a second figure column when the card has its own memory.
        let c2 = if both { 96.0 } else { 0.0 };
        let (h, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
        text(ui, h.right_center() - vec2(c2, 0.0), Align2::RIGHT_CENTER, "RAM", body(13.0), DIM);
        if both {
            text(ui, h.right_center(), Align2::RIGHT_CENTER, t("Skjermminne", "Video mem."), body(13.0), DIM);
        }
        for f in &v {
            let w = ui.available_width();
            let warn = if f.is_work() {
                Some(t("Kan ha ulagret arbeid eller en jobb i gang", "May have unsaved work or a job running"))
            } else if !f.windowed {
                Some(t("Har ikke noe vindu. Du må nok lukke den ved klokken", "Has no window. You will probably have to close it by the clock"))
            } else {
                None
            };
            let (r, resp) = ui.allocate_exact_size(vec2(w, if warn.is_some() { 48.0 } else { 38.0 }), Sense::hover());
            name(&resp, format!("{}, {} RAM", f.name, gb(f.ram)));
            ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
            self.icons.draw(ui, pos2(r.left() + 13.0, r.center().y), f.path.as_deref(), &f.name);
            let y = r.center().y - if warn.is_some() { 8.5 } else { 0.0 };
            fit_text(ui, pos2(r.left() + 38.0, y), w - 210.0, &f.name, medium(15.0), TEXT);
            if let Some(x) = warn {
                fit_text(ui, pos2(r.left() + 38.0, y + 18.0), w - 210.0, x, body(13.0), DIM);
            }
            text(ui, r.right_center() - vec2(c2, 0.0), Align2::RIGHT_CENTER, &gb(f.ram), medium(15.0), TEXT);
            if both {
                text(ui, r.right_center(), Align2::RIGHT_CENTER, &if f.vram > MB { gb(f.vram) } else { "–".into() }, medium(15.0), TEXT);
            }
        }
        let gives = crate::fit::Gives::of(s);
        let sum = v.iter().fold(crate::fit::Margin::default(), |m, f| m.plus(gives.back(f)));
        let (ram, vram) = (sum.ram as u64, sum.vram as u64);
        let v2 = if s.own_vram().is_some() && vram > 0 { tf!(" og {} skjermminne", " and {} of video memory", gb(vram)) } else { String::new() };
        note(ui, tf!("Gir omtrent {} RAM{v2}. Virkningen måles etterpå.", "Gives about {} of RAM{v2}. The effect is measured afterwards.", gb(ram)));
        ui.add_space(8.0);
        let mut done = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            if button(ui, t("Be dem lukke seg", "Ask them to close"), Look::Main).clicked() {
                self.ask(s, keys);
                self.out.clear();
                self.touched = false;
                done = true;
            }
            done |= button(ui, t("Avbryt", "Cancel"), Look::Plain).clicked();
        });
        if done && self.asked.is_some() {
            self.view = super::View::Ready;
        }
        done
    }

    fn recycle_sheet(&mut self, ui: &mut Ui, i: usize) -> bool {
        let Some(h) = self.disk.tree().and_then(|t| t.hits.get(i)).cloned() else { return true };
        say(ui, tf!("Flytte {} til papirkurven?", "Move {} to the Recycle Bin?", gb(h.bytes)), bold(24.0), TEXT);
        ui.add_space(4.0);
        say(ui, h.title(), medium(16.0), TEXT);
        note(ui, h.path.clone());
        ui.add_space(8.0);
        let recent = days_since(h.newest).filter(|d| *d < 3);
        if let Some(d) = recent {
            say(ui, tf!("Mappen ble endret {}. Er prosjektet i bruk, bør du vente.", "The folder changed {}. If the project is in use, wait.", ago(d)), medium(15.0), SHORT);
            ui.add_space(4.0);
        }
        let back = match h.what.undo() {
            "" => t("Gjenopprett fra papirkurven.", "Restore it from the Recycle Bin.").to_string(),
            u => tf!("Gjenopprett fra papirkurven. Er den tømt: {u}", "Restore it from the Recycle Bin. If that is emptied: {u}"),
        };
        for (a, b) in [
            (t("Det koster", "What it costs"), h.what.note()),
            (t("Få det tilbake", "Getting it back"), &back),
            (t("Plassen", "The space"), t("Blir ledig først når du tømmer papirkurven.", "Is freed only when you empty the Recycle Bin.")),
        ] {
            say(ui, a, bold(15.0), TEXT);
            note(ui, b);
            ui.add_space(6.0);
        }
        ui.add_space(10.0);
        let mut done = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            if button(ui, t("Flytt til papirkurven", "Move to the Recycle Bin"), Look::Main).clicked() {
                self.recycle(i, ui.ctx());
                done = true;
            }
            done |= button(ui, t("Avbryt", "Cancel"), Look::Plain).clicked();
        });
        done
    }

    fn forget_sheet(&mut self, ui: &mut Ui, begun: u64) -> bool {
        say(ui, t("Slette økten?", "Delete the session?"), bold(24.0), TEXT);
        note(ui, t("Målingen slettes fra denne PC-en og kan ikke hentes tilbake. Spillet selv røres ikke.", "The measurement is deleted from this PC and cannot be brought back. The game itself is not touched."));
        ui.add_space(10.0);
        let mut done = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            if button(ui, t("Slett økten", "Delete session"), Look::Main).clicked() {
                match self.files.forget_session(begun) {
                    Ok(()) => self.sessions.retain(|s| s.begun != begun),
                    Err(e) => self.say(tf!("Kunne ikke slette: {e}", "Could not delete: {e}")),
                }
                done = true;
            }
            done |= button(ui, t("Avbryt", "Cancel"), Look::Plain).clicked();
        });
        done
    }
}

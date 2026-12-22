pub mod disk;
pub mod theme;
pub mod views;
pub mod widgets;

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Key, Sense, Stroke, Ui, WidgetInfo, Role, pos2, vec2};

use crate::fit::Need;
use crate::fmt::gb;
use crate::model::{self, Point, Snapshot};
use crate::plan::Plan;
use crate::session::Session;
use theme::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Now,
    Apps,
    Fit,
    Session,
    Disk,
    Plan,
}

pub const VIEWS: [(View, &str); 6] = [
    (View::Now, "Nå"),
    (View::Apps, "Apper"),
    (View::Fit, "Plass til spill"),
    (View::Session, "Økt"),
    (View::Disk, "Disk"),
    (View::Plan, "Plan"),
];

/// Oppdateres av måletråden, også når vinduet er skjult bak et spill.
#[derive(Default)]
pub struct Live {
    pub snap: Option<Arc<Snapshot>>,
    pub history: VecDeque<Point>,
    pub session: Option<Session>,
}

impl Live {
    pub fn push(&mut self, s: Snapshot) {
        self.history.push_back(Point {
            cpu: s.cpu,
            core: s.cores.iter().copied().fold(0.0, f32::max),
            gpu: s.gpu.as_ref().map_or(0.0, |g| g.load),
            pages: s.mem.pages_in,
        });
        if self.history.len() > 120 {
            self.history.pop_front();
        }
        if let Some(x) = &mut self.session {
            x.push(&s);
        }
        self.snap = Some(Arc::new(s));
    }
}

pub struct App {
    pub live: Arc<Mutex<Live>>,
    hidden: Arc<AtomicBool>,
    pub view: View,
    pub need: Need,
    pub keep: HashSet<String>,
    pub plan: Plan,
    pub apps: views::AppsState,
    pub disk: disk::DiskState,
    /// Rapporter og referanser havner i mappen programmet ligger i.
    pub out_dir: PathBuf,
    pub toast: Option<(String, Instant)>,
}

impl App {
    /// Uten måletråd. Brukes av testene.
    pub fn with_data(live: Live, out_dir: PathBuf) -> Self {
        Self {
            live: Arc::new(Mutex::new(live)),
            hidden: Arc::default(),
            view: View::Now,
            need: Need::default(),
            keep: HashSet::new(),
            plan: Plan::default(),
            apps: Default::default(),
            disk: Default::default(),
            out_dir,
            toast: None,
        }
    }

    pub fn start(ctx: &egui::Context) -> Self {
        theme::install(ctx);
        let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default();
        let app = Self::with_data(Live::default(), dir.join("rapporter"));
        let (live, hidden, ctx) = (app.live.clone(), app.hidden.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut reader = crate::sys::Reader::new();
            let mut prev = reader.read();
            std::thread::sleep(Duration::from_millis(400));
            loop {
                let raw = reader.read();
                let snap = model::build(&raw, Some(&prev));
                prev = raw;
                let recording = {
                    let mut l = live.lock().unwrap();
                    l.push(snap);
                    l.session.as_ref().is_some_and(|s| s.running)
                };
                let quiet = hidden.load(Relaxed);
                if !quiet {
                    ctx.request_repaint();
                }
                std::thread::sleep(Duration::from_secs(if quiet && !recording { 4 } else { 1 }));
            }
        });
        app
    }

    pub fn say(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), Instant::now()));
    }

    pub fn save_report(&mut self, stem: &str, text: &str) {
        match crate::plan::save(&self.out_dir, stem, text) {
            Ok(p) => self.say(format!("Lagret {}", p.display())),
            Err(e) => self.say(format!("Kunne ikke lagre: {e}")),
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let hidden = ui.input(|i| i.viewport().minimized.unwrap_or(false));
        self.hidden.store(hidden, Relaxed);
        if !ui.ctx().egui_wants_keyboard_input() {
            for (k, (v, _)) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].iter().zip(VIEWS) {
                if ui.input(|i| i.key_pressed(*k) && i.modifiers.is_none()) {
                    self.view = v;
                }
            }
        }
        self.disk.poll();
        let wide = ui.available_width() >= 940.0;
        let snap = self.live.lock().unwrap().snap.clone();
        if wide {
            egui::Panel::left("meny")
                .exact_size(196.0)
                .resizable(false)
                .frame(egui::Frame::new().fill(PANEL).inner_margin(12))
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        ui.label(egui::RichText::new("Spillrom").font(bold(20.0)));
                    });
                    ui.add_space(14.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for v in VIEWS {
                        self.nav(ui, v, 172.0);
                    }
                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                        widgets::note(ui, "Leser bare. Endrer ingenting på PC-en.");
                        if let Some(s) = snap.as_ref().filter(|s| !s.missing.is_empty()) {
                            widgets::note(ui, format!("Får ikke lest: {}", s.missing.join(", ")));
                        }
                    });
                });
        } else {
            egui::Panel::top("meny-smal")
                .resizable(false)
                .frame(egui::Frame::new().fill(PANEL).inner_margin(8))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for v in VIEWS {
                            let w = ui.painter().layout_no_wrap(self.nav_text(v), bold(14.0), TEXT).size().x + 24.0;
                            self.nav(ui, v, w);
                        }
                    });
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(if wide { egui::Margin::symmetric(28, 22) } else { egui::Margin::symmetric(14, 14) }))
            .show(ui, |ui| {
                let Some(s) = snap else {
                    ui.centered_and_justified(|ui| ui.label("Måler maskinen …"));
                    return;
                };
                match self.view {
                    View::Now => self.now(ui, &s),
                    View::Apps => self.apps_view(ui, &s),
                    View::Fit => self.fit_view(ui, &s),
                    View::Session => self.session_view(ui, &s),
                    View::Disk => self.disk_view(ui, &s),
                    View::Plan => self.plan_view(ui, &s),
                }
            });
        self.show_toast(ui);
    }

    fn nav_text(&self, (v, name): (View, &str)) -> String {
        match v {
            View::Plan if !self.plan.items.is_empty() => format!("{name} ({})", self.plan.items.len()),
            _ => name.into(),
        }
    }

    fn nav(&mut self, ui: &mut Ui, v: (View, &str), w: f32) {
        let label = self.nav_text(v);
        let on = self.view == v.0;
        let (rect, r) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
        r.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, &label));
        if on || r.hovered() {
            ui.painter().rect_filled(rect, 6, if on { HOVER } else { RAISED });
        }
        if r.has_focus() {
            ui.painter().rect_stroke(rect, 6, Stroke::new(2.0, APPS), egui::StrokeKind::Inside);
        }
        let f = if on { bold(14.0) } else { body(14.0) };
        let at = widgets::text(ui, pos2(rect.left() + 12.0, rect.center().y), Align2::LEFT_CENTER, &label, f, if on { TEXT } else { DIM });
        let recording = v.0 == View::Session && self.live.lock().unwrap().session.as_ref().is_some_and(|s| s.running);
        if recording {
            ui.painter().circle_filled(pos2(at.right() + 8.0, rect.center().y), 4.0, BAD);
        }
        if r.clicked() {
            self.view = v.0;
        }
    }

    fn show_toast(&mut self, ui: &mut Ui) {
        let Some((s, at)) = &self.toast else { return };
        if at.elapsed() > Duration::from_secs(6) {
            self.toast = None;
            return;
        }
        egui::Area::new(egui::Id::unique("melding")).anchor(Align2::RIGHT_BOTTOM, vec2(-20.0, -20.0)).interactable(false).show(ui.ctx(), |ui| {
            egui::Frame::new().fill(HOVER).corner_radius(8).inner_margin(12).show(ui, |ui| {
                ui.set_max_width(460.0);
                ui.label(s);
            });
        });
    }

    pub(crate) fn plan_line(&self, s: &Snapshot) -> Option<String> {
        if self.plan.items.is_empty() {
            return None;
        }
        let g = self.plan.gain(s);
        Some(format!("Planen anslår {} RAM og {} skjermminne frigjort.", gb(g.ram), gb(g.vram)))
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.show(ui);
    }
}

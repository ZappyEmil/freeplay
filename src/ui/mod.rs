//! The window's contents. Everything here can be drawn without a window, which is how the tests
//! and the screenshots work.

pub mod apps;
pub mod disk;
pub mod icons;
pub mod kit;
pub mod ready;
pub mod sessions;
pub mod sheets;
pub mod theme;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Align2, Key, Role, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

use crate::act::{Hands, Place};
use crate::demo::{self, Demo};
use crate::fit::Need;
use crate::games::{Game, Store, Weight};
use crate::i18n::{self, t};
use crate::live::{self, Live, Source};
use crate::model::Snapshot;
use crate::session::{Session, measured};
use crate::store::{Files, Settings};
use kit::*;
use theme::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Ready,
    Apps,
    Disk,
    Sessions,
}

pub const VIEWS: [View; 4] = [View::Ready, View::Apps, View::Disk, View::Sessions];

impl View {
    pub fn name(self) -> &'static str {
        match self {
            View::Ready => t("Klar", "Ready"),
            View::Apps => t("Apper", "Apps"),
            View::Disk => "Disk",
            View::Sessions => t("Økter", "Sessions"),
        }
    }
}

/// Something that covers the window until it is answered or closed.
#[derive(Clone, Debug, PartialEq)]
pub enum Sheet {
    Welcome,
    Settings,
    Games,
    AddGame,
    /// Apps to ask, by key.
    Close(Vec<String>),
    /// Position in the findings of the shown disk.
    Recycle(usize),
    Forget(u64),
    Licences,
}

pub struct AskedApp {
    pub key: String,
    pub name: String,
    pub path: Option<String>,
    pub answer: Result<usize, String>,
    pub gone: bool,
    /// RAM and video memory it held when it was asked.
    pub held: (u64, u64),
}

/// Apps that were asked to close, and what it gave.
pub struct Asked {
    pub at: Instant,
    pub before: (u64, u64),
    pub gained: (i64, i64),
    pub apps: Vec<AskedApp>,
}

/// Where the need of a game comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Basis {
    /// Unix time of the latest session.
    Measured(u64),
    Guess(Weight),
}

/// Stands for a game that is not installed.
pub const OTHER: &str = "other";

type Loaded = (Vec<Game>, Vec<Session>);

pub struct App {
    pub live: Arc<Mutex<Live>>,
    pub hands: Hands,
    pub files: Files,
    pub settings: Settings,
    pub games: Vec<Game>,
    /// Newest first.
    pub sessions: Vec<Session>,
    pub view: View,
    pub sheet: Option<Sheet>,
    /// Apps marked to close, by key.
    pub out: BTreeSet<String>,
    planned: Option<(String, Need)>,
    /// The marks are the user's own, so they are left alone when the machine changes.
    touched: bool,
    pub asked: Option<Asked>,
    pub apps: apps::AppsState,
    pub disk: disk::DiskState,
    pub shown: sessions::Shown,
    /// Session that ended while the user was away.
    pub fresh: Option<u64>,
    pub toast: Option<(String, Instant)>,
    pub demo: Option<Arc<Mutex<Demo>>>,
    more: bool,
    find: String,
    hot: Option<String>,
    icons: icons::Icons,
    hidden: Arc<AtomicBool>,
    loading: Option<Receiver<Loaded>>,
}

impl App {
    pub fn new(live: Live, files: Files, hands: Hands, settings: Settings) -> Self {
        i18n::set(settings.lang);
        Self {
            live: Arc::new(Mutex::new(live)),
            hands,
            files,
            sheet: (!settings.welcomed).then_some(Sheet::Welcome),
            settings,
            games: vec![],
            sessions: vec![],
            view: View::Ready,
            out: BTreeSet::new(),
            planned: None,
            touched: false,
            asked: None,
            apps: Default::default(),
            disk: Default::default(),
            shown: Default::default(),
            fresh: None,
            toast: None,
            demo: None,
            more: false,
            find: String::new(),
            hot: None,
            icons: Default::default(),
            hidden: Arc::default(),
            loading: None,
        }
    }

    /// The made-up PC, without a clock of its own: call `beat` to move it one second.
    pub fn pretend(mut settings: Settings) -> Self {
        settings.auto = true;
        let hands = Hands::pretend();
        let Hands::Pretend(_, closed) = &hands else { unreachable!() };
        let demo = Arc::new(Mutex::new(Demo::new(closed.clone())));
        let mut app = Self::new(Live::new(Files::default(), true), Files::default(), hands, settings);
        app.demo = Some(demo);
        app.take(demo::games(), demo::sessions());
        app
    }

    pub fn beat(&mut self, seconds: u32) {
        let Some(d) = &self.demo else { return };
        let mut d = d.lock().unwrap();
        let mut prev = d.read();
        for _ in 0..seconds {
            let raw = d.read();
            self.live.lock().unwrap().push(crate::model::build(&raw, Some(&prev), &demo::startup()));
            prev = raw;
        }
    }

    pub fn start(ctx: &egui::Context, demo: bool) -> Self {
        theme::install(ctx);
        MOTION.store(crate::sys::windows::animations(), Relaxed);
        let mut app = if demo {
            Self::pretend(Settings::default())
        } else {
            let files = Files::user();
            let settings = files.settings();
            let (tx, rx) = channel();
            let (f, added, c) = (files.clone(), settings.added.clone(), ctx.clone());
            std::thread::spawn(move || {
                let games = crate::games::installed(&crate::sys::volumes(), &added);
                let _ = tx.send((games, f.sessions()));
                c.request_repaint();
            });
            let mut a = Self::new(Live::new(files.clone(), settings.auto), files, Hands::Real, settings);
            a.loading = Some(rx);
            a
        };
        app.icons.start(ctx, !demo);
        let (d, c) = (app.demo.clone(), ctx.clone());
        let make = move || match d {
            Some(d) => Source::Demo(d),
            None => Source::Real(Box::default()),
        };
        live::run(make, app.live.clone(), app.hidden.clone(), move || c.request_repaint_after(Duration::from_millis(1)));
        app
    }

    pub fn take(&mut self, mut games: Vec<Game>, sessions: Vec<Session>) {
        games.push(Game { id: OTHER.into(), name: String::new(), store: Store::Own, dir: Default::default(), exe: None, bytes: 0, played: None, launch: None });
        self.live.lock().unwrap().set_games(&games);
        self.games = games;
        self.sessions = sessions;
    }

    pub fn set_hidden(&self, on: bool) {
        self.hidden.store(on, Relaxed);
    }

    pub fn closing(&mut self, size: [f32; 2]) {
        self.live.lock().unwrap().stop(false);
        self.settings.size = size;
        self.save();
    }

    pub fn save(&mut self) {
        if let Err(e) = self.files.save_settings(&self.settings) {
            self.say(crate::tf!("Innstillingene ble ikke lagret: {e}", "Settings were not saved: {e}"));
        }
    }

    pub fn say(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), Instant::now()));
    }

    pub fn open(&mut self, p: Place) {
        if let Err(e) = self.hands.open(&p) {
            self.say(e);
        }
    }

    pub fn game_name(&self, g: &Game) -> String {
        if g.id == OTHER { t("Et spill jeg ikke har", "A game I do not have").into() } else { g.name.clone() }
    }

    pub fn game(&self) -> Option<&Game> {
        let want = self.settings.game.as_ref();
        self.games.iter().find(|g| Some(&g.id) == want).or(self.games.first())
    }

    /// Measured on this machine if possible, otherwise guessed and marked as such.
    pub fn need(&self, g: &Game, s: &Snapshot) -> (Need, Basis) {
        if let Some((n, when)) = measured(&self.sessions, &g.id) {
            return (n, Basis::Measured(when));
        }
        let w = self.settings.weight.get(&g.id).copied().unwrap_or(g.weight());
        (w.need(s.mem.total, s.own_vram().map_or(0, |c| c.total)), Basis::Guess(w))
    }

    /// Picks up what the background threads have finished.
    fn collect(&mut self) {
        if let Some((g, s)) = self.loading.as_ref().and_then(|r| r.try_recv().ok()) {
            self.loading = None;
            self.take(g, s);
        }
        let done = std::mem::take(&mut self.live.lock().unwrap().done);
        for s in done {
            self.fresh = Some(s.begun);
            self.shown.pick = Some(s.begun);
            self.settings.game = Some(s.game.clone());
            self.sessions.retain(|x| x.begun != s.begun);
            self.sessions.insert(0, s);
        }
        self.poll_disk();
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if ui.input(|i| i.pointer.any_released() || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. } | egui::Event::AccessKitActionRequest(_)))) {
            stir(ui.ctx());
        }
        self.collect();
        self.icons.collect(ui.ctx());
        let snap = self.live.lock().unwrap().snap.clone();
        if let Some(s) = &snap
            && self.follow_up(s)
        {
            stir(ui.ctx());
        }
        if self.sheet.is_none() && !ui.ctx().egui_wants_keyboard_input() {
            for (k, v) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4].iter().zip(VIEWS) {
                if ui.input(|i| i.key_pressed(*k) && i.modifiers.is_none()) {
                    self.view = v;
                }
            }
        }
        let covered = self.sheet.is_some();
        egui::Panel::top("bar").exact_size(56.0).resizable(false).show_separator_line(false).frame(egui::Frame::new().fill(BASE)).show(ui, |ui| {
            ui.add_enabled_ui(!covered, |ui| self.bar(ui));
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BASE)).show(ui, |ui| {
            ui.add_enabled_ui(!covered, |ui| {
                let Some(s) = &snap else {
                    ui.centered_and_justified(|ui| say(ui, t("Måler maskinen …", "Measuring the machine …"), body(16.0), DIM));
                    return;
                };
                let was = self.hot.take();
                egui::ScrollArea::vertical().id_salt(self.view as u8).auto_shrink(false).show(ui, |ui| {
                    let (left, w) = column(ui.available_width());
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(left);
                        ui.vertical(|ui| {
                            ui.set_width(w);
                            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                            ui.add_space(12.0);
                            // The app under the pointer lights up everywhere it appears, one frame later.
                            self.hot = was.clone();
                            match self.view {
                                View::Ready => self.ready_view(ui, s),
                                View::Apps => self.apps_view(ui, s),
                                View::Disk => self.disk_view(ui, s),
                                View::Sessions => self.sessions_view(ui),
                            }
                            ui.add_space(32.0);
                        });
                    });
                });
                if self.hot != was {
                    ui.request_repaint();
                }
            });
        });
        if let Some(s) = &snap {
            self.show_sheet(ui, s);
        }
        self.show_toast(ui);
    }

    fn bar(&mut self, ui: &mut Ui) {
        let all = ui.max_rect();
        let wide = all.width() > 700.0;
        let (margin, _) = column(all.width());
        let (mut x, mid) = (all.left() + if wide { margin } else { 10.0 }, all.center().y);
        if wide {
            // The mark: block, game, clearance, wall.
            for (a, b, h, c) in [(0.0, 8.0, 16.0, BLOCK), (10.0, 19.0, 16.0, GAME), (24.0, 26.5, 24.0, TEXT)] {
                ui.painter().rect_filled(egui::Rect::from_min_max(pos2(x + a, mid - h / 2.0), pos2(x + b, mid + h / 2.0)), 1, c);
            }
            x = text(ui, pos2(x + 38.0, mid), Align2::LEFT_CENTER, "Spillrom", bold(19.0), TEXT).right() + 32.0;
        }
        let recording = self.live.lock().unwrap().rec.is_some();
        for v in VIEWS {
            let on = self.view == v;
            let f = if on { bold(15.0) } else { medium(15.0) };
            let w = width(ui, v.name(), f.clone()) + if wide { 28.0 } else { 22.0 };
            let r = egui::Rect::from_min_size(pos2(x, all.top()), vec2(w, all.height()));
            x += w;
            let resp = ui.interact(r, ui.scope_id().with(("tab", v as u8)), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, v.name()));
            text(ui, r.center(), Align2::CENTER_CENTER, v.name(), f, if on || resp.hovered() { TEXT } else { DIM });
            if on {
                ui.painter().hline(r.shrink2(vec2(12.0, 0.0)).x_range(), all.bottom() - 1.5, Stroke::new(3.0, TEXT));
            }
            if v == View::Ready && recording {
                ui.painter().circle_filled(pos2(r.right() - 7.0, mid - 7.0), 3.5, GAME);
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(r.shrink(6.0), 3, Stroke::new(1.5, TEXT), egui::StrokeKind::Inside);
            }
            if resp.clicked() {
                self.view = v;
            }
        }
        ui.painter().hline(all.x_range(), all.bottom() - 0.5, Stroke::new(1.0, LINE));
        let label = t("Innstillinger", "Settings");
        let short = all.right() - x < 240.0;
        let w = if short { 38.0 } else { width(ui, label, medium(15.0)) + 20.0 };
        let end = all.right() - if wide { margin - 8.0 } else { 6.0 };
        let r = egui::Rect::from_min_max(pos2(end - w, mid - 16.0), pos2(end, mid + 16.0));
        let resp = if short {
            let resp = ui.interact(r, ui.scope_id().with("settings"), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
            let c = if resp.hovered() { TEXT } else { DIM };
            for (i, k) in [-5.0f32, 0.0, 5.0].iter().enumerate() {
                let y = r.center().y + k;
                ui.painter().hline((r.center().x - 9.0)..=(r.center().x + 9.0), y, Stroke::new(1.5, c));
                ui.painter().circle_filled(pos2(r.center().x + [-4.0, 4.0, -1.0][i], y), 2.6, c);
            }
            resp.on_hover_text(label)
        } else {
            button_at(ui, r, "settings", label, Look::Quiet)
        };
        if resp.clicked() {
            self.sheet = Some(Sheet::Settings);
        }
        if self.demo.is_some() && r.left() - x > 90.0 {
            let long = t("Demo med oppdiktede data", "Demo with made-up data");
            let s = if r.left() - x > width(ui, long, medium(13.0)) + 40.0 { long } else { "Demo" };
            let w = width(ui, s, medium(13.0)) + 16.0;
            let b = egui::Rect::from_min_size(pos2(r.left() - w - 10.0, mid - 12.0), vec2(w, 24.0));
            ui.painter().rect_stroke(b, 3, Stroke::new(1.0, DRAFT), egui::StrokeKind::Inside);
            text(ui, b.center(), Align2::CENTER_CENTER, s, medium(13.0), DIM);
        }
    }

    fn show_toast(&mut self, ui: &mut Ui) {
        let Some((s, at)) = &self.toast else { return };
        let left = Duration::from_secs(6).saturating_sub(at.elapsed());
        if left.is_zero() {
            self.toast = None;
            return;
        }
        ui.ctx().request_repaint_after(left);
        egui::Area::new(egui::Id::unique("toast")).order(egui::Order::Tooltip).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -20.0)).interactable(false).show(ui.ctx(), |ui| {
            egui::Frame::new().fill(TEXT).corner_radius(3).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
                ui.set_max_width(460.0);
                say(ui, s.as_str(), medium(15.0), INK);
            });
        });
    }

    /// Asks the apps, after the user has confirmed.
    pub fn ask(&mut self, s: &Snapshot, keys: &[String]) {
        let apps = keys
            .iter()
            .filter_map(|k| s.family(k))
            .map(|f| AskedApp { key: f.key.clone(), name: f.name.clone(), path: f.path.clone(), answer: self.hands.ask_to_close(f), gone: false, held: (f.ram, if s.own_vram().is_some() { f.vram } else { 0 }) })
            .collect();
        self.asked = Some(Asked { at: Instant::now(), before: free(s), gained: (0, 0), apps });
    }

    /// Measures what closing gave, for as long as it takes the apps to go.
    /// True when an app has just gone.
    fn follow_up(&mut self, s: &Snapshot) -> bool {
        self.out.retain(|k| s.family(k).is_some());
        let Some(a) = &mut self.asked else { return false };
        let mut news = false;
        for x in &mut a.apps {
            let gone = s.family(&x.key).is_none();
            news |= gone != x.gone;
            x.gone = gone;
        }
        if news || a.at.elapsed() < Duration::from_secs(8) {
            let now = free(s);
            a.gained = (now.0 as i64 - a.before.0 as i64, now.1 as i64 - a.before.1 as i64);
        }
        news
    }
}

/// Left margin and width of the content. The header follows the same edges.
fn column(all: f32) -> (f32, f32) {
    let side = if all > 700.0 { 32.0 } else { 16.0 };
    let w = (all - side * 2.0).min(1240.0);
    (((all - w) / 2.0).max(side), w)
}

/// Free RAM and video memory.
fn free(s: &Snapshot) -> (u64, u64) {
    (s.mem.available, s.own_vram().map_or(0, |g| g.total.saturating_sub(g.used)))
}

/// "Chrome", "Chrome og Discord", "3 apper".
pub fn names(v: &[String]) -> String {
    match v {
        [a] => a.clone(),
        [a, b] => crate::tf!("{a} og {b}", "{a} and {b}"),
        v => crate::tf!("{} apper", "{} apps", v.len()),
    }
}

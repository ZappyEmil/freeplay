//! What takes the space on a disk, and what can safely be made again.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, channel};
use std::sync::Arc;

use egui::{Align2, Key, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

use super::kit::*;
use super::theme::*;
use super::{App, Sheet};
use crate::act::{Hands, Place};
use crate::fmt::{GB, MB, ago, count, dec, delta, gb};
use crate::i18n::t;
use crate::model::Snapshot;
use crate::scan::{self, Class, Hit, Progress, Reference, Route, Tree, days_since};
use crate::tf;
use crate::treemap::{R, layout};

pub struct Job {
    pub root: String,
    pub progress: Arc<Progress>,
    rx: Receiver<Result<Tree, String>>,
}

#[derive(Default)]
pub struct DiskState {
    /// The disk or folder being looked at, such as `C:\`.
    pub root: Option<String>,
    pub path: String,
    pub trees: BTreeMap<String, Arc<Tree>>,
    /// Folder sizes from the scan before, and when that was.
    pub before: HashMap<String, Reference>,
    pub job: Option<Job>,
    pub error: Option<String>,
    pub at: u32,
    pub open: Option<usize>,
    /// Folders moved to the Recycle Bin since the scan.
    pub moved: HashSet<String>,
    pub moving: Option<(String, Receiver<Result<(), String>>)>,
    more: bool,
}

impl DiskState {
    pub fn tree(&self) -> Option<&Arc<Tree>> {
        self.root.as_ref().and_then(|r| self.trees.get(r))
    }
}

impl App {
    pub(super) fn poll_disk(&mut self) {
        if let Some(r) = self.disk.job.as_ref().and_then(|j| j.rx.try_recv().ok()) {
            let root = self.disk.job.take().unwrap().root;
            match r {
                Ok(tree) => {
                    if !tree.stopped {
                        if let Some(old) = self.files.reference(&tree.root) {
                            self.disk.before.insert(root.clone(), old);
                        }
                        let _ = self.files.save_reference(&tree.root, &scan::reference(&tree));
                    }
                    self.disk.trees.insert(root.clone(), Arc::new(tree));
                    self.disk.root = Some(root);
                    (self.disk.at, self.disk.open, self.disk.more) = (0, None, false);
                    self.disk.moved.clear();
                }
                Err(e) => self.disk.error = Some(e),
            }
        }
        if let Some(r) = self.disk.moving.as_ref().and_then(|m| m.1.try_recv().ok()) {
            let path = self.disk.moving.take().unwrap().0;
            match r {
                Ok(()) => {
                    self.disk.moved.insert(path);
                    self.disk.open = None;
                    self.say(t("Flyttet til papirkurven. Plassen blir ledig når du tømmer den.", "Moved to the Recycle Bin. The space is freed when you empty it."));
                }
                Err(e) => self.say(e),
            }
        }
    }

    /// Shows the made-up disk at once. For tests and pictures.
    pub fn scan_demo(&mut self) {
        self.disk.root = Some("C:\\".into());
        self.disk.trees.insert("C:\\".into(), Arc::new(crate::demo::tree('C')));
    }

    pub fn scan(&mut self, root: &str, s: &Snapshot, ctx: &egui::Context) {
        if self.disk.job.is_some() {
            return;
        }
        self.disk.error = None;
        let (tx, rx) = channel();
        let progress = Arc::new(Progress::default());
        self.disk.job = Some(Job { root: root.into(), progress: progress.clone(), rx });
        if let (Hands::Pretend(..), Some(c)) = (&self.hands, root.strip_suffix(":\\").and_then(|r| r.chars().next())) {
            let _ = tx.send(Ok(crate::demo::tree(c)));
            return;
        }
        let gpu = s.gpu.as_ref().map_or(String::new(), |g| g.name.clone());
        let gentle = self.live.lock().unwrap().rec.is_some();
        let (p, ctx) = (PathBuf::from(root), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(scan::scan(&p, &progress, &gpu, gentle));
            ctx.request_repaint();
        });
    }

    pub fn recycle(&mut self, i: usize, ctx: &egui::Context) {
        let Some(h) = self.disk.tree().and_then(|t| t.hits.get(i)).cloned() else { return };
        let (tx, rx) = channel();
        self.disk.moving = Some((h.path.clone(), rx));
        let (hands, ctx) = (self.hands.clone(), ctx.clone());
        let work = move || {
            let r = match &hands {
                // The demo's folders do not exist, so there is nothing to check.
                Hands::Pretend(log, _) if !std::path::Path::new(&h.path).exists() => {
                    log.lock().unwrap().push(format!("recycle {}", h.path));
                    Ok(())
                }
                _ => hands.recycle(&h.path, h.bytes),
            };
            let _ = tx.send(r);
            ctx.request_repaint();
        };
        std::thread::spawn(work);
    }

    pub(super) fn disk_view(&mut self, ui: &mut Ui, s: &Snapshot) {
        say(ui, t("Hvor plassen er blitt av", "Where the space went"), bold(30.0), TEXT);
        ui.add_space(6.0);
        if self.disk.root.is_none() {
            self.disk.root = s.volumes.first().map(|v| format!("{}:\\", v.letter));
        }
        for v in &s.volumes {
            self.volume(ui, v, ui.available_width());
        }
        self.scan_bar(ui, s);
        if let Some(t) = self.disk.tree().cloned() {
            self.tree_view(ui, &t);
        }
        self.games_on_disk(ui);
    }

    fn volume(&mut self, ui: &mut Ui, v: &crate::sys::Volume, w: f32) {
        let root = format!("{}:\\", v.letter);
        let on = self.disk.root.as_ref() == Some(&root);
        let (r, resp) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
        let label = if v.label.is_empty() { format!("{}:", v.letter) } else { format!("{}:  {}", v.letter, v.label) };
        resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, tf!("{label}, {} ledig av {}", "{label}, {} free of {}", gb(v.free), gb(v.total))));
        if on || resp.hovered() {
            ui.painter().rect_filled(r, 2, if on { PANEL } else { BASE.lerp_to_gamma(PANEL, 0.5) });
        }
        if on {
            ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0, TEXT);
        }
        let lw = (w * 0.26).clamp(96.0, 190.0);
        fit_text(ui, pos2(r.left() + 16.0, r.center().y), lw - 22.0, &label, if on { bold(15.0) } else { medium(15.0) }, TEXT);
        let free = tf!("{} ledig", "{} free", gb(v.free));
        let rw = 118.0;
        let x0 = r.left() + lw;
        let x1 = r.right() - rw;
        let used = v.total.saturating_sub(v.free) as f64 / v.total.max(1) as f64;
        let low = v.free < (20.0 * GB) as u64 && used > 0.88;
        let bar = Rect::from_min_max(pos2(x0, r.center().y - 8.0), pos2(x1, r.center().y + 8.0));
        ui.painter().rect_filled(bar, 0, if on { BASE } else { PANEL });
        ui.painter().rect_filled(Rect::from_min_max(bar.min, pos2(x0 + bar.width() * used as f32, bar.bottom())), 1, BLOCK);
        for x in [bar.left() - 1.0, bar.right()] {
            ui.painter().vline(x, (bar.top() - 4.0)..=(bar.bottom() + 4.0), Stroke::new(2.0, TEXT));
        }
        text(ui, pos2(r.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, &free, medium(15.0), if low { SHORT } else { TEXT });
        if resp.has_focus() {
            ui.painter().rect_stroke(r, 2, Stroke::new(1.5, TEXT), StrokeKind::Inside);
        }
        if resp.clicked() {
            self.disk.root = Some(root);
            (self.disk.at, self.disk.open) = (0, None);
        }
    }

    fn scan_bar(&mut self, ui: &mut Ui, s: &Snapshot) {
        ui.add_space(10.0);
        if let Some(j) = &self.disk.job {
            let (f, b) = (j.progress.files.load(Relaxed), j.progress.bytes.load(Relaxed));
            ui.horizontal_wrapped(|ui| {
                say(ui, tf!("Leser mappelistene på {} …", "Reading the folder lists on {} …", j.root), medium(15.0), TEXT);
                note(ui, tf!("{} filer, {}", "{} files, {}", count(f), gb(b)));
                if button(ui, t("Stopp", "Stop"), Look::Plain).clicked() {
                    j.progress.stop.store(true, Relaxed);
                }
            });
            ui.request_repaint_after(std::time::Duration::from_millis(120));
            return;
        }
        let root = self.disk.root.clone().unwrap_or_default();
        let have = self.disk.tree().is_some();
        let mut go = None;
        ui.horizontal_wrapped(|ui| {
            let l = if have { tf!("Les {root} på nytt", "Read {root} again") } else { tf!("Finn plasstyvene på {root}", "Find what fills {root}") };
            if button(ui, &l, if have { Look::Plain } else { Look::Main }).clicked() {
                go = Some(root.clone());
            }
            let e = egui::TextEdit::singleline(&mut self.disk.path)
                .hint_text(t("eller skriv en mappe", "or type a folder"))
                .desired_width(220.0)
                .margin(egui::Margin::symmetric(10, 8));
            let r = ui.add(e);
            if !self.disk.path.trim().is_empty() {
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if button(ui, t("Les mappen", "Read the folder"), Look::Plain).clicked() || enter {
                    go = Some(self.disk.path.trim().trim_matches('"').to_string());
                }
            }
        });
        if !have {
            note(ui, t("Leser bare navn og størrelser, aldri innhold. Tar vanligvis noen sekunder.", "Reads names and sizes only, never contents. Usually takes a few seconds."));
        }
        if let Some(e) = &self.disk.error {
            say(ui, e.clone(), medium(15.0), SHORT);
        }
        if let Some(p) = go {
            self.scan(&p, s, ui.ctx());
        }
    }

    fn tree_view(&mut self, ui: &mut Ui, tree: &Arc<Tree>) {
        ui.add_space(16.0);
        let wide = ui.available_width() >= 940.0;
        if wide {
            let w = ui.available_width();
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.vertical(|ui| {
                    ui.set_width(w * 0.54 - 20.0);
                    self.map(ui, tree, 470.0);
                });
                ui.add_space(40.0);
                ui.vertical(|ui| {
                    ui.set_width(w * 0.46 - 20.0);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    self.findings(ui, tree);
                });
            });
        } else {
            self.findings(ui, tree);
            ui.add_space(16.0);
            self.map(ui, tree, 320.0);
        }
    }

    fn map(&mut self, ui: &mut Ui, tree: &Arc<Tree>, h: f32) {
        heading(ui, t("Kart", "Map"));
        if self.disk.at as usize >= tree.nodes.len() {
            self.disk.at = 0;
        }
        // Where we are, each step clickable.
        let mut trail = vec![];
        let mut i = self.disk.at;
        loop {
            trail.push(i);
            if i == 0 {
                break;
            }
            i = tree.nodes[i as usize].parent;
        }
        trail.reverse();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let n = trail.len();
            for (k, i) in trail.iter().enumerate() {
                let node = &tree.nodes[*i as usize];
                let last = k + 1 == n;
                if last {
                    say(ui, format!("{}  {}", node.name, gb(node.bytes)), medium(15.0), TEXT);
                } else if button(ui, &node.name, Look::Quiet).clicked() {
                    self.disk.at = *i;
                }
            }
        });
        let (all, r) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
        let node = &tree.nodes[self.disk.at as usize];
        name(&r, tf!("Kart over {}", "Map of {}", node.name));
        let mut m = Map { tree, moved: &self.disk.moved, over: r.hover_pos(), hint: None, target: None };
        m.folder(ui, self.disk.at, all, 0);
        let (hint, target) = (m.hint, m.target);
        if target.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if let Some(i) = target.filter(|_| r.clicked()) {
            self.disk.at = i;
        }
        if let Some(s) = hint {
            r.on_hover_text_at_pointer(s);
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            for (c, h, s) in [
                (BLOCK, false, t("Kan lages på nytt", "Can be made again")),
                (RAISED, false, t("Mapper", "Folders")),
                (PANEL, true, t("Trengs av Windows", "Needed by Windows")),
            ] {
                let w = width(ui, s, body(13.0));
                let (a, resp) = ui.allocate_exact_size(vec2(w + 18.0, 18.0), Sense::hover());
                name(&resp, s);
                let b = Rect::from_center_size(a.left_center() + vec2(5.5, 0.0), vec2(11.0, 11.0));
                ui.painter().rect_filled(b, 1, c);
                if h {
                    hatch(ui, b, 4.0, Stroke::new(1.0, DRAFT));
                }
                text(ui, a.left_center() + vec2(18.0, 0.0), Align2::LEFT_CENTER, s, body(13.0), DIM);
            }
        });
        let p = tree.path(self.disk.at).to_string_lossy().to_string();
        if button(ui, t("Åpne i Utforsker", "Open in Explorer"), Look::Quiet).clicked() {
            self.open(Place::Folder(p));
        }
        self.scan_facts(ui, tree);
    }

    /// What the figures cover and what they do not.
    fn scan_facts(&self, ui: &mut Ui, tree: &Tree) {
        let mut v = vec![tf!("{} filer lest på {} s.", "{} files read in {} s.", count(tree.nodes[0].files), dec(tree.secs, 1))];
        if tree.stopped {
            v.push(t("Stoppet før alt var lest, så summene er for lave.", "Stopped before everything was read, so the sums are too low.").into());
        }
        if tree.denied > 0 {
            v.push(tf!("{} mapper krever administrator og er ikke med.", "{} folders need administrator rights and are left out.", count(tree.denied)));
        }
        if tree.hardlinks > 0 {
            v.push(tf!("{} filer har flere navn og er talt én gang.", "{} files have several names and are counted once.", count(tree.hardlinks)));
        }
        if tree.cloud > 0 {
            v.push(tf!("{} filer ligger bare i skyen.", "{} files are only in the cloud.", count(tree.cloud)));
        }
        // What Windows counts as used and the folder lists do not show.
        let used = self.live.lock().unwrap().snap.as_ref().and_then(|s| s.volumes.iter().find(|d| d.letter == tree.letter()).map(|d| d.total - d.free.min(d.total)));
        if let Some(gap) = used.filter(|_| tree.is_volume() && !tree.stopped).and_then(|u| u.checked_sub(tree.nodes[0].bytes)).filter(|g| *g > GB as u64) {
            v.push(tf!(
                "Windows regner {} mer som brukt. Det er som regel gjenopprettingspunkter, mapper uten tilgang og filsystemets egne data.",
                "Windows counts {} more as used. That is usually restore points, folders without access and the file system's own data.", gb(gap)
            ));
        }
        say(ui, v.join(" "), body(13.0), DIM);
    }

    fn findings(&mut self, ui: &mut Ui, tree: &Arc<Tree>) {
        let left = |h: &&Hit| !self.disk.moved.contains(&h.path);
        let sum: u64 = tree.hits.iter().filter(left).filter(|h| h.what.route() == Route::Recycle).map(|h| h.bytes).sum();
        heading(ui, if sum > 0 { tf!("{} kan lages på nytt", "{} can be made again", gb(sum)) } else { t("Ingenting opplagt å rydde", "Nothing obvious to clear").into() });
        note(ui, if sum > 0 {
            t("Byggefiler og pakkecache. Alt annet må du vurdere selv.", "Build files and package caches. The rest is for you to judge.")
        } else {
            t("Spillrom fant ingen byggefiler eller pakkecache over 50 MB.", "Spillrom found no build files or package caches over 50 MB.")
        });
        ui.add_space(4.0);
        // What can be made again first, then what needs a look. Windows' own last.
        let mut order: Vec<usize> = (0..tree.hits.len()).collect();
        order.sort_by_key(|i| match tree.hits[*i].what.class() {
            Class::Rebuild => 0,
            Class::Review => 1,
            Class::System => 2,
        });
        let n = order.len();
        if !self.disk.more {
            order.truncate(8);
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in order {
                self.finding(ui, i, &tree.hits[i]);
            }
        });
        if n > 8 {
            let l = if self.disk.more { t("Vis færre", "Show fewer").to_string() } else { tf!("Vis alle {n}", "Show all {n}") };
            if button(ui, &l, Look::Quiet).clicked() {
                self.disk.more = !self.disk.more;
            }
        }
        self.growth(ui, tree);
    }

    fn finding(&mut self, ui: &mut Ui, i: usize, h: &Hit) {
        let open = self.disk.open == Some(i);
        let gone = self.disk.moved.contains(&h.path);
        let w = ui.available_width();
        let (r, resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
        let title = h.title();
        if open || resp.hovered() {
            ui.painter().rect_filled(r, 2, PANEL);
        }
        if !open {
            ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
        }
        arrow(ui, pos2(r.left() + 9.0, r.center().y), open, DIM);
        let tag = Rect::from_center_size(pos2(r.left() + 29.0, r.center().y), vec2(11.0, 11.0));
        match h.what.class() {
            Class::Rebuild => drop(ui.painter().rect_filled(tag, 1, BLOCK)),
            Class::Review => drop(ui.painter().rect_stroke(tag, 1, Stroke::new(1.5, DRAFT), StrokeKind::Inside)),
            Class::System => hatch(ui, tag, 4.0, Stroke::new(1.0, DRAFT)),
        }
        let ink = if gone { DIM } else { TEXT };
        fit_text(ui, pos2(r.left() + 44.0, r.center().y - 8.5), w - 140.0, &title, medium(15.0), ink);
        let sub = if gone {
            t("I papirkurven", "In the Recycle Bin").to_string()
        } else {
            let class = match h.what.class() {
                Class::Rebuild => t("Kan lages på nytt", "Can be made again"),
                Class::Review => t("Se selv", "Take a look"),
                Class::System => t("La være", "Leave it"),
            };
            match days_since(h.newest) {
                Some(d) => tf!("{class}, endret {}", "{class}, changed {}", ago(d)),
                None => class.into(),
            }
        };
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, open, format!("{title}, {}, {sub}", gb(h.bytes))));
        fit_text(ui, pos2(r.left() + 44.0, r.center().y + 9.5), w - 140.0, &sub, body(13.0), DIM);
        text(ui, pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, &gb(h.bytes), medium(15.0), ink);
        if resp.has_focus() {
            ui.painter().rect_stroke(r, 2, Stroke::new(1.5, TEXT), StrokeKind::Inside);
        }
        if resp.clicked() {
            self.disk.open = if open { None } else { Some(i) };
            if let Some(n) = h.node.filter(|_| !open) {
                self.disk.at = self.disk.tree().map_or(0, |t| t.nodes[n as usize].parent);
            }
        }
        if !open {
            return;
        }
        egui::Frame::new().fill(PANEL).inner_margin(egui::Margin { left: 44, right: 14, top: 0, bottom: 14 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(18.0, 6.0);
            say(ui, h.path.clone(), body(13.0), DIM);
            say(ui, h.what.note(), body(15.0), TEXT);
            if !h.what.undo().is_empty() {
                note(ui, tf!("Få det tilbake: {}", "Get it back: {}", h.what.undo()));
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let busy = self.disk.moving.as_ref().is_some_and(|m| m.0 == h.path);
                match h.what.route() {
                    _ if gone => {
                        if button(ui, t("Åpne papirkurven", "Open the Recycle Bin"), Look::Plain).clicked() {
                            self.open(Place::RecycleBin);
                        }
                    }
                    Route::Recycle if busy => {
                        note(ui, t("Flytter …", "Moving …"));
                    }
                    Route::Recycle => {
                        if button(ui, t("Flytt til papirkurven …", "Move to the Recycle Bin …"), Look::Plain).clicked() {
                            self.sheet = Some(Sheet::Recycle(i));
                        }
                    }
                    Route::Settings => {
                        if button(ui, t("Åpne Lagring i Windows", "Open Storage in Windows"), Look::Plain).clicked() {
                            self.open(Place::TempFiles);
                        }
                    }
                    Route::Bin => {
                        if button(ui, t("Åpne papirkurven", "Open the Recycle Bin"), Look::Plain).clicked() {
                            self.open(Place::RecycleBin);
                        }
                    }
                    Route::Command(c) => {
                        note(ui, t("Kjør selv:", "Run it yourself:"));
                        say(ui, c, medium(15.0), TEXT);
                        if button(ui, t("Kopier", "Copy"), Look::Plain).clicked() {
                            ui.ctx().copy_text(c.into());
                            self.say(t("Kopiert.", "Copied."));
                        }
                    }
                    Route::Folder | Route::None => {}
                }
                if !gone && h.what.class() != Class::System {
                    let dir = if h.node.is_some() { h.path.clone() } else { h.path.rsplit_once('\\').map_or(String::new(), |x| format!("{}\\", x.0)) };
                    if button(ui, t("Åpne mappen", "Open folder"), Look::Quiet).clicked() {
                        self.open(Place::Folder(dir));
                    }
                }
            });
        });
    }

    /// Folders that have grown since the scan before this one.
    fn growth(&mut self, ui: &mut Ui, tree: &Arc<Tree>) {
        let Some(old) = self.disk.root.as_ref().and_then(|r| self.disk.before.get(r)) else { return };
        let mut v: Vec<(i64, u32)> = vec![];
        for (i, n) in tree.nodes.iter().enumerate().skip(1) {
            let now = n.bytes as i64;
            let was = old.get(&tree.path(i as u32).to_string_lossy().to_lowercase()).copied().map_or(0, |b| b as i64);
            if now - was > 200 * MB as i64 {
                v.push((now - was, i as u32));
            }
        }
        // Only the innermost folder that explains the growth.
        let list: Vec<(i64, u32)> = v
            .iter()
            .filter(|(d, i)| !v.iter().any(|(d2, j)| *d2 * 10 >= *d * 8 && tree.nodes[*j as usize].parent == *i))
            .copied()
            .collect();
        let mut list = list;
        list.sort_by_key(|x| std::cmp::Reverse(x.0));
        if list.is_empty() {
            return;
        }
        ui.add_space(14.0);
        heading(ui, t("Vokst siden sist", "Grown since last time"));
        for (d, i) in list.into_iter().take(5) {
            let p = tree.path(i).to_string_lossy().to_string();
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{p}, {}", delta(d))));
            fit_text(ui, r.left_center(), r.width() - 100.0, &p, body(14.0), if resp.hovered() { TEXT } else { DIM });
            text(ui, r.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, &delta(d), medium(15.0), TEXT);
            if resp.clicked() {
                self.disk.at = i;
            }
        }
    }

    fn games_on_disk(&mut self, ui: &mut Ui) {
        let mut v: Vec<_> = self.games.iter().filter(|g| g.bytes > 0).cloned().collect();
        if v.is_empty() {
            return;
        }
        v.sort_by_key(|g| std::cmp::Reverse(g.bytes));
        let now = crate::fmt::unix_now();
        ui.add_space(24.0);
        heading(ui, t("Spillene dine etter størrelse", "Your games by size"));
        note(ui, t("Hul søyle: ikke spilt på et halvt år. Avinstaller i butikken spillet kom fra, ikke ved å slette mappen.", "Hollow bar: not played for half a year. Uninstall in the store the game came from, not by deleting the folder."));
        ui.add_space(4.0);
        let max = v[0].bytes.max(1);
        let w = ui.available_width();
        for g in v.iter().take(12) {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
            let days = g.played.map(|p| now.saturating_sub(p) / 86_400);
            let played = days.map_or(t("ikke spilt", "not played").to_string(), ago);
            name(&resp, format!("{}, {}, {played}", g.name, gb(g.bytes)));
            let exe = g.exe.as_ref().map(|e| e.to_string_lossy().to_string());
            self.icons.draw(ui, pos2(r.left() + 13.0, r.center().y), exe.as_deref(), &g.name);
            let lw = (w * 0.30).clamp(110.0, 280.0);
            fit_text(ui, pos2(r.left() + 36.0, r.center().y), lw - 42.0, &g.name, medium(15.0), TEXT);
            let rw = 236.0;
            let bar = Rect::from_min_max(pos2(r.left() + lw, r.center().y - 6.0), pos2(r.right() - rw, r.center().y + 6.0));
            if bar.width() > 20.0 {
                // Long unused games are drawn hollow: they are the ones to look at.
                let b = Rect::from_min_size(bar.min, vec2(bar.width() * (g.bytes as f64 / max as f64) as f32, 12.0));
                if days.is_none_or(|d| d > 180) {
                    ui.painter().rect_stroke(b, 1, Stroke::new(1.5, BLOCK), StrokeKind::Inside);
                } else {
                    ui.painter().rect_filled(b, 1, BLOCK);
                }
            }
            text(ui, pos2(r.right() - rw + 82.0, r.center().y), Align2::RIGHT_CENTER, &gb(g.bytes), medium(15.0), TEXT);
            text(ui, pos2(r.right() - 4.0, r.center().y), Align2::RIGHT_CENTER, &played, body(14.0), DIM);
        }
    }
}

/// Folders inside folders, down to what is large enough to read.
struct Map<'a> {
    tree: &'a Tree,
    moved: &'a HashSet<String>,
    over: Option<egui::Pos2>,
    hint: Option<String>,
    /// Folder to step into on a click.
    target: Option<u32>,
}

enum Tile<'a> {
    Dir(u32),
    File(&'a str),
    Rest,
}

impl Map<'_> {
    fn folder(&mut self, ui: &Ui, at: u32, all: Rect, depth: usize) {
        let node = &self.tree.nodes[at as usize];
        let mut v: Vec<(u64, Tile)> = node.children.iter().map(|c| (self.tree.nodes[*c as usize].bytes, Tile::Dir(*c))).collect();
        v.extend(node.big.iter().map(|b| (b.1, Tile::File(&b.0))));
        v.sort_by_key(|x| std::cmp::Reverse(x.0));
        // One tile for everything too small to draw.
        let min = (node.bytes as f64 * 90.0 / (all.area() as f64).max(1.0)) as u64;
        v.retain(|x| x.0 > min);
        v.truncate(80);
        let rest = node.bytes.saturating_sub(v.iter().map(|x| x.0).sum());
        if rest > 0 {
            let i = v.iter().position(|x| x.0 < rest).unwrap_or(v.len());
            v.insert(i, (rest, Tile::Rest));
        }
        let rects = layout(&v.iter().map(|x| x.0 as f64).collect::<Vec<_>>(), R { x: all.left(), y: all.top(), w: all.width(), h: all.height() });
        for ((bytes, tile), b) in v.iter().zip(rects) {
            let cell = Rect::from_min_size(pos2(b.x, b.y), vec2(b.w, b.h));
            if cell.width() > 2.0 && cell.height() > 2.0 {
                self.tile(ui, *bytes, tile, cell, depth);
            }
        }
    }

    fn tile(&mut self, ui: &Ui, bytes: u64, tile: &Tile, cell: Rect, depth: usize) {
        let c = cell.shrink(1.0);
        let hot = self.over.is_some_and(|p| cell.contains(p));
        let (label, class, node) = match tile {
            Tile::Dir(i) => {
                let n = &self.tree.nodes[*i as usize];
                (n.name.as_str(), n.hit.map(|h| self.tree.hits[h as usize].what.class()), Some((*i, n)))
            }
            Tile::File(f) => (*f, None, None),
            Tile::Rest => (t("Mindre filer", "Smaller files"), None, None),
        };
        let gone = node.is_some_and(|(i, _)| !self.moved.is_empty() && self.moved.contains(&*self.tree.path(i).to_string_lossy()));
        let (fill, ink) = match class {
            _ if gone => (BASE, DIM),
            Some(Class::Rebuild) => (BLOCK, INK),
            Some(Class::System) => (PANEL, DIM),
            _ if node.is_none() => (PANEL, DIM),
            _ => (RAISED.lerp_to_gamma(HOVER, (depth as f32 * 0.4).min(1.0)), TEXT),
        };
        ui.painter().rect_filled(c, 1, if hot && ink == INK { egui::Color32::WHITE } else { fill });
        if class == Some(Class::System) || gone {
            hatch(ui, c, 8.0, Stroke::new(1.0, HOVER));
        }
        let room = c.width() > 46.0 && c.height() > 20.0;
        if room {
            let size = gb(bytes);
            let y = c.top() + 12.0;
            let end = fit_text(ui, pos2(c.left() + 7.0, y), c.width() - 12.0, label, medium(13.5), ink);
            let soft = if ink == INK { INK } else { DIM };
            if end + 10.0 + width(ui, &size, body(13.0)) < c.right() - 5.0 {
                text(ui, pos2(end + 8.0, y), Align2::LEFT_CENTER, &size, body(13.0), soft);
            } else if c.height() > 40.0 && !node.is_some_and(|n| self.opens(n.1, c, class, depth)) {
                fit_text(ui, pos2(c.left() + 7.0, y + 17.0), c.width() - 12.0, &size, body(13.0), soft);
            }
        }
        if hot {
            let mut s = format!("{label}\n{}", gb(bytes));
            if let Some((i, n)) = node {
                s += &tf!(", {} filer", ", {} files", count(n.files));
                if let Some(d) = days_since(n.newest) {
                    s += &tf!("\nSist endret {}", "\nLast changed {}", ago(d));
                }
                if !(n.children.is_empty() && n.big.is_empty()) {
                    self.target = Some(i);
                }
            }
            self.hint = Some(s);
        }
        if let Some((i, n)) = node
            && self.opens(n, c, class, depth)
        {
            self.folder(ui, i, Rect::from_min_max(c.min + vec2(3.0, 24.0), c.max - vec2(3.0, 3.0)), depth + 1);
        }
        if hot && node.is_some() && self.target == node.map(|n| n.0) {
            ui.painter().rect_stroke(c, 1, Stroke::new(1.5, TEXT), StrokeKind::Inside);
        }
    }

    /// A recognised folder is one thing. What is inside it does not matter.
    fn opens(&self, n: &crate::scan::Node, c: Rect, class: Option<Class>, depth: usize) -> bool {
        class.is_none() && depth < 4 && c.width() > 64.0 && c.height() > 54.0 && !(n.children.is_empty() && n.big.is_empty())
    }
}

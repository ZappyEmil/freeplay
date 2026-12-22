use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, channel};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, ScrollArea, Sense, Ui, WidgetInfo, Role, pos2, vec2};

use super::theme::*;
use super::views::{Dir, arrow};
use super::widgets::*;
use super::App;
use crate::fmt::{count, delta, gb};
use crate::model::{GB, Snapshot};
use crate::scan::{self, Class, Hit, Progress, Reference, Tree, days_since};
use crate::sys::Volume;
use crate::treemap::{self, R};

type Done = Result<Tree, String>;

#[derive(Default)]
pub struct DiskState {
    pub path: String,
    pub job: Option<(Arc<Progress>, Receiver<Done>, u64)>,
    pub trees: Vec<Arc<Tree>>,
    pub show: usize,
    pub at: u32,
    pub error: Option<String>,
    pub old: Option<Reference>,
}

fn class_color(c: Option<Class>) -> Color32 {
    match c {
        None => APPS,
        Some(Class::Rebuild) => REBUILD,
        Some(Class::Review) => REVIEW,
        Some(Class::System) => UNKNOWN,
    }
}

fn class_name(c: Class) -> &'static str {
    match c {
        Class::Rebuild => "Kan gjenskapes",
        Class::Review => "Se på selv",
        Class::System => "Windows",
    }
}

fn age(ft: i64) -> Option<String> {
    let d = days_since(ft)?;
    Some(match d {
        0 => "endret i dag".into(),
        1 => "endret i går".into(),
        d if d < 60 => format!("ikke endret på {d} dager"),
        d => format!("ikke endret på {} måneder", d / 30),
    })
}

impl DiskState {
    pub fn poll(&mut self) {
        let Some((_, rx, _)) = &self.job else { return };
        let Ok(done) = rx.try_recv() else { return };
        self.job = None;
        match done {
            Ok(t) => self.accept(t),
            Err(e) => self.error = Some(e),
        }
    }

    pub fn accept(&mut self, t: Tree) {
        self.trees.retain(|x| x.root != t.root);
        self.trees.push(Arc::new(t));
        self.show = self.trees.len() - 1;
        self.at = 0;
        self.old = None;
    }

    pub fn segments(&self, v: &Volume, plan: &crate::plan::Plan) -> Vec<Seg> {
        let used = v.total.saturating_sub(v.free);
        let Some(t) = self.trees.iter().find(|t| t.is_volume() && !t.stopped && t.letter() == v.letter) else {
            return vec![Seg::new(used, UNKNOWN, "I bruk, ikke skannet ennå", "Skann disken for å se hva som ligger her")];
        };
        let sum = |c: Class| t.hits.iter().filter(|h| h.class == c).map(|h| h.bytes).sum::<u64>();
        let (rebuild, review, system) = (sum(Class::Rebuild), sum(Class::Review), sum(Class::System));
        let seen = t.nodes[0].bytes.min(used);
        let known = rebuild + review + system;
        let inn = |c: Class| t.hits.iter().filter(|h| h.class == c && plan.has_path(&h.path)).map(|h| h.bytes).sum::<u64>();
        let (p_rebuild, p_review) = (inn(Class::Rebuild), inn(Class::Review));
        let out = |b: u64, c: Color32| Seg { planned: true, ..Seg::new(b, c, "I planen", "Frigis i planen") };
        vec![
            Seg::new(seen.saturating_sub(known), APPS, "Filer og programmer", "Alt som ikke er gjenkjent som noe spesielt"),
            Seg::new(system, UNKNOWN, "Windows", "Systemfiler som Windows trenger"),
            Seg { hatched: true, ..Seg::new(used - seen, UNKNOWN, "Ikke lesbart", "I bruk, men ikke synlig uten administratortilgang") },
            Seg::new(review - p_review, REVIEW, "Se på selv", "Funn som kan være verdt å gå gjennom"),
            Seg::new(rebuild - p_rebuild, REBUILD, "Kan gjenskapes", "Bygges eller lastes ned igjen ved behov"),
            out(p_review, REVIEW),
            out(p_rebuild, REBUILD),
        ]
    }
}

impl App {
    pub fn start_scan(&mut self, root: PathBuf, used: u64, gpu: String, ctx: &egui::Context) {
        let pr = Arc::new(Progress::default());
        let (tx, rx) = channel();
        let (p, ctx) = (pr.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(scan::scan(&root, &p, &gpu));
            ctx.request_repaint();
        });
        self.disk.error = None;
        self.disk.job = Some((pr, rx, used));
    }

    pub(super) fn disk_view(&mut self, ui: &mut Ui, s: &Snapshot) {
        let mut start: Option<(PathBuf, u64)> = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Disk").font(bold(26.0)));
            ui.add_space(12.0);
            ui.add_enabled_ui(self.disk.job.is_none(), |ui| {
                for v in s.volumes.iter().filter(|v| v.total > 2 * GB as u64) {
                    if ui.button(format!("Skann {}:", v.letter)).on_hover_text(format!("{} ledig av {}", gb(v.free), gb(v.total))).clicked() {
                        start = Some((PathBuf::from(format!("{}:\\", v.letter)), v.total - v.free));
                    }
                }
                let e = ui.add(egui::TextEdit::singleline(&mut self.disk.path).hint_text("eller en mappe, C:\\…").desired_width(220.0).margin(vec2(10.0, 7.0)));
                let enter = e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let ready = !self.disk.path.trim().is_empty();
                if (ui.add_enabled(ready, egui::Button::new("Skann mappen")).clicked() || enter) && ready {
                    start = Some((PathBuf::from(self.disk.path.trim().trim_matches('"')), 0));
                }
            });
        });
        if let Some((p, used)) = start {
            let gpu = s.gpu.as_ref().map_or(String::new(), |g| g.name.clone());
            self.start_scan(p, used, gpu, ui.ctx());
        }
        if let Some(e) = &self.disk.error {
            ui.label(RichText::new(e).color(BAD));
        }
        if let Some((p, _, used)) = &self.disk.job {
            ui.ctx().request_repaint_after(Duration::from_millis(120));
            let (f, b) = (p.files.load(Relaxed), p.bytes.load(Relaxed));
            ui.add_space(8.0);
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(format!("Leser mappelister. {} filer, {}", count(f), gb(b)));
                    if ui.button("Avbryt").clicked() {
                        p.stop.store(true, Relaxed);
                    }
                });
                if *used > 0 {
                    ui.add(egui::ProgressBar::new((b as f32 / *used as f32).min(0.99)).fill(APPS).desired_height(8.0));
                }
            });
            return;
        }
        let Some(tree) = self.disk.trees.get(self.disk.show).cloned() else {
            ui.add_space(12.0);
            card(ui, |ui| {
                title(ui, "Velg en disk å skanne");
                note(ui, "Spillrom leser bare navn og størrelser, aldri innholdet i filene. En hel systemdisk tar vanligvis under et halvt minutt.");
            });
            return;
        };
        if self.disk.trees.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                note(ui, "Viser");
                for i in 0..self.disk.trees.len() {
                    let n = self.disk.trees[i].root.display().to_string();
                    if ui.add(egui::Button::new(n).selected(i == self.disk.show)).clicked() {
                        self.disk.show = i;
                        self.disk.at = 0;
                        self.disk.old = None;
                    }
                }
            });
        }
        let rebuild: u64 = tree.hits.iter().filter(|h| h.class == Class::Rebuild).map(|h| h.bytes).sum();
        let mut line = format!("{} i {} {}. {} kan gjenskapes.", gb(tree.nodes[0].bytes), count(tree.nodes[0].files), if tree.nodes[0].files == 1 { "fil" } else { "filer" }, gb(rebuild));
        if tree.denied > 0 {
            line += &format!(" {} mapper kunne ikke leses uten administrator.", count(tree.denied));
        }
        if tree.stopped {
            line = format!("Avbrutt. Tallene er ufullstendige. {line}");
        }
        note(ui, line).on_hover_text(format!(
            "{} filnavn peker til samme fil som et annet navn, og er talt én gang.\n{} koblinger er ikke fulgt.\n{} filer eller mapper ligger bare i skyen.",
            count(tree.hardlinks), count(tree.links), count(tree.cloud)
        ));
        ui.add_space(6.0);

        let size = ui.available_size();
        if size.x >= 860.0 {
            let side = (size.x * 0.36).clamp(330.0, 460.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.allocate_ui_with_layout(vec2(size.x - side - 16.0, size.y), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    self.map(ui, &tree, size.y);
                });
                ui.allocate_ui_with_layout(vec2(side, size.y), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    self.hits(ui, &tree);
                });
            });
        } else {
            ScrollArea::vertical().id_salt("disk-smal").auto_shrink(false).show(ui, |ui| {
                self.map(ui, &tree, (size.y * 0.6).max(300.0));
                ui.add_space(12.0);
                self.hits(ui, &tree);
            });
        }
    }

    fn map(&mut self, ui: &mut Ui, t: &Tree, h: f32) {
        // Brødsmuler
        let mut chain = vec![self.disk.at];
        while let Some(&i) = chain.last().filter(|i| **i != 0) {
            chain.push(t.nodes[i as usize].parent);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (n, i) in chain.iter().rev().enumerate() {
                if n > 0 {
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 20.0), Sense::hover());
                    arrow(ui, r.center(), Dir::Right, DIM);
                }
                let last = n + 1 == chain.len();
                let name = RichText::new(&t.nodes[*i as usize].name).font(if last { bold(14.0) } else { body(14.0) });
                if ui.add(egui::Button::new(name).frame(false)).clicked() {
                    self.disk.at = *i;
                }
            }
            note(ui, format!("  {}", gb(t.nodes[self.disk.at as usize].bytes)));
        });
        let area_h = (h - 92.0).max(200.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), area_h), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Image, true, format!("Kart over {}", t.nodes[self.disk.at as usize].name)));
        let mut hot: Option<Tile> = None;
        draw(ui, t, self.disk.at, None, rect, 0, resp.hover_pos(), &mut hot);
        if let Some(tile) = hot {
            ui.painter().rect_stroke(tile.rect, 3, egui::Stroke::new(2.0, TEXT), egui::StrokeKind::Inside);
            if resp.clicked()
                && let Some(d) = tile.dir.filter(|d| !t.nodes[*d as usize].children.is_empty() || !t.nodes[*d as usize].big.is_empty())
            {
                self.disk.at = d;
            }
            resp.on_hover_text_at_pointer(tile.tip);
        }
        ui.add_space(2.0);
        legend(ui, &[(APPS, "Vanlige filer", false), (REBUILD, "Kan gjenskapes", false), (REVIEW, "Se på selv", false), (UNKNOWN, "Windows", false)]);
    }

    fn hits(&mut self, ui: &mut Ui, t: &Tree) {
        self.growth(ui, t);
        title(ui, "Funn");
        if t.hits.is_empty() {
            note(ui, "Ingen kjente cacher eller byggefiler over 50 MB her. Bruk kartet for å finne det som er stort.");
            return;
        }
        let mut go = None;
        ScrollArea::vertical().id_salt("funn").auto_shrink(false).show(ui, |ui| {
            for h in t.hits.iter().take(80) {
                egui::Frame::new().fill(PANEL).corner_radius(8).inner_margin(12).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let w = ui.available_width() - 78.0;
                        let (r, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
                        fit_text(ui, r.left_center(), w, &h.title, bold(14.0), TEXT);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(gb(h.bytes)).font(bold(14.0))));
                    });
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                        ui.painter().rect_filled(r, 3, class_color(Some(h.class)));
                        let a = age(h.newest).map_or(String::new(), |a| format!(", {a}"));
                        note(ui, format!("{}{a}", class_name(h.class))).on_hover_text(&h.path);
                    });
                    ui.add(egui::Label::new(RichText::new(h.note).font(body(13.0)).color(DIM)).wrap());
                    ui.horizontal(|ui| {
                        if h.class.plannable() {
                            let on = self.plan.has_path(&h.path);
                            if ui.add(egui::Button::new(if on { "I planen" } else { "Til plan" }).selected(on)).clicked() {
                                self.plan.toggle_hit(h, t.letter());
                            }
                        }
                        if let Some(n) = parent_of(t, h)
                            && ui.button("Vis i kartet").clicked()
                        {
                            go = Some(n);
                        }
                    });
                });
                ui.add_space(2.0);
            }
            if t.hits.len() > 80 {
                note(ui, format!("{} mindre funn er ikke vist.", t.hits.len() - 80));
            }
        });
        if let Some(n) = go {
            self.disk.at = n;
        }
    }

    /// Sammenligner med en referanse brukeren selv har lagret.
    fn growth(&mut self, ui: &mut Ui, t: &Tree) {
        let name: String = t.root.to_string_lossy().chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        let file = self.out_dir.join(format!("referanse-{name}.json"));
        if self.disk.old.is_none() {
            self.disk.old = Some(std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
        }
        if t.stopped {
            return;
        }
        let old = self.disk.old.clone().unwrap_or_default();
        if !old.is_empty() {
            title(ui, "Endret siden referansen");
            let ch = changes(&old, &scan::reference(t));
            if ch.is_empty() {
                note(ui, "Ingen mapper har endret seg mer enn 50 MB.");
            }
            for (p, d) in ch.iter().take(6) {
                ui.horizontal(|ui| {
                    let w = ui.available_width() - 84.0;
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
                    let short: String = if p.chars().count() > 44 { format!("…{}", p.chars().skip(p.chars().count() - 43).collect::<String>()) } else { p.clone() };
                    fit_text(ui, r.left_center(), w, &short, body(13.0), DIM);
                    resp.on_hover_text(p);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(delta(*d)).font(bold(13.0))));
                });
            }
        }
        if ui.button(if old.is_empty() { "Lagre som referanse" } else { "Oppdater referansen" })
            .on_hover_text("Lagrer mappestørrelsene ved siden av programmet, så neste skann viser hva som har vokst.")
            .clicked()
        {
            let r = scan::reference(t);
            let res = std::fs::create_dir_all(&self.out_dir)
                .and_then(|()| std::fs::write(&file, serde_json::to_vec(&r).unwrap_or_default()));
            match res {
                Ok(()) => {
                    self.disk.old = Some(r);
                    self.say("Referansen er lagret. Neste skann viser hva som har endret seg.");
                }
                Err(e) => self.say(format!("Kunne ikke lagre: {e}")),
            }
        }
        ui.add_space(10.0);
    }
}

/// Dypeste mapper som forklarer endringen, uten å gjenta forelderen.
pub fn changes(old: &Reference, new: &Reference) -> Vec<(String, i64)> {
    const MIN: u64 = 50 << 20;
    let mut d: Vec<(String, i64)> = old
        .keys()
        .chain(new.keys().filter(|k| !old.contains_key(*k)))
        .map(|k| (k.clone(), new.get(k).copied().unwrap_or(0) as i64 - old.get(k).copied().unwrap_or(0) as i64))
        .filter(|x| x.1.unsigned_abs() >= MIN)
        .collect();
    let all = d.clone();
    d.retain(|(p, v)| {
        let prefix = format!("{}\\", p.trim_end_matches('\\'));
        // Forelderen utgår når én undermappe står for det meste av endringen.
        !all.iter().any(|(q, w)| q.starts_with(&prefix) && w.signum() == v.signum() && w.unsigned_abs() * 10 >= v.unsigned_abs() * 8)
    });
    d.sort_by_key(|x| std::cmp::Reverse(x.1.unsigned_abs()));
    d
}

fn parent_of(t: &Tree, h: &Hit) -> Option<u32> {
    match h.node {
        Some(n) => Some(t.nodes[n as usize].parent),
        None => t.nodes.iter().position(|n| n.big.iter().any(|b| h.path.ends_with(&b.0) && b.1 == h.bytes)).map(|i| i as u32),
    }
}

struct Tile {
    rect: Rect,
    dir: Option<u32>,
    tip: String,
}

#[allow(clippy::too_many_arguments)]
fn draw(ui: &Ui, t: &Tree, i: u32, inherited: Option<Class>, area: Rect, depth: u8, ptr: Option<egui::Pos2>, hot: &mut Option<Tile>) {
    let n = &t.nodes[i as usize];
    // Undermapper, store filer og én samlepost for resten.
    let mut items: Vec<(f64, Option<u32>, &str)> = n
        .children
        .iter()
        .map(|c| (t.nodes[*c as usize].bytes as f64, Some(*c), t.nodes[*c as usize].name.as_str()))
        .chain(n.big.iter().map(|b| (b.1 as f64, None, b.0.as_str())))
        .collect();
    let rest = n.bytes as f64 - items.iter().map(|x| x.0).sum::<f64>();
    if rest > 0.0 {
        items.push((rest, None, "Små filer"));
    }
    items.sort_by(|a, b| b.0.total_cmp(&a.0));
    let vals: Vec<f64> = items.iter().map(|x| x.0).collect();
    let rects = treemap::layout(&vals, R { x: area.left(), y: area.top(), w: area.width(), h: area.height() });
    for ((bytes, dir, name), r) in items.into_iter().zip(rects) {
        if r.w < 4.0 || r.h < 4.0 {
            continue;
        }
        let rect = Rect::from_min_size(pos2(r.x, r.y), vec2(r.w - 2.0, r.h - 2.0));
        let class = inherited.or_else(|| match dir {
            Some(d) => t.nodes[d as usize].hit.map(|h| t.hits[h as usize].class),
            None => t.hits.iter().find(|h| h.node.is_none() && h.bytes == bytes as u64 && h.path.ends_with(name)).map(|h| h.class),
        });
        let c = class_color(class);
        let nested = depth < 4 && class != Some(Class::System) && dir.is_some_and(|d| !t.nodes[d as usize].children.is_empty() || t.nodes[d as usize].big.len() > 1);
        let split = nested && {
            // Dypere nivåer deles bare når flaten er stor nok til å leses.
            let k = depth as f32;
            rect.width() > 90.0 + 45.0 * k && rect.height() > 64.0 + 30.0 * k
        };
        if ptr.is_some_and(|p| rect.contains(p)) {
            let d = dir.map(|d| &t.nodes[d as usize]);
            let mut tip = format!("{name}\n{}", gb(bytes as u64));
            if let Some(d) = d {
                tip += &format!(" i {} filer", count(d.files));
                if let Some(a) = age(d.newest) {
                    tip += &format!(", {a}");
                }
            }
            if let Some(c) = class {
                tip += &format!("\n{}", class_name(c));
            }
            *hot = Some(Tile { rect, dir: dir.or((depth > 0).then_some(i)), tip });
        }
        let label = |col: Color32, y: f32| {
            fit_text(ui, pos2(rect.left() + 7.0, y), rect.width() - 14.0, &format!("{name}  {}", gb(bytes as u64)), body(12.5), col);
        };
        if split {
            ui.painter().rect_filled(rect, 4, c.lerp_to_gamma(BG, 0.72));
            label(TEXT, rect.top() + 11.0);
            let inner = Rect::from_min_max(rect.min + vec2(3.0, 22.0), rect.max - vec2(1.0, 1.0));
            draw(ui, t, dir.unwrap(), class, inner, depth + 1, ptr, hot);
        } else {
            // Små filer dempes litt, så mapper og store filer trer frem.
            let fill = if name == "Små filer" && dir.is_none() { c.lerp_to_gamma(BG, 0.45) } else { c.lerp_to_gamma(BG, 0.08) };
            ui.painter().rect_filled(rect, 3, fill);
            if rect.width() > 54.0 && rect.height() > 20.0 {
                label(if name == "Små filer" { TEXT } else { INK }, (rect.top() + 12.0).min(rect.center().y));
            }
        }
    }
}

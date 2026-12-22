//! Program icons, read on a thread of their own so a slow disk never holds up the window.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{Color32, Rect, TextureHandle, TextureOptions, Ui, pos2};

use super::kit::letter;

const SIDE: f32 = 24.0;

/// Path, size in pixels, and the picture if there was one.
type Got = (String, usize, Option<Vec<u8>>);

#[derive(Default)]
pub struct Icons {
    have: HashMap<String, Option<TextureHandle>>,
    ask: Option<Sender<(String, usize)>>,
    got: Option<Receiver<Got>>,
    px: usize,
}

impl Icons {
    pub fn start(&mut self, ctx: &egui::Context, real: bool) {
        if !real {
            return;
        }
        let (tx, rx) = channel::<(String, usize)>();
        let (tx2, rx2) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for (path, px) in rx {
                let icon = crate::sys::icons::read(&path, px);
                if tx2.send((path, px, icon)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        (self.ask, self.got) = (Some(tx), Some(rx2));
    }

    pub fn collect(&mut self, ctx: &egui::Context) {
        let px = (SIDE * ctx.pixels_per_point()).round() as usize;
        if px != self.px {
            self.px = px;
            self.have.clear();
        }
        let Some(rx) = &self.got else { return };
        for (path, n, data) in rx.try_iter().take(40) {
            if n != px {
                continue;
            }
            let tex = data.map(|d| ctx.load_texture(&path, egui::ColorImage::from_rgba_unmultiplied([n, n], &d), TextureOptions::LINEAR));
            self.have.insert(path, tex);
        }
    }

    pub fn draw(&mut self, ui: &Ui, center: egui::Pos2, path: Option<&str>, name: &str) {
        // On whole pixels, or a small icon turns to mush.
        let ppp = ui.ctx().pixels_per_point();
        let snap = |v: f32| (v * ppp).round() / ppp;
        let size = self.px.max(1) as f32 / ppp;
        let r = Rect::from_min_size(pos2(snap(center.x - size / 2.0), snap(center.y - size / 2.0)), egui::Vec2::splat(size));
        match path.map(|p| (p, self.have.get(p))) {
            Some((_, Some(Some(t)))) => {
                ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            Some((p, None)) => {
                if let Some(tx) = &self.ask {
                    self.have.insert(p.into(), None);
                    let _ = tx.send((p.into(), self.px));
                }
                letter(ui, r, name);
            }
            _ => letter(ui, r, name),
        }
    }
}

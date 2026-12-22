//! Økt: følger maskinen mens du spiller, og viser etterpå hva som skjedde.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::fmt::{clock, dec, gb};
use crate::model::Snapshot;

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub t: f64,
    pub cpu: f32,
    pub core: f32,
    pub gpu: f32,
    pub ram: u64,
    pub vram: u64,
    pub pages: f64,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub t: f64,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Track {
    pub name: String,
    pub first_ram: u64,
    pub last_ram: u64,
    pub peak_ram: u64,
    pub peak_vram: u64,
    pub front: u32,
    busy: u32,
    app: bool,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub start: Instant,
    pub running: bool,
    pub samples: Vec<Sample>,
    pub events: Vec<Event>,
    pub tracks: HashMap<String, Track>,
    active: HashSet<&'static str>,
}

/// Fire timer med ett punkt i sekundet.
const MAX: usize = 4 * 3600;

impl Session {
    pub fn new(at: Instant) -> Self {
        Self {
            start: at,
            running: true,
            samples: vec![],
            events: vec![],
            tracks: HashMap::new(),
            active: HashSet::new(),
        }
    }

    pub fn duration(&self) -> f64 {
        self.samples.last().map_or(0.0, |s| s.t)
    }

    pub fn push(&mut self, s: &Snapshot) {
        if !self.running {
            return;
        }
        if self.samples.len() >= MAX {
            self.running = false;
            return;
        }
        let t = s.at.saturating_duration_since(self.start).as_secs_f64();
        let first = self.samples.is_empty();
        self.samples.push(Sample {
            t,
            cpu: s.cpu,
            core: s.cores.iter().copied().fold(0.0, f32::max),
            gpu: s.gpu.as_ref().map_or(0.0, |g| g.load),
            ram: s.mem.total.saturating_sub(s.mem.available),
            vram: s.gpu.as_ref().map_or(0, |g| g.used),
            pages: s.mem.pages_in,
        });

        let one_core = 100.0 / s.cores.len().max(1) as f32;
        for f in &s.families {
            let front = s.foreground.as_deref() == Some(&f.key);
            let tr = self.tracks.entry(f.key.clone()).or_insert_with(|| Track {
                name: f.name.clone(),
                app: f.kind == crate::model::Kind::App,
                // En app som starter underveis har vokst fra null.
                first_ram: if first { f.ram } else { 0 },
                ..Default::default()
            });
            tr.last_ram = f.ram;
            tr.peak_ram = tr.peak_ram.max(f.ram);
            tr.peak_vram = tr.peak_vram.max(f.vram);
            tr.front += front as u32;
            let busy = !front && f.cpu > one_core && f.key != "spillrom.exe";
            tr.busy = if busy { tr.busy + 1 } else { 0 };
            if tr.busy == 3 {
                let cores = dec((f.cpu / one_core) as f64, 1);
                self.events.push(Event { t, text: format!("{} brukte {cores} kjerner i bakgrunnen", f.name) });
            }
        }
        for (key, tr) in &mut self.tracks {
            if tr.last_ram > 0 && s.family(key).is_none() {
                tr.last_ram = 0;
                tr.busy = 0;
            }
        }

        let vram_full = s.gpu.as_ref().is_some_and(|g| g.total > 0 && g.used as f64 > g.total as f64 * 0.95);
        let checks: [(&'static str, bool, String); 3] = [
            ("vram", vram_full, "Skjermminnet ble nesten fullt".into()),
            (
                "ram",
                s.mem.total > 0 && (s.mem.available as f64) < s.mem.total as f64 * 0.06,
                format!("Bare {} minne var ledig", gb(s.mem.available)),
            ),
            (
                "pages",
                s.mem.pages_in > 2000.0,
                format!("Windows hentet {} sider i sekundet fra disk", dec(s.mem.pages_in, 0)),
            ),
        ];
        for (id, on, text) in checks {
            if !on {
                self.active.remove(id);
            } else if self.active.insert(id) {
                self.events.push(Event { t, text });
            }
        }
    }

    /// Appen som var lengst i forgrunnen, bortsett fra Spillrom og Windows selv.
    pub fn main_app(&self) -> Option<(&String, &Track)> {
        self.tracks
            .iter()
            .filter(|(k, t)| t.app && t.front >= 5 && *k != "spillrom.exe")
            .max_by_key(|(k, t)| (t.front, std::cmp::Reverse(*k)))
    }

    /// Apper sortert etter hvor mye minnebruken har endret seg.
    pub fn growth(&self) -> Vec<(&Track, i64)> {
        let mut v: Vec<_> =
            self.tracks.values().map(|t| (t, t.last_ram as i64 - t.first_ram as i64)).collect();
        v.sort_by(|a, b| b.1.abs().cmp(&a.1.abs()).then_with(|| a.0.name.cmp(&b.0.name)));
        v
    }

    pub fn report(&self) -> String {
        let mut o = format!("Spillrom: øktrapport\nVarighet {}\n\n", clock(self.duration()));
        if let Some((_, t)) = self.main_app() {
            o += &format!("Mest i forgrunnen: {}. Topp {} RAM og {} VRAM.\n\n", t.name, gb(t.peak_ram), gb(t.peak_vram));
        }
        o += "Hendelser\n";
        if self.events.is_empty() {
            o += "  Ingen\n";
        }
        for e in &self.events {
            o += &format!("  {:>8}  {}\n", clock(e.t), e.text);
        }
        o += "\nEndring i RAM fra start til slutt\n";
        for (t, d) in self.growth().into_iter().take(12) {
            o += &format!("  {:>10}  {}\n", crate::fmt::delta(d), t.name);
        }
        o
    }
}

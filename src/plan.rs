//! Planen er en forhåndsvisning. Ingenting i dette programmet utfører den.

use crate::fmt::{clock, gb};
use crate::model::{Family, Snapshot};
use crate::scan::Hit;

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Close { key: String },
    Files { path: String, bytes: u64, volume: char },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub what: What,
    pub title: String,
    pub consequence: String,
    pub undo: String,
    pub how: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gain {
    pub ram: u64,
    pub commit: u64,
    pub vram: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub items: Vec<Item>,
}

impl Plan {
    pub fn has_app(&self, key: &str) -> bool {
        self.items.iter().any(|i| matches!(&i.what, What::Close { key: k } if k == key))
    }
    pub fn has_path(&self, path: &str) -> bool {
        self.items.iter().any(|i| matches!(&i.what, What::Files { path: p, .. } if p == path))
    }
    pub fn toggle_app(&mut self, f: &Family) {
        if self.has_app(&f.key) {
            self.items.retain(|i| !matches!(&i.what, What::Close { key } if *key == f.key));
        } else if f.closable() {
            self.items.push(Item {
                what: What::Close { key: f.key.clone() },
                title: format!("Lukk {}", f.name),
                consequence: if f.is_work() {
                    format!("Kan ha ulagret arbeid eller en aktiv økt. {} prosesser stopper.", f.procs.len())
                } else {
                    format!("{} prosesser stopper. Appen er borte til du åpner den igjen.", f.procs.len())
                },
                undo: "Start appen på nytt.".into(),
                how: "Lagre arbeidet, og avslutt fra appens egen meny eller ikonet ved klokken.".into(),
            });
        }
    }
    pub fn toggle_hit(&mut self, h: &Hit, volume: char) {
        if self.has_path(&h.path) {
            self.items.retain(|i| !matches!(&i.what, What::Files { path, .. } if *path == h.path));
        } else if h.class.plannable() {
            self.items.push(Item {
                what: What::Files { path: h.path.clone(), bytes: h.bytes, volume },
                title: format!("Frigjør {}", h.title),
                consequence: h.note.into(),
                undo: h.undo.into(),
                how: h.how.into(),
            });
        }
    }

    pub fn gain(&self, s: &Snapshot) -> Gain {
        let mut g = Gain::default();
        for i in &self.items {
            if let What::Close { key } = &i.what
                && let Some(f) = s.family(key)
            {
                g.ram += f.ram;
                g.commit += f.commit;
                g.vram += f.vram;
            }
        }
        g
    }
    pub fn disk(&self, letter: char) -> u64 {
        self.items
            .iter()
            .map(|i| match &i.what {
                What::Files { bytes, volume, .. } if *volume == letter => *bytes,
                _ => 0,
            })
            .sum()
    }

    pub fn text(&self, s: &Snapshot) -> String {
        let g = self.gain(s);
        let mut o = String::from(
            "Spillrom: plan (forhåndsvisning)\nIngenting er utført. Tallene er anslag fra øyeblikket planen ble laget.\n\n",
        );
        for (n, i) in self.items.iter().enumerate() {
            o += &format!("{}. {}\n", n + 1, i.title);
            match &i.what {
                What::Close { key } => match s.family(key) {
                    Some(f) => {
                        o += &format!("   Gevinst: ca. {} RAM, {} VRAM\n", gb(f.ram), gb(f.vram));
                    }
                    None => o += "   Appen kjører ikke lenger.\n",
                },
                What::Files { path, bytes, .. } => {
                    o += &format!("   Sted: {path}\n   Gevinst: ca. {}\n", gb(*bytes));
                }
            }
            o += &format!("   Følge: {}\n   Slik gjør du det: {}\n   Angre: {}\n\n", i.consequence, i.how, i.undo);
        }
        o += &format!("Samlet: ca. {} RAM og {} VRAM", gb(g.ram), gb(g.vram));
        for v in &s.volumes {
            let d = self.disk(v.letter);
            if d > 0 {
                o += &format!(", {} på {}:", gb(d), v.letter);
            }
        }
        o + "\n"
    }
}

/// Lagrer en rapport ved siden av programmet. Overskriver aldri en eksisterende fil.
pub fn save(dir: &std::path::Path, stem: &str, text: &str) -> std::io::Result<std::path::PathBuf> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    for n in 0..1000 {
        let extra = if n == 0 { String::new() } else { format!("-{n}") };
        let p = dir.join(format!("{stem}-{secs}{extra}.txt"));
        match std::fs::File::create_new(&p) {
            Ok(mut f) => return f.write_all(text.as_bytes()).map(|()| p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other(format!("fant ikke ledig filnavn etter {}", clock(secs as f64))))
}

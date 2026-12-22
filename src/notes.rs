//! Things worth knowing that are not about one particular game.

use std::collections::HashMap;
use std::time::Instant;

use crate::fmt::{GB, dec, gb, pct};
use crate::i18n::t;
use crate::model::Snapshot;
use crate::tf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    Startup,
    Disk(char),
    App,
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub title: String,
    pub text: String,
    pub go: Go,
    /// App the note is about.
    pub key: Option<String>,
}

/// Most useful first. Says nothing when there is nothing to say.
pub fn notes(s: &Snapshot, first: &HashMap<String, (Instant, u64)>, busy: &HashMap<String, u32>) -> Vec<Note> {
    let mut v = vec![];
    let limit = s.mem.commit_limit + s.mem.commit_room;
    if limit > 0 && s.mem.commit as f64 > limit as f64 * 0.9 {
        v.push(Note {
            title: t("Windows har snart lovet bort alt minnet", "Windows has nearly promised away all memory").into(),
            text: tf!("{} av {} er reservert. Går det fullt, krasjer programmer.", "{} of {} is reserved. When it runs out, programs crash.", gb(s.mem.commit), gb(limit)),
            go: Go::None,
            key: None,
        });
    }
    for d in s.volumes.iter().filter(|d| d.total > 0 && d.free < (20.0 * GB) as u64 && (d.free as f64) < d.total as f64 * 0.12) {
        v.push(Note {
            title: tf!("{}: har bare {} igjen", "{}: has only {} left", d.letter, gb(d.free)),
            text: t("Spill trenger plass til oppdateringer, og Windows trenger plass til sidefilen.", "Games need room for updates, and Windows needs room for the page file.").into(),
            go: Go::Disk(d.letter),
            key: None,
        });
    }
    let mut hogs: Vec<_> = s.families.iter().filter(|f| busy.get(&f.key).is_some_and(|n| *n >= 10)).collect();
    hogs.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
    if let Some(f) = hogs.first() {
        let cores = f.cpu * s.cores.len() as f32 / 100.0;
        v.push(Note {
            title: tf!("{} bruker {} kjerner i bakgrunnen", "{} uses {} cores in the background", f.name, dec(cores as f64, 1)),
            text: t("Det kan gi hakking i spill som er tunge for prosessoren.", "That can cause stutter in games that lean on the processor.").into(),
            go: Go::App,
            key: Some(f.key.clone()),
        });
    }
    let grown = |f: &&crate::model::Family| first.get(&f.key).map_or(0, |x| f.ram.saturating_sub(x.1));
    if let Some(f) = s.families.iter().filter(|f| f.closable()).max_by_key(grown).filter(|f| grown(f) > (0.8 * GB) as u64 && grown(f) * 2 > f.ram - grown(f)) {
        let mins = s.at.saturating_duration_since(first[&f.key].0).as_secs_f64();
        v.push(Note {
            title: tf!("{} har vokst {}", "{} has grown {}", f.name, gb(grown(&f))),
            text: tf!("På {}. Slutter den ikke å vokse, hjelper det å starte den på nytt.", "In {}. If it keeps growing, restarting it helps.", crate::fmt::span(mins)),
            go: Go::App,
            key: Some(f.key.clone()),
        });
    }
    let (apps, ram, vram) = s.startup_cost();
    if apps.len() >= 2 && ram + vram > (0.8 * GB) as u64 {
        let share = ram as f64 / s.mem.total.max(1) as f64;
        let v2 = if vram > 100 << 20 { tf!(" og {} skjermminne", " and {} of video memory", gb(vram)) } else { String::new() };
        v.push(Note {
            title: tf!("{} apper starter med Windows", "{} apps start with Windows", apps.len()),
            text: tf!("Akkurat nå holder de på {} RAM ({}){v2}. Slå av dem du ikke trenger hver dag.", "Right now they hold {} of RAM ({}){v2}. Turn off the ones you do not need every day.", gb(ram), pct(share)),
            go: Go::Startup,
            key: None,
        });
    }
    v
}

//! Follows the machine while a game runs, and says afterwards what set the pace.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::fit::Need;
use crate::fmt::{GB, dec, gb, pct, unix_now};
use crate::i18n::t;
use crate::model::{Kind, Snapshot};
use crate::tf;

/// What held the game back in one second.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Limit {
    Gpu,
    Cpu,
    Vram,
    Ram,
    /// Nothing we can measure was full.
    Open,
}

pub const LIMITS: [Limit; 5] = [Limit::Gpu, Limit::Cpu, Limit::Vram, Limit::Ram, Limit::Open];

impl Limit {
    pub fn name(self) -> &'static str {
        match self {
            Limit::Gpu => t("Skjermkort", "Graphics card"),
            Limit::Cpu => t("Prosessor", "Processor"),
            Limit::Vram => t("Skjermminne", "Video memory"),
            Limit::Ram => "RAM",
            Limit::Open => t("Kraft til overs", "Power to spare"),
        }
    }
}

/// The thresholds are deliberately high: better to say "nothing was full" than to blame wrongly.
pub fn limit(s: &Snapshot) -> Limit {
    let share = |a: u64, b: u64| if b == 0 { 0.0 } else { a as f64 / b as f64 };
    let free = share(s.mem.available, s.mem.total);
    if s.mem.total > 0 && (free < 0.04 || free < 0.12 && s.mem.pages_in > 1500.0) {
        return Limit::Ram;
    }
    if s.own_vram().is_some_and(|g| share(g.used, g.total) >= 0.97) {
        return Limit::Vram;
    }
    if s.gpu.as_ref().is_some_and(|g| g.load >= 92.0) {
        return Limit::Gpu;
    }
    if s.front_thread >= 88.0 || s.cpu >= 92.0 {
        return Limit::Cpu;
    }
    Limit::Open
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Sample {
    pub t: f32,
    pub gpu: f32,
    pub cpu: f32,
    pub thread: f32,
    /// In use on the whole machine.
    pub ram: u64,
    pub vram: u64,
    /// The game was the window in front.
    pub front: bool,
    pub limit: Limit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    /// An app used this many cores for a while.
    Busy { app: String, cores: f32 },
    VramFull,
    RamLow { free: u64 },
    Paging { pages: u64 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub t: f32,
    pub what: What,
}

impl Event {
    pub fn text(&self) -> String {
        match &self.what {
            What::Busy { app, cores } => tf!("{app} brukte {} kjerner i bakgrunnen", "{app} used {} cores in the background", dec(*cores as f64, 1)),
            What::VramFull => t("Skjermminnet ble fullt", "Video memory filled up").into(),
            What::RamLow { free } => tf!("Bare {} RAM var ledig", "Only {} RAM was free", gb(*free)),
            What::Paging { pages } => tf!("Windows hentet {} i sekundet fra disk til minnet", "Windows read {} a second from disk into memory", gb(pages * 4096)),
        }
    }
}

/// Another app that was running at the same time.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rival {
    pub key: String,
    pub name: String,
    /// Average, in cores.
    pub cores: f32,
    pub ram: u64,
    pub vram: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub version: u32,
    pub game: String,
    pub name: String,
    pub begun: u64,
    pub secs: f32,
    pub peak: Need,
    pub ram_total: u64,
    pub vram_total: u64,
    pub gpu: String,
    pub samples: Vec<Sample>,
    pub events: Vec<Event>,
    pub rivals: Vec<Rival>,
}

/// Shorter than this says little about a game.
pub const SHORT: f32 = 120.0;

#[derive(Clone, Debug)]
pub struct Verdict {
    pub limit: Option<Limit>,
    pub title: String,
    pub text: String,
    pub tips: Vec<String>,
}

impl Session {
    /// Share of the time in front spent at each limit.
    pub fn shares(&self) -> [(Limit, f32); 5] {
        let n = self.samples.iter().filter(|s| s.front).count().max(1) as f32;
        LIMITS.map(|l| (l, self.samples.iter().filter(|s| s.front && s.limit == l).count() as f32 / n))
    }

    pub fn verdict(&self) -> Verdict {
        let front = self.samples.iter().filter(|s| s.front).count();
        if front < 30 {
            return Verdict {
                limit: None,
                title: t("For kort til å si noe sikkert", "Too short to say anything certain").into(),
                text: t("Spillet må være fremst i minst et halvt minutt.", "The game has to be in front for at least half a minute.").into(),
                tips: vec![],
            };
        }
        let sh = self.shares();
        // Memory trouble costs far more per second than a busy card, so it is named first.
        let at = |l: Limit| sh.iter().find(|x| x.0 == l).unwrap().1;
        let l = if at(Limit::Ram) > 0.10 {
            Limit::Ram
        } else if at(Limit::Vram) > 0.15 {
            Limit::Vram
        } else {
            sh.iter().filter(|x| !matches!(x.0, Limit::Ram | Limit::Vram)).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0
        };
        let p = pct(at(l) as f64);
        let holders = |get: fn(&Rival) -> u64| -> Vec<&Rival> {
            let mut v: Vec<_> = self.rivals.iter().filter(|r| get(r) > (0.2 * GB) as u64).collect();
            v.sort_by_key(|r| std::cmp::Reverse(get(r)));
            v.truncate(3);
            v
        };
        let names = |v: &[&Rival], get: fn(&Rival) -> u64| v.iter().map(|r| format!("{} ({})", r.name, gb(get(r)))).collect::<Vec<_>>().join(", ");
        let mut tips: Vec<String> = vec![];
        let (title, text) = match l {
            Limit::Gpu => {
                tips.push(t("Lavere oppløsning, skygger eller oppskalering (FSR, DLSS, XeSS) gir mest.", "Lower resolution, shadows or upscaling (FSR, DLSS, XeSS) helps most.").into());
                tips.push(t("Å lukke andre apper gir lite her.", "Closing other apps does little here.").into());
                (
                    tf!("Skjermkortet satte farten {p} av tiden", "The graphics card set the pace {p} of the time"),
                    t("Kortet var fullt utnyttet. Det er normalt, og som regel det du vil ha.", "The card was fully used. That is normal, and usually what you want.").to_string(),
                )
            }
            Limit::Cpu => {
                tips.push(t("Synsavstand, folkemengder og fysikk belaster prosessoren. Oppløsning gjør det ikke.", "View distance, crowds and physics load the processor. Resolution does not.").into());
                let busy: Vec<String> = self.rivals.iter().filter(|r| r.cores >= 0.3).take(3).map(|r| r.name.clone()).collect();
                if !busy.is_empty() {
                    tips.push(tf!("Disse brukte også prosessoren: {}.", "These used the processor too: {}.", busy.join(", ")));
                }
                (
                    tf!("Prosessoren satte farten {p} av tiden", "The processor set the pace {p} of the time"),
                    t("Spillets travleste tråd var full mens skjermkortet hadde mer å gi.", "The game's busiest thread was full while the graphics card had more to give.").to_string(),
                )
            }
            Limit::Vram => {
                tips.push(t("Senk teksturkvaliteten ett hakk. Det er nesten alltid nok.", "Lower texture quality one step. That is nearly always enough.").into());
                let v = holders(|r| r.vram);
                if !v.is_empty() {
                    tips.push(tf!("Andre apper holdt på skjermminne: {}.", "Other apps held video memory: {}.", names(&v, |r| r.vram)));
                }
                (
                    tf!("Skjermminnet var fullt {p} av tiden", "Video memory was full {p} of the time"),
                    t("Da flyttes teksturer frem og tilbake til vanlig RAM, og det merkes som rykk.", "Textures then move back and forth to ordinary RAM, which feels like stutter.").to_string(),
                )
            }
            Limit::Ram => {
                let v = holders(|r| r.ram);
                if !v.is_empty() {
                    tips.push(tf!("Mest å hente: {}.", "Most to gain: {}.", names(&v, |r| r.ram)));
                }
                tips.push(t("Skjer det ofte også uten andre apper, er mer RAM det som hjelper.", "If it happens without other apps too, more RAM is what helps.").into());
                (
                    tf!("RAM var full {p} av tiden", "RAM was full {p} of the time"),
                    t("Windows måtte hente data fra disk mens du spilte. Det gir lange rykk.", "Windows had to read from disk while you played. That gives long stutters.").to_string(),
                )
            }
            Limit::Open => {
                tips.push(t("Vil du ha flere bilder i sekundet, se etter en bildegrense eller vertikal synk i spillet.", "If you want more frames, look for a frame limit or vertical sync in the game.").into());
                tips.push(t("Føles det likevel hakkete, kan årsaken være nettet, spillet selv eller disken.", "If it still stutters, the cause may be the network, the game itself or the disk.").into());
                (
                    tf!("Maskinen hadde kraft til overs {p} av tiden", "The machine had power to spare {p} of the time"),
                    t("Verken skjermkort, prosessor eller minne var fullt.", "Neither graphics card, processor nor memory was full.").to_string(),
                )
            }
        };
        Verdict { limit: Some(l), title, text, tips }
    }

    /// Keeps files small: at most `n` samples, each the middle second of its slice with the highest memory use.
    pub fn thin(&mut self, n: usize) {
        if self.samples.len() > n {
            let step = self.samples.len().div_ceil(n);
            let pick = |c: &[Sample]| {
                let mut o = c[c.len() / 2];
                o.ram = c.iter().map(|s| s.ram).max().unwrap_or(0);
                o.vram = c.iter().map(|s| s.vram).max().unwrap_or(0);
                o
            };
            self.samples = self.samples.chunks(step).map(pick).collect();
        }
    }
}

#[derive(Default)]
struct Track {
    name: String,
    cores: f64,
    ram: u64,
    vram: u64,
    busy: u32,
}

/// Collects one session. Knows nothing about how a game was found.
pub struct Recorder {
    session: Session,
    pub manual: bool,
    key: String,
    gone: u32,
    started: std::time::Instant,
    tracks: HashMap<String, Track>,
    active: [bool; 3],
}

/// Six hours at one sample a second.
const MAX: usize = 6 * 3600;

impl Recorder {
    /// `key` is the app family that is the game.
    pub fn new(game: String, name: String, key: String, manual: bool, s: &Snapshot) -> Self {
        Self {
            session: Session {
                version: 1,
                game,
                name,
                begun: unix_now(),
                secs: 0.0,
                peak: Need::default(),
                ram_total: s.mem.total,
                vram_total: s.own_vram().map_or(0, |g| g.total),
                gpu: s.gpu.as_ref().map_or(String::new(), |g| g.name.clone()),
                samples: vec![],
                events: vec![],
                rivals: vec![],
            },
            manual,
            key,
            gone: 0,
            started: s.at,
            tracks: HashMap::new(),
            active: [false; 3],
        }
    }

    pub fn recent(&self, n: usize) -> Vec<Sample> {
        self.session.samples[self.session.samples.len().saturating_sub(n)..].to_vec()
    }
    pub fn name(&self) -> &str {
        &self.session.name
    }
    pub fn game(&self) -> &str {
        &self.session.game
    }
    pub fn secs(&self) -> f32 {
        self.session.secs
    }
    pub fn peak(&self) -> Need {
        self.session.peak
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// False when the game has been closed for a while, or the session is as long as it gets.
    pub fn push(&mut self, s: &Snapshot) -> bool {
        let Some(game) = s.family(&self.key) else {
            self.gone += 1;
            return self.gone < 8;
        };
        self.gone = 0;
        let t = s.at.saturating_duration_since(self.started).as_secs_f32();
        let x = &mut self.session;
        x.secs = t;
        x.peak = x.peak.max(Need { ram: game.ram, commit: game.commit, vram: game.vram });
        let front = s.foreground.as_deref() == Some(&self.key);
        x.samples.push(Sample {
            t,
            gpu: s.gpu.as_ref().map_or(0.0, |g| g.load),
            cpu: s.cpu,
            thread: if front { s.front_thread } else { 0.0 },
            ram: s.mem.total.saturating_sub(s.mem.available),
            vram: s.own_vram().map_or(0, |g| g.used),
            front,
            limit: limit(s),
        });

        let one = 100.0 / s.cores.len().max(1) as f32;
        for f in s.families.iter().filter(|f| f.key != self.key && f.kind != Kind::System && f.key != "spillrom.exe") {
            let k = self.tracks.entry(f.key.clone()).or_insert_with(|| Track { name: f.name.clone(), ..Default::default() });
            let cores = f.cpu / one;
            k.cores += cores as f64;
            k.ram = k.ram.max(f.ram);
            k.vram = k.vram.max(f.vram);
            k.busy = if front && cores > 1.0 { k.busy + 1 } else { 0 };
            if k.busy == 4 && x.events.len() < 200 {
                x.events.push(Event { t, what: What::Busy { app: f.name.clone(), cores } });
            }
        }
        let now = [
            (s.own_vram().is_some_and(|g| g.used as f64 >= g.total as f64 * 0.97), What::VramFull),
            (s.mem.total > 0 && (s.mem.available as f64) < s.mem.total as f64 * 0.05, What::RamLow { free: s.mem.available }),
            (s.mem.pages_in > 4000.0, What::Paging { pages: s.mem.pages_in as u64 }),
        ];
        for (i, (on, what)) in now.into_iter().enumerate() {
            if on && !self.active[i] && x.events.len() < 200 {
                x.events.push(Event { t, what });
            }
            self.active[i] = on;
        }
        x.samples.len() < MAX
    }

    /// The session so far.
    pub fn session(&self) -> Session {
        let n = self.session.samples.len().max(1) as f64;
        let mut r: Vec<Rival> = self
            .tracks
            .iter()
            .map(|(key, k)| Rival { key: key.clone(), name: k.name.clone(), cores: (k.cores / n) as f32, ram: k.ram, vram: k.vram })
            .filter(|r| r.cores >= 0.05 || r.ram > 100 << 20 || r.vram > 100 << 20)
            .collect();
        r.sort_by(|a, b| b.cores.total_cmp(&a.cores).then_with(|| b.ram.cmp(&a.ram)));
        r.truncate(24);
        Session { rivals: r, ..self.session.clone() }
    }
}

/// What a game has needed on this machine, from the last few real sessions.
pub fn measured<'a>(all: impl IntoIterator<Item = &'a Session>, game: &str) -> Option<(Need, u64)> {
    let mut v: Vec<&Session> = all.into_iter().filter(|s| s.game == game && s.secs >= SHORT).collect();
    v.sort_by_key(|s| std::cmp::Reverse(s.begun));
    let last = v.first()?.begun;
    Some((v.iter().take(5).fold(Need::default(), |n, s| n.max(s.peak)), last))
}

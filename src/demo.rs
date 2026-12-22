//! A made-up PC. Used by `spillrom --demo`, the screenshots and the tests, so nobody's real apps
//! or folders end up in a picture. The games do not exist.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::fit::Need;
use crate::fmt::{GB, unix_now};
use crate::games::{Game, Store};
use crate::scan::{Tree, synthetic};
use crate::session::{Event, Limit, Rival, Sample, Session, What};
use crate::sys::{Gpu, Mem, Raw, RawProc, Volume};

pub const CARD: &str = "GeForce RTX 4060";
const G: u64 = 1 << 30;
const CORES: usize = 16;

/// Name, folder, session, RAM MB, committed MB, video memory MB, percent of one core, window, starts with Windows.
type P = (&'static str, &'static str, u32, u64, u64, u64, f32, bool, bool);

const PROCS: &[P] = &[
    ("chrome.exe", r"C:\Program Files\Google\Chrome\Application", 1, 2890, 4300, 610, 14.0, true, false),
    ("Discord.exe", r"C:\Users\kari\AppData\Local\Discord\app-1.0", 1, 540, 910, 290, 6.0, true, true),
    ("Spotify.exe", r"C:\Users\kari\AppData\Roaming\Spotify", 1, 330, 620, 140, 2.0, true, true),
    ("Code.exe", r"C:\Users\kari\AppData\Local\Programs\Microsoft VS Code", 1, 1240, 2300, 240, 3.0, true, false),
    ("steam.exe", r"C:\Program Files (x86)\Steam", 1, 410, 820, 210, 2.0, true, true),
    ("wallpaper64.exe", r"C:\Program Files (x86)\Steam\steamapps\common\wallpaper_engine", 1, 280, 520, 690, 9.0, false, true),
    ("iCUE.exe", r"C:\Program Files\Corsair\Corsair iCUE5 Software", 1, 390, 700, 60, 5.0, false, true),
    ("ms-teams.exe", r"C:\Program Files\WindowsApps\MSTeams_1", 1, 760, 1400, 180, 1.0, true, true),
    ("OneDrive.exe", r"C:\Program Files\Microsoft OneDrive", 1, 110, 240, 0, 0.4, false, true),
    ("explorer.exe", r"C:\Windows", 1, 210, 380, 110, 1.0, true, false),
    ("dwm.exe", r"C:\Windows\System32", 1, 95, 260, 420, 3.0, false, false),
    ("MsMpEng.exe", r"C:\ProgramData\Microsoft\Windows Defender\Platform", 0, 260, 480, 0, 2.0, false, false),
    ("svchost.exe", r"C:\Windows\System32", 0, 690, 1200, 0, 2.0, false, false),
    ("NVDisplay.Container.exe", r"C:\Windows\System32\DriverStore", 0, 90, 190, 20, 0.3, false, false),
    ("SteamService.exe", r"C:\Program Files (x86)\Common Files\Steam", 0, 20, 60, 0, 0.0, false, false),
];

/// Id, name, GB on disk, days since played, drive, what it uses while it runs.
type T = (&'static str, &'static str, u64, u64, char, [f64; 3]);
const GAMES: &[T] = &[
    ("steam:1", "Stjernefall", 84, 1, 'D', [7.1, 9.6, 5.4]),
    ("steam:2", "Nordlys Rally", 31, 3, 'D', [6.2, 8.8, 4.6]),
    ("epic:3", "Dypgang", 112, 16, 'D', [11.8, 15.4, 7.4]),
    ("steam:4", "Kvern & Krone", 3, 41, 'C', [2.1, 3.0, 1.4]),
    ("gog:5", "Siste ferge", 18, 210, 'C', [4.0, 5.5, 3.1]),
    ("steam:6", "Taigaen", 67, 380, 'D', [9.1, 12.2, 6.8]),
];

pub struct Demo {
    tick: u32,
    start: Instant,
    pub closed: Arc<Mutex<HashSet<String>>>,
    /// Id of the game that is running.
    pub playing: Option<String>,
    used: HashMap<&'static str, f64>,
}

impl Demo {
    pub fn new(closed: Arc<Mutex<HashSet<String>>>) -> Self {
        Self { tick: 0, start: Instant::now(), closed, playing: None, used: HashMap::new() }
    }

    /// Each call is one second later than the last, whatever the clock says.
    pub fn read(&mut self) -> Raw {
        self.tick += 1;
        let wave = |i: usize| ((self.tick as f32 * 0.7 + i as f32 * 1.9).sin() * 0.5 + 0.5) as f64;
        let closed = self.closed.lock().unwrap().clone();
        let mut procs = vec![];
        let mut windowed = HashSet::new();
        for (i, p) in PROCS.iter().enumerate() {
            if closed.contains(&p.0.to_lowercase()) {
                continue;
            }
            let pid = 100 + i as u32;
            if p.7 {
                windowed.insert(pid);
            }
            let used = self.used.entry(p.0).or_default();
            *used += p.6 as f64 / 100.0 * (0.6 + 0.8 * wave(i));
            let more = (wave(i) * 12.0) as u64;
            procs.push(RawProc {
                pid,
                ppid: 1,
                name: p.0.into(),
                path: Some(format!(r"{}\{}", p.1, p.0)),
                title: None,
                created: 1,
                session: p.2,
                cpu_time: (*used * 1e7) as i64,
                private_ws: (p.3 + more) << 20,
                commit: (p.4 + more) << 20,
                io_bytes: 0,
                vram: p.5 << 20,
                gpu: if p.5 > 400 { 2.0 } else { 0.0 },
            });
        }
        let mut foreground = 100;
        let game = self.playing.as_ref().and_then(|id| GAMES.iter().find(|g| g.0 == id));
        if let Some(g) = game {
            let used = self.used.entry(g.0).or_default();
            *used += 4.1;
            foreground = 900;
            windowed.insert(900);
            let ramp = (self.tick as f64 / 6.0).min(1.0);
            procs.push(RawProc {
                pid: 900,
                ppid: 1,
                name: exe_name(g.1),
                path: Some(format!(r"{}\{}", dir(g).display(), exe_name(g.1))),
                title: Some(g.1.into()),
                created: 2,
                session: 1,
                cpu_time: (*used * 1e7) as i64,
                private_ws: ((g.5[0] * ramp + wave(3) * 0.1) * GB) as u64,
                commit: (g.5[1] * ramp * GB) as u64,
                io_bytes: 0,
                vram: (g.5[2] * ramp * GB) as u64,
                gpu: 90.0,
            });
        }
        let sum = |f: fn(&RawProc) -> u64| procs.iter().map(f).sum::<u64>();
        let (ram, commit) = (sum(|p| p.private_ws), sum(|p| p.commit));
        let total = 16 * G - 200 * (1 << 20);
        let (nonpaged, paged) = (520 << 20, 610 << 20);
        let used = (ram + nonpaged + paged + (640 << 20)).min(total - (300 << 20));
        let available = total - used;
        let mut cores = vec![0.0f32; CORES];
        for (i, c) in cores.iter_mut().enumerate() {
            *c = (wave(i) * 9.0) as f32 + if game.is_some() { 24.0 } else { 0.0 };
        }
        Raw {
            at: self.start + Duration::from_secs(self.tick as u64),
            mem: Mem {
                total,
                available,
                standby: available * 7 / 10,
                modified: 120 << 20,
                commit: commit + nonpaged + paged + (900 << 20),
                commit_limit: 25 * G,
                nonpaged,
                paged,
                paged_resident: 430 << 20,
                commit_room: 20 * G,
                pages_in: wave(2) * 30.0,
            },
            gpu: Some(Gpu {
                name: CARD.into(),
                total: 8 * G - (180 << 20),
                used: (sum(|p| p.vram) + (90 << 20)).min(8 * G - (180 << 20)),
                load: if game.is_some() { 96.0 } else { 6.0 + wave(1) as f32 * 5.0 },
                integrated: false,
            }),
            volumes: volumes(),
            cores,
            procs,
            foreground,
            front_thread: if game.is_some() { 63.0 + wave(4) as f32 * 12.0 } else { 5.0 },
            windowed,
            missing: vec![],
        }
    }
}

fn exe_name(game: &str) -> String {
    format!("{}.exe", game.replace([' ', '&'], ""))
}

fn dir(g: &T) -> PathBuf {
    PathBuf::from(format!(r"{}:\Spill\{}", g.4, g.1))
}

fn volumes() -> Vec<Volume> {
    vec![
        Volume { letter: 'C', label: "Windows".into(), total: 476 * G, free: 27 * G },
        Volume { letter: 'D', label: t("Spill", "Games").into(), total: 931 * G, free: 262 * G },
    ]
}

use crate::i18n::t;

pub fn startup() -> BTreeSet<String> {
    PROCS.iter().filter(|p| p.8).map(|p| format!(r"{}\{}", p.1, p.0).to_lowercase()).collect()
}

pub fn games() -> Vec<Game> {
    let now = unix_now();
    GAMES
        .iter()
        .map(|g| Game {
            id: g.0.into(),
            name: g.1.into(),
            store: match g.0.split(':').next() {
                Some("epic") => Store::Epic,
                Some("gog") => Store::Gog,
                _ => Store::Steam,
            },
            dir: dir(g),
            exe: None,
            bytes: g.2 * G,
            played: Some(now - g.3 * 86_400 - 7000),
            launch: g.0.strip_prefix("steam:").map(|i| format!("steam://rungameid/{i}")),
        })
        .collect()
}

/// Three sessions that ended up against different walls.
pub fn sessions() -> Vec<Session> {
    let now = unix_now();
    let one = |game: &str, name: &str, begun: u64, mins: u32, peak: [f64; 3], pick: fn(f32, f32) -> (f32, f32, f32, Limit), events: Vec<Event>, rivals: Vec<Rival>| {
        let n = mins * 60 / 5;
        let samples = (0..n)
            .map(|i| {
                let x = i as f32 / n as f32;
                let r = ((i as f32 * 1.7).sin() * 0.6 + (i as f32 * 0.31).sin() * 0.4 + (i as f32 * 12.9).sin() * 0.3) / 1.3;
                let (gpu, thread, vram, limit) = pick(x, r);
                Sample {
                    t: i as f32 * 5.0,
                    gpu,
                    cpu: 30.0 + 8.0 * r,
                    thread,
                    ram: ((peak[0] + 6.9) as f32 * (0.86 + 0.12 * x + 0.01 * r) * GB as f32) as u64,
                    vram: (vram.min(7.82) as f64 * GB) as u64,
                    front: !(0.47..0.49).contains(&x),
                    limit,
                }
            })
            .collect();
        Session {
            version: 1,
            game: game.into(),
            name: name.into(),
            begun,
            secs: (mins * 60) as f32,
            peak: Need { ram: (peak[0] * GB) as u64, commit: (peak[1] * GB) as u64, vram: (peak[2] * GB) as u64 },
            ram_total: 16 * G,
            vram_total: 8 * G - (180 << 20),
            gpu: CARD.into(),
            samples,
            events,
            rivals,
        }
    };
    let rival = |key: &str, name: &str, cores: f32, ram: u64, vram: u64| Rival { key: key.into(), name: name.into(), cores, ram: ram << 20, vram: vram << 20 };
    let vram_full = |x: f32, r: f32| {
        let v = 6.3 + 1.7 * (x * 1.6).min(1.0) + 0.05 * r;
        if v > 7.6 && r > -0.35 { (71.0 + 14.0 * r, 58.0 + 9.0 * r, v, Limit::Vram) } else { (95.0 + 2.0 * r, 60.0 + 8.0 * r, v, Limit::Gpu) }
    };
    let gpu = |x: f32, r: f32| {
        let v = 6.0 + 0.5 * x;
        if r > 0.93 { (74.0, 93.0, v, Limit::Cpu) } else { (95.5 + 2.0 * r, 61.0 + 10.0 * r, v, Limit::Gpu) }
    };
    let cpu = |x: f32, r: f32| {
        let v = 4.4 + 0.2 * x;
        if r > -0.55 { (68.0 + 9.0 * r, 94.0 + 4.0 * r, v, Limit::Cpu) } else { (93.0, 79.0, v, Limit::Gpu) }
    };
    vec![
        one("steam:1", "Stjernefall", now - 86_400 - 7000, 94, [7.1, 9.6, 5.4], vram_full,
            vec![
                Event { t: 1620.0, what: What::VramFull },
                Event { t: 2710.0, what: What::Busy { app: "Microsoft Defender".into(), cores: 1.8 } },
                Event { t: 4100.0, what: What::VramFull },
            ],
            vec![rival("chrome.exe", "Chrome", 0.21, 2890, 610), rival("wallpaper64.exe", "Wallpaper Engine", 0.12, 280, 690), rival("discord.exe", "Discord", 0.08, 540, 290)]),
        one("steam:2", "Nordlys Rally", now - 3 * 86_400 - 3000, 47, [6.2, 8.8, 4.6], cpu,
            vec![Event { t: 900.0, what: What::Busy { app: "Chrome".into(), cores: 1.3 } }],
            vec![rival("chrome.exe", "Chrome", 0.62, 2600, 540), rival("discord.exe", "Discord", 0.11, 530, 280)]),
        one("steam:1", "Stjernefall", now - 5 * 86_400 - 9000, 61, [6.8, 9.1, 5.1], gpu, vec![], vec![rival("discord.exe", "Discord", 0.08, 540, 290)]),
    ]
}

pub fn tree(letter: char) -> Tree {
    const NONE: &[&str] = &[];
    const M: u64 = 1 << 20;
    if letter == 'D' {
        let items = [
            (r"Spill\Dypgang", 112 * G, 1900, 16, NONE),
            (r"Spill\Stjernefall", 84 * G, 5200, 1, NONE),
            (r"Spill\Taigaen", 67 * G, 8100, 380, NONE),
            (r"Spill\Nordlys Rally", 31 * G, 2400, 3, NONE),
            (r"Opptak\2025", 148 * G, 212, 290, NONE),
            (r"Opptak\2026", 96 * G, 131, 12, NONE),
            (r"Bilder", 71 * G, 18_400, 30, NONE),
            (r"Sikkerhetskopi\Gammel PC", 58 * G, 94_000, 900, NONE),
        ];
        return synthetic(r"D:\", &items, CARD);
    }
    let items = [
        (r"Windows\System32", 14 * G, 38_000, 4, NONE),
        (r"Windows\WinSxS", 9 * G, 91_000, 20, NONE),
        (r"Windows\Installer", 4 * G, 900, 60, NONE),
        (r"Program Files\Adobe", 22 * G, 21_000, 90, NONE),
        (r"Program Files\Microsoft Office", 6 * G, 4100, 14, NONE),
        (r"Program Files (x86)\Steam\steamapps\shadercache", 5300 * M, 610, 1, NONE),
        (r"Spill\Siste ferge", 18 * G, 3100, 210, NONE),
        (r"Spill\Kvern & Krone", 3 * G, 800, 41, NONE),
        (r"Users\kari\Downloads", 34 * G, 740, 9, NONE),
        (r"Users\kari\Videos\Klipp", 61 * G, 388, 5, NONE),
        (r"Users\kari\Pictures", 47 * G, 22_800, 26, NONE),
        (r"Users\kari\Documents", 12 * G, 9400, 2, NONE),
        (r"Users\kari\AppData\Local\Temp", 7400 * M, 5100, 0, NONE),
        (r"Users\kari\AppData\Local\NVIDIA\DXCache", 3100 * M, 420, 1, NONE),
        (r"Users\kari\AppData\Local\npm-cache", 4700 * M, 64_000, 48, NONE),
        (r"Users\kari\AppData\Local\Google", 6100 * M, 8800, 0, NONE),
        (r"Users\kari\AppData\Roaming\Spotify", 9800 * M, 4100, 0, NONE),
        (r"Users\kari\kode\portefolje", 90 * M, 210, 160, &["package.json"] as &[&str]),
        (r"Users\kari\kode\portefolje\node_modules", 1900 * M, 48_000, 160, NONE),
        (r"Users\kari\kode\motor", 40 * M, 96, 75, &["Cargo.toml"]),
        (r"Users\kari\kode\motor\target", 21 * G, 31_000, 75, &["CACHEDIR.TAG", ".rustc_info.json"]),
        (r"Users\kari\kode\Oygard", 2 * G, 1400, 120, &["Oygard.uproject"]),
        (r"Users\kari\kode\Oygard\DerivedDataCache", 16 * G, 9200, 120, NONE),
        (r"Users\kari\kode\Oygard\Intermediate", 8 * G, 7100, 120, NONE),
        (r"System\Dvale", 6500 * M, 1, 0, &["hiberfil.sys"]),
        (r"System\Sidefil", 9 * G, 1, 0, &["pagefile.sys"]),
        (r"$Recycle.Bin", 11 * G, 340, 33, NONE),
        (r"ProgramData", 19 * G, 14_000, 8, NONE),
    ];
    synthetic(r"C:\", &items, CARD)
}

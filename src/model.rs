//! Gjør rå prosesser om til apper, og målinger om til et regnskap som går opp.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Instant;

use crate::sys::{Gpu, Mem, Raw, RawProc, Volume};

pub const GB: f64 = 1024.0 * 1024.0 * 1024.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Startet av brukeren i egen økt.
    App,
    /// Tredjeparts bakgrunnstjeneste.
    Service,
    /// Windows, drivere og prosesser vi ikke kan identifisere.
    System,
}

#[derive(Clone, Debug)]
pub struct Proc {
    pub pid: u32,
    pub name: String,
    pub path: Option<String>,
    pub ram: u64,
    pub commit: u64,
    pub vram: u64,
    pub cpu: f32,
    pub gpu: f32,
    pub io: f64,
}

#[derive(Clone, Debug)]
pub struct Family {
    /// Navnet på den øverste kjørbare filen, i små bokstaver.
    pub key: String,
    pub name: String,
    pub kind: Kind,
    pub procs: Vec<Proc>,
    pub ram: u64,
    pub commit: u64,
    pub vram: u64,
    /// Prosent av hele prosessoren.
    pub cpu: f32,
    pub gpu: f32,
    /// Byte lest og skrevet per sekund.
    pub io: f64,
}

impl Family {
    /// Apper der ulagret arbeid er sannsynlig, eller som driver en utviklingsøkt.
    pub fn is_work(&self) -> bool {
        const WORK: &[&str] = &[
            "orca", "chatgpt", "claude", "codex", "code", "devenv", "rider64", "blender", "unrealeditor",
            "robloxstudiobeta", "godot", "photoshop", "winword", "excel", "powerpnt", "notepad",
            "windowsterminal", "powershell", "pwsh", "cmd", "node", "python", "obs64",
        ];
        WORK.iter().any(|w| self.key.trim_end_matches(".exe") == *w || self.key.starts_with(&format!("{w}_")))
    }

    /// Kan stå i en plan. Windows-skall og tjenester foreslås aldri.
    pub fn closable(&self) -> bool {
        self.kind == Kind::App && self.key != "spillrom.exe"
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ledger {
    pub total: u64,
    pub apps: u64,
    pub services: u64,
    pub windows: u64,
    pub kernel: u64,
    pub modified: u64,
    /// I bruk, men ikke knyttet til noe vi kan lese.
    pub unexplained: u64,
    /// Filbuffer som Windows frigir straks noen trenger plassen.
    pub cache: u64,
    pub free: u64,
}

impl Ledger {
    pub fn sum(&self) -> u64 {
        self.apps + self.services + self.windows + self.kernel + self.modified + self.unexplained
            + self.cache + self.free
    }
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub at: Instant,
    pub mem: Mem,
    pub gpu: Option<Gpu>,
    pub volumes: Vec<Volume>,
    pub cores: Vec<f32>,
    pub cpu: f32,
    pub families: Vec<Family>,
    pub ram: Ledger,
    pub commit: Ledger,
    pub vram: Ledger,
    pub foreground: Option<String>,
    pub proc_count: usize,
    pub no_path: usize,
    pub missing: Vec<&'static str>,
}

impl Snapshot {
    pub fn family(&self, key: &str) -> Option<&Family> {
        self.families.iter().find(|f| f.key == key)
    }
}

fn dir_of(p: &str) -> &str {
    p.rfind('\\').map_or("", |i| &p[..i])
}

/// Hjelpere som nesten alltid kjører på vegne av den som startet dem.
const HELPERS: &[&str] = &[
    "node.exe", "conhost.exe", "openconsole.exe", "cmd.exe", "powershell.exe", "pwsh.exe", "bash.exe",
    "sh.exe", "git.exe", "python.exe", "pythonw.exe", "uv.exe", "bun.exe", "deno.exe", "rg.exe",
    "msedgewebview2.exe", "crashpad_handler.exe", "claude.exe", "codex.exe", "npm.exe", "cargo.exe",
    "rustc.exe", "esbuild.exe", "winpty-agent.exe",
];
/// Skall og verter som ikke eier det de starter.
const SHELLS: &[&str] = &[
    "explorer.exe", "services.exe", "svchost.exe", "wininit.exe", "winlogon.exe", "userinit.exe",
    "sihost.exe", "taskhostw.exe", "runtimebroker.exe", "smss.exe", "system",
];
/// Windows-prosesser i brukerens økt.
const WINDOWS_USER: &[&str] = &[
    "explorer.exe", "dwm.exe", "csrss.exe", "winlogon.exe", "sihost.exe", "ctfmon.exe",
    "fontdrvhost.exe", "system", "registry", "memory compression", "secure system", "smss.exe",
    "msmpeng.exe", "nissrv.exe", "securityhealthservice.exe", "vmmem", "vmmemwsl",
];

fn inherits(child: &RawProc, parent: &RawProc) -> bool {
    let (c, p) = (child.name.to_ascii_lowercase(), parent.name.to_ascii_lowercase());
    if SHELLS.contains(&p.as_str()) || parent.created > child.created || child.session != parent.session {
        return false;
    }
    if c == p || HELPERS.contains(&c.as_str()) {
        return true;
    }
    match (&child.path, &parent.path) {
        (Some(a), Some(b)) => {
            let (a, b) = (a.to_ascii_lowercase(), b.to_ascii_lowercase());
            let root = dir_of(&b);
            // System32 er ikke en installasjonsmappe, og spill under Steam er egne apper.
            !root.contains("\\windows\\")
                && !root.ends_with("\\windows")
                && !a.contains("\\steamapps\\common\\")
                && a.starts_with(&format!("{root}\\"))
        }
        _ => false,
    }
}

fn is_windows_path(low: &str) -> bool {
    // Både C:\Windows\... og \Device\HarddiskVolume3\Windows\...
    low.contains(":\\windows\\")
        || low.strip_prefix("\\device\\").and_then(|r| r.split_once('\\')).is_some_and(|(_, r)| r.starts_with("windows\\"))
}

fn kind_of(p: &RawProc) -> Kind {
    let n = p.name.to_ascii_lowercase();
    let path = p.path.as_deref().unwrap_or("").to_ascii_lowercase();
    if WINDOWS_USER.contains(&n.as_str()) || is_windows_path(&path) {
        // Verktøy brukeren selv har startet fra Windows-mappen er fortsatt apper.
        let user_tool = ["notepad.exe", "cmd.exe", "powershell.exe", "mspaint.exe", "taskmgr.exe"];
        return if p.session != 0 && user_tool.contains(&n.as_str()) { Kind::App } else { Kind::System };
    }
    if path.is_empty() {
        return Kind::System;
    }
    if path.contains("\\windows defender\\") || path.contains("\\windowsapps\\microsoftwindows.") {
        return Kind::System;
    }
    if p.session == 0 { Kind::Service } else { Kind::App }
}

fn pretty(name: &str) -> String {
    let low = name.to_ascii_lowercase();
    let known = [
        ("steamwebhelper.exe", "Steam (nettvisning)"), ("steam.exe", "Steam"),
        ("chrome.exe", "Chrome"), ("msedge.exe", "Edge"), ("msedgewebview2.exe", "Edge WebView"),
        ("explorer.exe", "Utforsker og skrivebord"), ("dwm.exe", "Skrivebordsvinduer (dwm)"),
        ("svchost.exe", "Windows-tjenester"), ("msmpeng.exe", "Microsoft Defender"),
        ("overwolfbrowser.exe", "Overwolf (nettvisning)"), ("corsaircpuidservice.exe", "Corsair CPU-ID"),
        ("searchhost.exe", "Windows-søk"), ("windowsterminal.exe", "Windows Terminal"),
        ("epicgameslauncher.exe", "Epic Games Launcher"), ("system", "Windows-kjernen"),
        ("snippingtool.exe", "Utklippsverktøy"), ("robloxstudiobeta.exe", "Roblox Studio"),
        ("memory compression", "Komprimert minne"), ("code.exe", "VS Code"),
        ("icue.exe", "Corsair iCUE"), ("googledrivefs.exe", "Google Drive"),
        ("robloxplayerbeta.exe", "Roblox"), ("lghub_agent.exe", "Logitech G HUB"),
        ("tailscaled.exe", "Tailscale"), ("wmiprvse.exe", "WMI (målinger)"),
        ("searchindexer.exe", "Søkeindeksering"), ("onedrive.sync.service.exe", "OneDrive (synk)"),
        ("registry", "Registeret"), ("node.exe", "Node.js"), ("claude.exe", "Claude"),
        ("codex.exe", "Codex"), ("llama-server.exe", "Lokal KI (llama)"),
    ];
    if let Some((_, n)) = known.iter().find(|k| k.0 == low) {
        return (*n).into();
    }
    let stem = if low.ends_with(".exe") { &name[..name.len() - 4] } else { name };
    let mut c = stem.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

/// Finner den øverste prosessen hver prosess hører til.
fn roots(procs: &[RawProc]) -> Vec<usize> {
    let by_pid: HashMap<u32, usize> = procs.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
    (0..procs.len())
        .map(|i| {
            let mut cur = i;
            let mut seen = HashSet::from([i]);
            while let Some(&up) = by_pid.get(&procs[cur].ppid) {
                if !inherits(&procs[cur], &procs[up]) || !seen.insert(up) {
                    break;
                }
                cur = up;
            }
            cur
        })
        .collect()
}

pub fn families(procs: &[RawProc], prev: Option<(&[RawProc], f64)>, cpus: usize) -> Vec<Family> {
    let old: HashMap<(u32, i64), &RawProc> =
        prev.map(|(p, _)| p.iter().map(|x| ((x.pid, x.created), x)).collect()).unwrap_or_default();
    let secs = prev.map_or(1.0, |p| p.1.max(0.05));
    let mut map: HashMap<String, Family> = HashMap::new();
    for (i, root) in roots(procs).into_iter().enumerate() {
        let (p, r) = (&procs[i], &procs[root]);
        let key = r.name.to_ascii_lowercase();
        let before = old.get(&(p.pid, p.created));
        let cpu = before.map_or(0.0, |b| {
            ((p.cpu_time - b.cpu_time).max(0) as f64 / 1e7 / secs / cpus.max(1) as f64 * 100.0) as f32
        });
        let io = before.map_or(0.0, |b| p.io_bytes.saturating_sub(b.io_bytes) as f64 / secs);
        let f = map.entry(key.clone()).or_insert_with(|| Family {
            name: pretty(&r.name),
            key,
            kind: kind_of(r),
            procs: vec![],
            ram: 0,
            commit: 0,
            vram: 0,
            cpu: 0.0,
            gpu: 0.0,
            io: 0.0,
        });
        f.ram += p.private_ws;
        f.commit += p.commit;
        f.vram += p.vram;
        f.cpu += cpu;
        f.gpu = (f.gpu + p.gpu).min(100.0);
        f.io += io;
        f.procs.push(Proc {
            pid: p.pid,
            name: p.name.clone(),
            path: p.path.clone(),
            ram: p.private_ws,
            commit: p.commit,
            vram: p.vram,
            cpu,
            gpu: p.gpu,
            io,
        });
    }
    let mut v: Vec<_> = map.into_values().collect();
    for f in &mut v {
        f.procs.sort_by_key(|p| std::cmp::Reverse(p.ram));
    }
    v.sort_by(|a, b| b.ram.cmp(&a.ram).then_with(|| a.key.cmp(&b.key)));
    v
}

fn ledgers(m: &Mem, gpu: Option<&Gpu>, fams: &[Family]) -> (Ledger, Ledger, Ledger) {
    let by = |k: Kind, get: fn(&Family) -> u64| -> u64 {
        fams.iter().filter(|f| f.kind == k).map(get).sum()
    };
    let fill = |mut l: Ledger, used: u64| {
        // Tellerne leses ikke i samme øyeblikk. Summen skal likevel aldri overstige det som er i bruk.
        let mut left = used;
        for part in [&mut l.apps, &mut l.services, &mut l.windows, &mut l.kernel, &mut l.modified] {
            *part = (*part).min(left);
            left -= *part;
        }
        l.unexplained = left;
        l
    };
    let used = m.total.saturating_sub(m.available);
    let cache = m.standby.min(m.available);
    let ram = fill(
        Ledger {
            total: m.total,
            apps: by(Kind::App, |f| f.ram),
            services: by(Kind::Service, |f| f.ram),
            windows: by(Kind::System, |f| f.ram),
            kernel: m.nonpaged + m.paged_resident,
            modified: m.modified,
            cache,
            free: m.available - cache,
            ..Default::default()
        },
        used,
    );
    let commit = fill(
        Ledger {
            total: m.commit_limit,
            apps: by(Kind::App, |f| f.commit),
            services: by(Kind::Service, |f| f.commit),
            windows: by(Kind::System, |f| f.commit),
            kernel: m.nonpaged + m.paged,
            free: m.commit_limit.saturating_sub(m.commit),
            ..Default::default()
        },
        m.commit.min(m.commit_limit),
    );
    let vram = gpu.map_or(Ledger::default(), |g| {
        let used = g.used.min(g.total);
        let parts = [Kind::App, Kind::Service, Kind::System].map(|k| by(k, |f| f.vram));
        let sum: u64 = parts.iter().sum();
        // Delte flater kan telles hos flere prosesser. Da skaleres postene ned til det kortet melder.
        let scale = if sum > used { used as f64 / sum as f64 } else { 1.0 };
        fill(
            Ledger {
                total: g.total,
                apps: (parts[0] as f64 * scale) as u64,
                services: (parts[1] as f64 * scale) as u64,
                windows: (parts[2] as f64 * scale) as u64,
                free: g.total - used,
                ..Default::default()
            },
            used,
        )
    });
    (ram, commit, vram)
}

pub fn build(raw: &Raw, prev: Option<&Raw>) -> Snapshot {
    let secs = prev.map(|p| raw.at.duration_since(p.at).as_secs_f64());
    let fams = families(&raw.procs, prev.zip(secs).map(|(p, s)| (&p.procs[..], s)), raw.cores.len());
    let (ram, commit, vram) = ledgers(&raw.mem, raw.gpu.as_ref(), &fams);
    let foreground = fams
        .iter()
        .find(|f| f.procs.iter().any(|p| p.pid == raw.foreground))
        .map(|f| f.key.clone());
    Snapshot {
        at: raw.at,
        cpu: raw.cores.iter().sum::<f32>() / raw.cores.len().max(1) as f32,
        no_path: raw.procs.iter().filter(|p| p.path.is_none()).count(),
        proc_count: raw.procs.len(),
        mem: raw.mem.clone(),
        gpu: raw.gpu.clone(),
        volumes: raw.volumes.clone(),
        cores: raw.cores.clone(),
        families: fams,
        ram,
        commit,
        vram,
        foreground,
        missing: raw.missing.clone(),
    }
}

/// Ett punkt i den korte historikken bak «Nå».
#[derive(Clone, Copy, Debug, Default)]
pub struct Point {
    pub cpu: f32,
    pub core: f32,
    pub gpu: f32,
    pub pages: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Watch,
    Pressed,
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub level: Level,
    pub title: String,
    pub detail: String,
}

/// Snitt over de siste punktene, så ett enkelt hopp ikke blir til en diagnose.
fn avg(h: &VecDeque<Point>, get: fn(&Point) -> f64) -> f64 {
    let n = h.len().min(8);
    if n < 4 {
        return 0.0;
    }
    h.iter().rev().take(n).map(get).sum::<f64>() / n as f64
}

pub fn diagnose(s: &Snapshot, h: &VecDeque<Point>) -> Vec<Finding> {
    use crate::fmt::{gb, pct};
    let mut out = vec![];
    let mut add = |level, title: String, detail: String| out.push(Finding { level, title, detail });
    let share = |a: u64, b: u64| if b == 0 { 0.0 } else { a as f64 / b as f64 };

    let avail = share(s.mem.available, s.mem.total);
    let pages = avg(h, |p| p.pages);
    if s.mem.total > 0 && avail < 0.10 {
        let level = if pages > 300.0 || avail < 0.05 { Level::Pressed } else { Level::Watch };
        add(
            level,
            format!("Minnet er nesten fullt: {} ledig", gb(s.mem.available)),
            if pages > 300.0 {
                format!("Windows henter {pages:.0} sider i sekundet fra disk. Det merkes som hakking.")
            } else {
                "Windows henter foreløpig lite fra disk, så det merkes trolig ikke ennå.".into()
            },
        );
    }
    let commit = share(s.mem.commit, s.mem.commit_limit);
    if commit > 0.85 {
        add(
            if commit > 0.95 { Level::Pressed } else { Level::Watch },
            format!("Reservert minne er {} av taket", pct(commit)),
            "Når taket nås, får programmer nei til mer minne og kan krasje, selv med ledig RAM.".into(),
        );
    } else if s.mem.commit > s.mem.total && s.mem.total > 0 {
        add(
            Level::Info,
            format!("Programmer har reservert {}, mer enn du har RAM", gb(s.mem.commit)),
            "Det er normalt så lenge de ikke bruker alt samtidig. Sidefilen dekker resten.".into(),
        );
    }
    if let Some(g) = &s.gpu {
        let v = share(g.used, g.total);
        if v > 0.80 {
            add(
                if v > 0.93 { Level::Pressed } else { Level::Watch },
                format!("Skjermminnet er {} fullt", pct(v)),
                "Når det går tomt, flyttes teksturer til vanlig RAM. Da faller bildeflyten brått.".into(),
            );
        }
        if avg(h, |p| p.gpu as f64) > 95.0 {
            add(
                Level::Info,
                "Skjermkortet jobber for fullt".into(),
                "I et spill er dette ønsket. Utenfor spill er det verdt å se hvem som bruker det.".into(),
            );
        }
    }
    let (cpu, core) = (avg(h, |p| p.cpu as f64), avg(h, |p| p.core as f64));
    if cpu > 85.0 {
        add(
            Level::Pressed,
            format!("Prosessoren er {cpu:.0} % opptatt"),
            "Alle kjerner har mye å gjøre. Se hvem som bruker mest under Apper.".into(),
        );
    } else if core > 95.0 {
        add(
            Level::Watch,
            "Én prosessorkjerne er full".into(),
            format!("Samlet bruk er bare {cpu:.0} %, men et program som venter på én tråd går ikke fortere."),
        );
    }
    for f in &s.families {
        let one_core = 100.0 / s.cores.len().max(1) as f32;
        if f.cpu > one_core * 1.5 && s.foreground.as_deref() != Some(&f.key) && f.key != "spillrom.exe" {
            add(
                Level::Info,
                format!("{} jobber i bakgrunnen", f.name),
                format!("Bruker nå tilsvarende {} kjerner.", crate::fmt::dec((f.cpu / one_core) as f64, 1)),
            );
        }
    }
    for v in &s.volumes {
        let free = share(v.free, v.total);
        // Små systempartisjoner uten egen bruk er ikke interessante.
        if v.total < 20 * GB as u64 {
            continue;
        }
        if free < 0.15 {
            let level = if free < 0.05 || v.free < 10 * GB as u64 { Level::Pressed } else { Level::Watch };
            add(
                level,
                format!("{}: har {} ledig", v.letter, gb(v.free)),
                format!("Det er {} av disken. Spilloppdateringer trenger ofte plass til både ny og gammel versjon.", pct(free)),
            );
        }
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.level));
    out
}

//! Turns processes into apps, and measurements into ledgers that always add up.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::Instant;

use crate::i18n::t;
use crate::sys::{Gpu, Mem, Raw, RawProc, Volume};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Started by or for the user.
    App,
    /// Third-party background service.
    Service,
    /// Windows, drivers and processes we cannot identify.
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
    /// File name of the topmost program, in lower case.
    pub key: String,
    /// Where that program lives.
    pub path: Option<String>,
    /// Has a window the user can close.
    pub windowed: bool,
    /// On the list of programs that start with Windows.
    pub startup: bool,
    pub name: String,
    pub kind: Kind,
    pub procs: Vec<Proc>,
    pub ram: u64,
    pub commit: u64,
    pub vram: u64,
    /// Percent of the whole processor.
    pub cpu: f32,
    pub gpu: f32,
    /// Bytes read and written per second.
    pub io: f64,
}

impl Family {
    /// Apps likely to hold unsaved work, or to be running a job.
    pub fn is_work(&self) -> bool {
        const WORK: &[&str] = &[
            "orca", "chatgpt", "claude", "codex", "code", "devenv", "rider64", "blender", "unrealeditor",
            "robloxstudiobeta", "godot", "photoshop", "winword", "excel", "powerpnt", "notepad",
            "windowsterminal", "powershell", "pwsh", "cmd", "node", "python", "obs64", "audacity", "resolve",
        ];
        WORK.iter().any(|w| self.key.trim_end_matches(".exe") == *w || self.key.starts_with(&format!("{w}_")))
    }

    /// Windows itself and services are never suggested.
    pub fn closable(&self) -> bool {
        self.kind == Kind::App && self.key != "freeplay.exe"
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
    /// In use, but not tied to anything we can read.
    pub unexplained: u64,
    /// File cache that Windows hands over the moment someone needs the space.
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
    pub front_path: Option<String>,
    /// Busiest thread of the program in front, in percent of one core.
    pub front_thread: f32,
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

/// Helpers that nearly always run on behalf of whoever started them.
const HELPERS: &[&str] = &[
    "node.exe", "conhost.exe", "openconsole.exe", "cmd.exe", "powershell.exe", "pwsh.exe", "bash.exe",
    "sh.exe", "git.exe", "python.exe", "pythonw.exe", "uv.exe", "bun.exe", "deno.exe", "rg.exe",
    "msedgewebview2.exe", "crashpad_handler.exe", "claude.exe", "codex.exe", "npm.exe", "cargo.exe",
    "rustc.exe", "esbuild.exe", "winpty-agent.exe",
];
/// Shells and hosts that do not own what they start.
const SHELLS: &[&str] = &[
    "explorer.exe", "services.exe", "svchost.exe", "wininit.exe", "winlogon.exe", "userinit.exe",
    "sihost.exe", "taskhostw.exe", "runtimebroker.exe", "smss.exe", "system",
];
/// Windows processes in the user's session.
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
            // System32 is not an install folder, and games under Steam are their own apps.
            !root.contains("\\windows\\")
                && !root.ends_with("\\windows")
                && !a.contains("\\steamapps\\common\\")
                && a.starts_with(&format!("{root}\\"))
        }
        _ => false,
    }
}

fn is_windows_path(low: &str) -> bool {
    // Both C:\Windows\... and \Device\HarddiskVolume3\Windows\...
    low.contains(":\\windows\\")
        || low.strip_prefix("\\device\\").and_then(|r| r.split_once('\\')).is_some_and(|(_, r)| r.starts_with("windows\\"))
}

fn kind_of(p: &RawProc) -> Kind {
    let n = p.name.to_ascii_lowercase();
    let path = p.path.as_deref().unwrap_or("").to_ascii_lowercase();
    if WINDOWS_USER.contains(&n.as_str()) || is_windows_path(&path) {
        // Tools the user started from the Windows folder are still apps.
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

/// Names people use, for programs that call themselves something else.
pub fn known(low: &str) -> Option<&'static str> {
    let known = [
        ("steamwebhelper.exe", t("Steam (nettvisning)", "Steam (web)")), ("steam.exe", "Steam"),
        ("chrome.exe", "Chrome"), ("msedge.exe", "Edge"), ("msedgewebview2.exe", "Edge WebView"),
        ("explorer.exe", t("Utforsker og skrivebord", "Explorer and desktop")), ("dwm.exe", t("Skrivebordsvinduer (dwm)", "Desktop windows (dwm)")),
        ("svchost.exe", t("Windows-tjenester", "Windows services")), ("msmpeng.exe", "Microsoft Defender"),
        ("overwolfbrowser.exe", t("Overwolf (nettvisning)", "Overwolf (web)")), ("corsaircpuidservice.exe", "Corsair CPU-ID"),
        ("searchhost.exe", t("Windows-søk", "Windows Search")), ("windowsterminal.exe", "Windows Terminal"),
        ("epicgameslauncher.exe", "Epic Games Launcher"), ("system", t("Windows-kjernen", "Windows kernel")),
        ("snippingtool.exe", t("Utklippsverktøy", "Snipping Tool")), ("robloxstudiobeta.exe", "Roblox Studio"),
        ("discord.exe", "Discord"), ("spotify.exe", "Spotify"), ("obs64.exe", "OBS Studio"), ("firefox.exe", "Firefox"),
        ("memory compression", t("Komprimert minne", "Compressed memory")), ("code.exe", "VS Code"),
        ("icue.exe", "Corsair iCUE"), ("googledrivefs.exe", "Google Drive"),
        ("robloxplayerbeta.exe", "Roblox"), ("lghub_agent.exe", "Logitech G HUB"),
        ("tailscaled.exe", "Tailscale"), ("wmiprvse.exe", t("WMI (målinger)", "WMI (measurements)")),
        ("searchindexer.exe", t("Søkeindeksering", "Search indexing")), ("onedrive.sync.service.exe", t("OneDrive (synk)", "OneDrive (sync)")),
        ("registry", t("Registeret", "Registry")), ("node.exe", "Node.js"), ("wallpaper64.exe", "Wallpaper Engine"), ("wallpaper32.exe", "Wallpaper Engine"), ("ms-teams.exe", "Microsoft Teams"), ("claude.exe", "Claude"),
        ("codex.exe", "Codex"), ("llama-server.exe", t("Lokal KI (llama)", "Local AI (llama)")),
    ];
    known.iter().find(|k| k.0 == low).map(|k| k.1)
}

pub fn pretty(name: &str) -> String {
    let low = name.to_ascii_lowercase();
    if let Some(n) = known(&low) {
        return n.into();
    }
    let stem = if low.ends_with(".exe") { &name[..name.len() - 4] } else { name };
    let mut c = stem.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

/// Finds the topmost process each process belongs to.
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

pub fn families(procs: &[RawProc], prev: Option<(&[RawProc], f64)>, cpus: usize, windowed: &HashSet<u32>, startup: &BTreeSet<String>) -> Vec<Family> {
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
            name: match &r.title {
                Some(t) if known(&key).is_none() => t.clone(),
                _ => pretty(&r.name),
            },
            key,
            path: r.path.clone(),
            windowed: false,
            startup: false,
            kind: kind_of(r),
            procs: vec![],
            ram: 0,
            commit: 0,
            vram: 0,
            cpu: 0.0,
            gpu: 0.0,
            io: 0.0,
        });
        f.windowed |= windowed.contains(&p.pid);
        f.startup |= p.path.as_ref().is_some_and(|p| startup.contains(&p.to_lowercase()));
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
        // The counters are not read in the same instant. The sum must still never exceed what is in use.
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
        // Shared surfaces can be counted in several processes. Scale down to what the card reports.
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

pub fn build(raw: &Raw, prev: Option<&Raw>, startup: &BTreeSet<String>) -> Snapshot {
    let secs = prev.map(|p| raw.at.duration_since(p.at).as_secs_f64());
    let fams = families(&raw.procs, prev.zip(secs).map(|(p, s)| (&p.procs[..], s)), raw.cores.len(), &raw.windowed, startup);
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
        front_path: raw.procs.iter().find(|p| p.pid == raw.foreground).and_then(|p| p.path.clone()),
        front_thread: raw.front_thread,
        missing: raw.missing.clone(),
    }
}

/// A dedicated card has its own memory to run out of. An integrated one shares RAM.
impl Snapshot {
    pub fn own_vram(&self) -> Option<&Gpu> {
        self.gpu.as_ref().filter(|g| !g.integrated && g.total > 0)
    }

    /// Apps that start with Windows and are running now: how many, and what they hold.
    pub fn startup_cost(&self) -> (Vec<&Family>, u64, u64) {
        let v: Vec<&Family> = self.families.iter().filter(|f| f.startup && f.closable()).collect();
        let (ram, vram) = (v.iter().map(|f| f.ram).sum(), v.iter().map(|f| f.vram).sum());
        (v, ram, vram)
    }
}

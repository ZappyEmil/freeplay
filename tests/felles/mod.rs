#![allow(dead_code)]
use std::time::{Duration, Instant};

use spillrom::model::{self, Snapshot};
use spillrom::sys::{Gpu, Mem, Raw, RawProc, Volume};

pub const MB: u64 = 1 << 20;
pub const GB: u64 = 1 << 30;

pub fn proc(pid: u32, ppid: u32, name: &str, path: &str, ram: u64, vram: u64) -> RawProc {
    RawProc {
        pid,
        ppid,
        name: name.into(),
        path: (!path.is_empty()).then(|| path.into()),
        created: pid as i64,
        session: 1,
        private_ws: ram,
        commit: ram * 2,
        vram,
        ..Default::default()
    }
}

/// En oppdiktet PC. Ingen data fra maskinen testene kjører på.
pub fn raw() -> Raw {
    let mut service = proc(5, 1, "TredjepartSvc.exe", r"\Device\HarddiskVolume3\Program Files\X\TredjepartSvc.exe", 300 * MB, 0);
    service.session = 0;
    Raw {
        at: Instant::now(),
        mem: Mem {
            total: 32 * GB,
            available: 14 * GB,
            standby: 10 * GB,
            modified: 200 * MB,
            commit: 26 * GB,
            commit_limit: 48 * GB,
            nonpaged: GB,
            paged: GB,
            paged_resident: 600 * MB,
            pages_in: 0.0,
        },
        gpu: Some(Gpu { name: "AMD Radeon Test".into(), total: 16 * GB, used: 5 * GB, load: 12.0 }),
        volumes: vec![Volume { letter: 'C', label: "".into(), total: 240 * GB, free: 20 * GB }],
        cores: vec![10.0; 16],
        procs: vec![
            proc(10, 1, "explorer.exe", r"C:\Windows\explorer.exe", 200 * MB, 200 * MB),
            proc(11, 1, "dwm.exe", r"C:\Windows\System32\dwm.exe", 50 * MB, GB),
            proc(20, 10, "Orca.exe", r"C:\Apps\orca\Orca.exe", GB, 300 * MB),
            proc(21, 20, "node.exe", r"C:\Program Files\nodejs\node.exe", 2 * GB, 0),
            proc(22, 21, "claude.exe", r"C:\Apps\claude\claude.exe", GB, 0),
            proc(30, 10, "chrome.exe", r"C:\Program Files\Google\chrome.exe", GB, 500 * MB),
            proc(31, 30, "chrome.exe", r"C:\Program Files\Google\chrome.exe", 2 * GB, GB),
            proc(40, 10, "steam.exe", r"C:\Steam\steam.exe", 300 * MB, 100 * MB),
            proc(41, 40, "steamwebhelper.exe", r"C:\Steam\bin\steamwebhelper.exe", 700 * MB, 400 * MB),
            proc(42, 40, "Spillet.exe", r"C:\Steam\steamapps\common\Spill\Spillet.exe", 800 * MB, 600 * MB),
            proc(50, 10, "Discord.exe", r"C:\Apps\Discord\Discord.exe", 500 * MB, 400 * MB),
            service,
            proc(60, 1, "Ukjent.exe", "", 40 * MB, 0),
        ],
        foreground: 42,
        missing: vec![],
    }
}

pub fn snap() -> Snapshot {
    model::build(&raw(), None)
}

pub fn snap_at(start: Instant, secs: u64, change: impl FnOnce(&mut Raw)) -> Snapshot {
    let mut before = raw();
    before.at = start + Duration::from_secs(secs);
    let mut r = raw();
    r.at = start + Duration::from_secs(secs + 1);
    change(&mut r);
    model::build(&r, Some(&before))
}

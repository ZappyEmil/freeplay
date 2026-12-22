//! Reads measurements from Windows. Everything in this folder only reads, without administrator rights.

pub mod icons;
pub mod names;
pub mod pagefile;
pub mod startup;
pub mod windows;

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::time::Instant;

use windows_sys::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessInformation, SystemProcessorPerformanceInformation,
};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, QueryDosDeviceW,
};
use windows_sys::Win32::System::Performance::*;
use windows_sys::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// Start of SYSTEM_PROCESS_INFORMATION on x64. The thread list follows it.
#[repr(C)]
struct ProcInfo {
    next: u32,
    threads: u32,
    private_ws: i64,
    hard_faults: u32,
    _hw: u32,
    _cycles: u64,
    create: i64,
    user: i64,
    kernel: i64,
    name_len: u16,
    _name_max: u16,
    name_ptr: *const u16,
    _prio: i32,
    pid: usize,
    ppid: usize,
    _handles: u32,
    session: u32,
    _key: usize,
    _peak_virt: usize,
    _virt: usize,
    _faults: u32,
    _peak_ws: usize,
    _ws: usize,
    _quota: [usize; 4],
    _pagefile: usize,
    _peak_pagefile: usize,
    private_pages: usize,
    _ops: [i64; 3],
    read_bytes: i64,
    write_bytes: i64,
    _other_bytes: i64,
}
const _: () = assert!(size_of::<ProcInfo>() == 256);

/// SYSTEM_THREAD_INFORMATION on x64.
#[repr(C)]
struct ThreadInfo {
    kernel: i64,
    user: i64,
    _create: i64,
    _wait: u32,
    _start: usize,
    _pid: usize,
    tid: usize,
    _prio: [i32; 2],
    _switches: u32,
    _state: [u32; 2],
}
const _: () = assert!(size_of::<ThreadInfo>() == 80);

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CpuInfo {
    idle: i64,
    kernel: i64,
    user: i64,
    _r: [i64; 2],
    _i: u32,
}

#[derive(Clone, Debug, Default)]
pub struct RawProc {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub path: Option<String>,
    /// The program's own name for itself.
    pub title: Option<String>,
    pub created: i64,
    pub session: u32,
    pub cpu_time: i64,
    pub private_ws: u64,
    pub commit: u64,
    pub io_bytes: u64,
    pub vram: u64,
    pub gpu: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Mem {
    pub total: u64,
    pub available: u64,
    pub standby: u64,
    pub modified: u64,
    pub commit: u64,
    pub commit_limit: u64,
    pub nonpaged: u64,
    pub paged: u64,
    pub paged_resident: u64,
    /// How far Windows itself can raise the commit limit by growing the page file.
    pub commit_room: u64,
    /// Pages read from disk per second. High over time means real memory pressure.
    pub pages_in: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Gpu {
    pub name: String,
    pub total: u64,
    pub used: u64,
    pub load: f32,
    /// Built into the processor, so games take their video memory from RAM.
    pub integrated: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Volume {
    pub letter: char,
    pub label: String,
    pub total: u64,
    pub free: u64,
}

#[derive(Clone, Debug)]
pub struct Raw {
    pub at: Instant,
    pub mem: Mem,
    pub gpu: Option<Gpu>,
    pub volumes: Vec<Volume>,
    pub cores: Vec<f32>,
    pub procs: Vec<RawProc>,
    pub foreground: u32,
    /// Busiest thread of the program in front, in percent of one core.
    pub front_thread: f32,
    /// Processes with a visible window.
    pub windowed: HashSet<u32>,
    /// Counters that did not answer. Shown in the app instead of silent zeros.
    pub missing: Vec<&'static str>,
}

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub(crate) fn from_wide(b: &[u16]) -> String {
    let n = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..n])
}

struct Pdh {
    query: PDH_HQUERY,
    standby: [PDH_HCOUNTER; 3],
    modified: PDH_HCOUNTER,
    paged_resident: PDH_HCOUNTER,
    pages_in: PDH_HCOUNTER,
    vram_proc: PDH_HCOUNTER,
    vram_adapter: PDH_HCOUNTER,
    engine: PDH_HCOUNTER,
}

impl Pdh {
    fn new() -> Option<Self> {
        unsafe {
            let mut query: PDH_HQUERY = std::mem::zeroed();
            if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                return None;
            }
            // English counter names work in every Windows language.
            let add = |path: &str| {
                let mut h: PDH_HCOUNTER = std::mem::zeroed();
                PdhAddEnglishCounterW(query, wide(path).as_ptr(), 0, &mut h);
                h
            };
            let pdh = Self {
                query,
                standby: [
                    add(r"\Memory\Standby Cache Normal Priority Bytes"),
                    add(r"\Memory\Standby Cache Reserve Bytes"),
                    add(r"\Memory\Standby Cache Core Bytes"),
                ],
                modified: add(r"\Memory\Modified Page List Bytes"),
                paged_resident: add(r"\Memory\Pool Paged Resident Bytes"),
                pages_in: add(r"\Memory\Pages Input/sec"),
                vram_proc: add(r"\GPU Process Memory(*)\Dedicated Usage"),
                vram_adapter: add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
                engine: add(r"\GPU Engine(*)\Utilization Percentage"),
            };
            PdhCollectQueryData(query);
            Some(pdh)
        }
    }

    fn value(&self, h: PDH_HCOUNTER) -> Option<f64> {
        unsafe {
            let mut v: PDH_FMT_COUNTERVALUE = std::mem::zeroed();
            let ok = PdhGetFormattedCounterValue(h, PDH_FMT_DOUBLE, std::ptr::null_mut(), &mut v);
            (ok == 0 && v.CStatus <= 1).then_some(v.Anonymous.doubleValue)
        }
    }

    fn array(&self, h: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
        unsafe {
            let (mut bytes, mut count) = (0u32, 0u32);
            let fmt = PDH_FMT_DOUBLE | 0x8000 /* PDH_FMT_NOCAP100 */;
            PdhGetFormattedCounterArrayW(h, fmt, &mut bytes, &mut count, std::ptr::null_mut());
            if bytes == 0 {
                return None;
            }
            let mut buf = vec![0u64; bytes as usize / 8 + 1];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(h, fmt, &mut bytes, &mut count, items) != 0 {
                return None;
            }
            let mut out = Vec::with_capacity(count as usize);
            for i in 0..count as usize {
                let it = &*items.add(i);
                if it.FmtValue.CStatus > 1 {
                    continue;
                }
                let mut n = 0;
                while *it.szName.add(n) != 0 {
                    n += 1;
                }
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(it.szName, n));
                out.push((name, it.FmtValue.Anonymous.doubleValue));
            }
            Some(out)
        }
    }
}

impl Drop for Pdh {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

/// `pid_12_luid_0x0_0xAB_phys_0_eng_3_engtype_3D` -> (12, "0x0_0xab", "3_engtype_3d")
pub fn parse_gpu_instance(name: &str) -> Option<(u32, String, String)> {
    let low = name.to_ascii_lowercase();
    let pid = match low.strip_prefix("pid_") {
        Some(r) => r.split('_').next()?.parse().ok()?,
        None => 0,
    };
    let luid = low.split("luid_").nth(1)?.split("_phys").next()?.to_string();
    let engine = low.split("_eng_").nth(1).unwrap_or("").to_string();
    Some((pid, luid, engine))
}

#[derive(Clone)]
struct Adapter {
    luid: String,
    name: String,
    bytes: u64,
    integrated: bool,
}

fn adapters() -> Vec<Adapter> {
    use ::windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    let mut out = vec![];
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        let mut i = 0;
        while let Ok(a) = f.EnumAdapters1(i) {
            i += 1;
            if let Ok(d) = a.GetDesc1() {
                // 2 = DXGI_ADAPTER_FLAG_SOFTWARE
                if d.Flags & 2 != 0 {
                    continue;
                }
                let bytes = d.DedicatedVideoMemory as u64;
                out.push(Adapter {
                    luid: format!("0x{:08x}_0x{:08x}", d.AdapterLuid.HighPart, d.AdapterLuid.LowPart),
                    name: from_wide(&d.Description),
                    bytes,
                    integrated: is_integrated(&d.AdapterLuid).unwrap_or(bytes < 1 << 30),
                });
            }
        }
    }
    out
}

fn is_integrated(luid: &::windows::Win32::Foundation::LUID) -> Option<bool> {
    use ::windows::Win32::Graphics::DXCore::{DXCoreCreateAdapterFactory, IDXCoreAdapter, IDXCoreAdapterFactory, IsIntegrated};
    unsafe {
        let f: IDXCoreAdapterFactory = DXCoreCreateAdapterFactory().ok()?;
        let a: IDXCoreAdapter = f.GetAdapterByLuid(luid).ok()?;
        let mut v = 0u8;
        a.GetProperty(IsIntegrated, 1, (&raw mut v).cast()).ok()?;
        Some(v != 0)
    }
}

pub struct Reader {
    pdh: Option<Pdh>,
    buf: Vec<u64>,
    prev_cores: Vec<CpuInfo>,
    paths: HashMap<(u32, i64), Option<String>>,
    titles: HashMap<String, Option<String>>,
    adapters: Vec<Adapter>,
    /// Processor time per thread in the program that was in front last time.
    threads: (u32, Instant, HashMap<usize, i64>),
    commit_room: (u32, u64),
}

impl Default for Reader {
    fn default() -> Self {
        Self::new()
    }
}

impl Reader {
    pub fn new() -> Self {
        let mut r = Self {
            pdh: Pdh::new(),
            buf: vec![0; 1 << 17],
            prev_cores: vec![],
            paths: HashMap::new(),
            titles: HashMap::new(),
            adapters: adapters(),
            threads: (0, Instant::now(), HashMap::new()),
            commit_room: (0, 0),
        };
        r.cores();
        r
    }

    pub fn read(&mut self) -> Raw {
        let mut missing = vec![];
        let mut mem = Mem::default();
        unsafe {
            let mut p: PERFORMANCE_INFORMATION = std::mem::zeroed();
            p.cb = size_of::<PERFORMANCE_INFORMATION>() as u32;
            if GetPerformanceInfo(&mut p, p.cb) == 0 {
                missing.push("RAM");
            }
            let pg = p.PageSize as u64;
            mem.total = p.PhysicalTotal as u64 * pg;
            mem.available = p.PhysicalAvailable as u64 * pg;
            mem.commit = p.CommitTotal as u64 * pg;
            mem.commit_limit = p.CommitLimit as u64 * pg;
            mem.nonpaged = p.KernelNonpaged as u64 * pg;
            mem.paged = p.KernelPaged as u64 * pg;
        }
        let volumes = volumes();
        // The page file settings hardly ever change.
        if self.commit_room.0 == 0 {
            self.commit_room.1 = pagefile::room(mem.total, &volumes);
        }
        self.commit_room.0 = (self.commit_room.0 + 1) % 30;
        mem.commit_room = self.commit_room.1;
        let mut foreground = 0;
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut foreground) };
        let (mut procs, front_thread) = self.processes(foreground);
        if procs.is_empty() {
            missing.push("processes");
        }
        let mut gpu = None;
        if let Some(pdh) = &self.pdh {
            unsafe { PdhCollectQueryData(pdh.query) };
            let v = |h| pdh.value(h).unwrap_or(0.0);
            if pdh.value(pdh.standby[0]).is_none() {
                missing.push("file cache");
            }
            mem.standby = pdh.standby.iter().map(|h| v(*h)).sum::<f64>() as u64;
            mem.modified = v(pdh.modified) as u64;
            mem.paged_resident = v(pdh.paged_resident) as u64;
            mem.pages_in = v(pdh.pages_in);
            gpu = self.gpu(&mut procs);
        }
        if gpu.is_none() {
            missing.push("GPU");
        }
        Raw {
            at: Instant::now(),
            mem,
            gpu,
            volumes,
            cores: self.cores(),
            procs,
            foreground,
            front_thread,
            windowed: windows::with_visible_window(),
            missing,
        }
    }

    /// Sums the counters of the card games will use: a separate card first, then the one with most memory.
    fn gpu(&mut self, procs: &mut [RawProc]) -> Option<Gpu> {
        let pdh = self.pdh.as_ref()?;
        let usage = pdh.array(pdh.vram_adapter)?;
        let known = |a: &[Adapter], l: &str| a.iter().any(|x| x.luid == l);
        // A driver restart gives the card a new LUID. Read the adapters again then.
        let seen: Vec<String> = usage.iter().filter_map(|(n, _)| Some(parse_gpu_instance(n)?.1)).collect();
        if !seen.is_empty() && !seen.iter().any(|l| known(&self.adapters, l)) || self.adapters.is_empty() {
            self.adapters = adapters();
        }
        let Adapter { luid, name, bytes: total, integrated } =
            self.adapters.iter().filter(|a| seen.contains(&a.luid)).max_by_key(|a| (!a.integrated, a.bytes))?.clone();
        let used = usage
            .iter()
            .filter(|(n, _)| parse_gpu_instance(n).is_some_and(|x| x.1 == luid))
            .map(|x| x.1)
            .sum::<f64>() as u64;
        let mut vram: HashMap<u32, f64> = HashMap::new();
        for (n, v) in pdh.array(pdh.vram_proc).unwrap_or_default() {
            if let Some((pid, l, _)) = parse_gpu_instance(&n)
                && l == luid
            {
                *vram.entry(pid).or_default() += v;
            }
        }
        // Like Task Manager: the load is the busiest engine, not the sum of them.
        let mut engines: HashMap<String, f64> = HashMap::new();
        let mut per_proc: HashMap<u32, HashMap<String, f64>> = HashMap::new();
        for (n, v) in pdh.array(pdh.engine).unwrap_or_default() {
            if let Some((pid, l, e)) = parse_gpu_instance(&n)
                && l == luid
                && v > 0.0
            {
                *engines.entry(e.clone()).or_default() += v;
                *per_proc.entry(pid).or_default().entry(e).or_default() += v;
            }
        }
        for p in procs {
            p.vram = vram.get(&p.pid).copied().unwrap_or(0.0) as u64;
            p.gpu = per_proc
                .get(&p.pid)
                .map_or(0.0, |m| m.values().copied().fold(0.0, f64::max).min(100.0) as f32);
        }
        let load = engines.values().copied().fold(0.0, f64::max).min(100.0) as f32;
        Some(Gpu { name, total, used, load, integrated })
    }

    fn cores(&mut self) -> Vec<f32> {
        let mut now = vec![CpuInfo::default(); 256];
        let mut len = 0u32;
        let ok = unsafe {
            NtQuerySystemInformation(
                SystemProcessorPerformanceInformation,
                now.as_mut_ptr() as *mut c_void,
                (now.len() * size_of::<CpuInfo>()) as u32,
                &mut len,
            )
        };
        if ok < 0 {
            return vec![];
        }
        now.truncate(len as usize / size_of::<CpuInfo>());
        let out = now
            .iter()
            .zip(&self.prev_cores)
            .map(|(a, b)| {
                // Kernel time includes idle time.
                let all = (a.kernel - b.kernel) + (a.user - b.user);
                let idle = a.idle - b.idle;
                if all <= 0 { 0.0 } else { (100.0 * (all - idle) as f32 / all as f32).clamp(0.0, 100.0) }
            })
            .collect();
        self.prev_cores = now;
        out
    }

    /// All processes, and how busy the busiest thread of `front` was since last time.
    fn processes(&mut self, front: u32) -> (Vec<RawProc>, f32) {
        let mut len = 0u32;
        loop {
            let size = (self.buf.len() * 8) as u32;
            let st = unsafe {
                NtQuerySystemInformation(
                    SystemProcessInformation,
                    self.buf.as_mut_ptr() as *mut c_void,
                    size,
                    &mut len,
                )
            };
            // STATUS_INFO_LENGTH_MISMATCH
            if st == 0xC0000004u32 as i32 && self.buf.len() < 1 << 24 {
                self.buf.resize((len as usize / 8).max(self.buf.len()) + (1 << 14), 0);
                continue;
            }
            if st < 0 {
                return (vec![], 0.0);
            }
            break;
        }
        let mut out = Vec::with_capacity(512);
        let mut busiest = 0.0;
        let mut off = 0usize;
        loop {
            let p = unsafe { &*((self.buf.as_ptr() as *const u8).add(off) as *const ProcInfo) };
            let pid = p.pid as u32;
            if pid != 0 && pid == front {
                let list = unsafe {
                    let first = (p as *const ProcInfo).add(1) as *const ThreadInfo;
                    std::slice::from_raw_parts(first, p.threads as usize)
                };
                let now: HashMap<usize, i64> = list.iter().map(|t| (t.tid, t.kernel + t.user)).collect();
                let at = Instant::now();
                if self.threads.0 == pid {
                    let ticks = at.duration_since(self.threads.1).as_secs_f64() * 1e7;
                    let most = now.iter().filter_map(|(id, t)| Some(t - self.threads.2.get(id)?)).max().unwrap_or(0);
                    busiest = (most as f64 / ticks.max(1.0) * 100.0).clamp(0.0, 100.0) as f32;
                }
                self.threads = (pid, at, now);
            }
            if pid != 0 {
                let name = if p.name_ptr.is_null() {
                    "System".into()
                } else {
                    String::from_utf16_lossy(unsafe {
                        std::slice::from_raw_parts(p.name_ptr, p.name_len as usize / 2)
                    })
                };
                let path =
                    self.paths.entry((pid, p.create)).or_insert_with(|| image_path(pid)).clone();
                let title = path.as_ref().filter(|p| !p.starts_with('\\')).and_then(|p| match self.titles.get(p) {
                    Some(t) => t.clone(),
                    None => self.titles.entry(p.clone()).or_insert_with(|| names::read(p)).clone(),
                });
                out.push(RawProc {
                    pid,
                    ppid: p.ppid as u32,
                    name,
                    path,
                    title,
                    created: p.create,
                    session: p.session,
                    cpu_time: p.user + p.kernel,
                    private_ws: p.private_ws.max(0) as u64,
                    commit: p.private_pages as u64,
                    io_bytes: (p.read_bytes + p.write_bytes).max(0) as u64,
                    vram: 0,
                    gpu: 0.0,
                });
            }
            if p.next == 0 {
                break;
            }
            off += p.next as usize;
        }
        if self.paths.len() > out.len() * 2 {
            let live: HashSet<_> =
                out.iter().map(|p| (p.pid, p.created)).collect();
            self.paths.retain(|k, _| live.contains(k));
        }
        (out, busiest)
    }
}

fn image_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return native_path(pid);
        }
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, b.as_mut_ptr(), &mut n);
        CloseHandle(h);
        (ok != 0).then(|| String::from_utf16_lossy(&b[..n as usize]))
    }
}

/// For services we may not open. Gives a path like \Device\HarddiskVolume3\...
fn native_path(pid: u32) -> Option<String> {
    #[repr(C)]
    struct Query {
        pid: usize,
        len: u16,
        max: u16,
        ptr: *mut u16,
    }
    let mut b = [0u16; 1024];
    let mut q = Query { pid: pid as usize, len: 0, max: 2048, ptr: b.as_mut_ptr() };
    let mut n = 0;
    // 88 = SystemProcessIdInformation
    let st = unsafe {
        NtQuerySystemInformation(88, (&raw mut q).cast(), size_of::<Query>() as u32, &mut n)
    };
    (st >= 0 && q.len > 0).then(|| String::from_utf16_lossy(&b[..q.len as usize / 2]))
}

pub fn volumes() -> Vec<Volume> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let letter = (b'A' + i) as char;
            let root = wide(&format!("{letter}:\\"));
            unsafe {
                // 3 = DRIVE_FIXED
                if GetDriveTypeW(root.as_ptr()) != 3 {
                    return None;
                }
                // Google Drive and the like pose as fixed disks, but hold no space of their own.
                let mut dev = [0u16; 260];
                QueryDosDeviceW(wide(&format!("{letter}:")).as_ptr(), dev.as_mut_ptr(), 260);
                if !from_wide(&dev).starts_with("\\Device\\HarddiskVolume") {
                    return None;
                }
                let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
                if GetDiskFreeSpaceExW(root.as_ptr(), &mut avail, &mut total, &mut free) == 0 {
                    return None;
                }
                let mut label = [0u16; 64];
                GetVolumeInformationW(
                    root.as_ptr(),
                    label.as_mut_ptr(),
                    64,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    0,
                );
                Some(Volume { letter, label: from_wide(&label), total, free })
            }
        })
        .collect()
}

pub(crate) fn registry_text(root: windows_sys::Win32::System::Registry::HKEY, path: &str, name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RRF_RT_REG_SZ, RegGetValueW};
    let (mut b, mut n) = ([0u16; 1024], 2048u32);
    let r = unsafe {
        RegGetValueW(root, wide(path).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), b.as_mut_ptr().cast(), &mut n)
    };
    (r == 0).then(|| from_wide(&b))
}

pub(crate) fn registry_keys(root: windows_sys::Win32::System::Registry::HKEY, path: &str) -> Vec<String> {
    use windows_sys::Win32::System::Registry::{HKEY, KEY_READ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW};
    let mut out = vec![];
    unsafe {
        let mut k: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(root, wide(path).as_ptr(), 0, KEY_READ, &mut k) != 0 {
            return out;
        }
        for i in 0..2000 {
            let (mut b, mut n) = ([0u16; 256], 256u32);
            if RegEnumKeyExW(k, i, b.as_mut_ptr(), &mut n, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                break;
            }
            out.push(from_wide(&b));
        }
        RegCloseKey(k);
    }
    out
}

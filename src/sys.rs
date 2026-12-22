//! Leser målinger fra Windows. Alt her er rene leseoperasjoner uten admin.

use std::collections::HashMap;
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

/// Starten av SYSTEM_PROCESS_INFORMATION på x64. Trådlisten som følger brukes ikke.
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
    /// Sider lest fra disk per sekund. Høyt tall over tid betyr reelt minnepress.
    pub pages_in: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Gpu {
    pub name: String,
    pub total: u64,
    pub used: u64,
    pub load: f32,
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
    /// Målere som ikke svarte. Vises i appen i stedet for å gi stille nuller.
    pub missing: Vec<&'static str>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn from_wide(b: &[u16]) -> String {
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
            // Engelske tellernavn virker uansett språk i Windows.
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

fn adapters() -> Vec<(String, String, u64)> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    let mut out = vec![];
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        let mut i = 0;
        while let Ok(a) = f.EnumAdapters1(i) {
            i += 1;
            if let Ok(d) = a.GetDesc1() {
                let luid =
                    format!("0x{:08x}_0x{:08x}", d.AdapterLuid.HighPart, d.AdapterLuid.LowPart);
                out.push((luid, from_wide(&d.Description), d.DedicatedVideoMemory as u64));
            }
        }
    }
    out
}

pub struct Reader {
    pdh: Option<Pdh>,
    buf: Vec<u64>,
    prev_cores: Vec<CpuInfo>,
    paths: HashMap<(u32, i64), Option<String>>,
    adapters: Vec<(String, String, u64)>,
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
            adapters: adapters(),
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
                missing.push("minne");
            }
            let pg = p.PageSize as u64;
            mem.total = p.PhysicalTotal as u64 * pg;
            mem.available = p.PhysicalAvailable as u64 * pg;
            mem.commit = p.CommitTotal as u64 * pg;
            mem.commit_limit = p.CommitLimit as u64 * pg;
            mem.nonpaged = p.KernelNonpaged as u64 * pg;
            mem.paged = p.KernelPaged as u64 * pg;
        }
        let mut procs = self.processes();
        if procs.is_empty() {
            missing.push("prosesser");
        }
        let mut gpu = None;
        if let Some(pdh) = &self.pdh {
            unsafe { PdhCollectQueryData(pdh.query) };
            let v = |h| pdh.value(h).unwrap_or(0.0);
            if pdh.value(pdh.standby[0]).is_none() {
                missing.push("filbuffer");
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
        let mut foreground = 0;
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut foreground) };
        Raw {
            at: Instant::now(),
            mem,
            gpu,
            volumes: volumes(),
            cores: self.cores(),
            procs,
            foreground,
            missing,
        }
    }

    /// Slår sammen GPU-tellerne for skjermkortet med mest eget minne.
    fn gpu(&mut self, procs: &mut [RawProc]) -> Option<Gpu> {
        let pdh = self.pdh.as_ref()?;
        let usage = pdh.array(pdh.vram_adapter)?;
        let known = |a: &[(String, String, u64)], l: &str| a.iter().any(|x| x.0 == l);
        // Etter driverrestart får kortet ny LUID. Les adapterne på nytt da.
        if usage
            .iter()
            .filter_map(|(n, _)| parse_gpu_instance(n))
            .any(|(_, l, _)| !known(&self.adapters, &l))
        {
            self.adapters = adapters();
        }
        let (luid, name, total) = self.adapters.iter().max_by_key(|a| a.2)?.clone();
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
        // Som Oppgavebehandling: lasten er den travleste motoren, ikke summen av alle.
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
        Some(Gpu { name, total, used, load })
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
                // Kjernetid inkluderer tomgang.
                let all = (a.kernel - b.kernel) + (a.user - b.user);
                let idle = a.idle - b.idle;
                if all <= 0 { 0.0 } else { (100.0 * (all - idle) as f32 / all as f32).clamp(0.0, 100.0) }
            })
            .collect();
        self.prev_cores = now;
        out
    }

    fn processes(&mut self) -> Vec<RawProc> {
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
                return vec![];
            }
            break;
        }
        let mut out = Vec::with_capacity(512);
        let mut off = 0usize;
        loop {
            let p = unsafe { &*((self.buf.as_ptr() as *const u8).add(off) as *const ProcInfo) };
            let pid = p.pid as u32;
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
                out.push(RawProc {
                    pid,
                    ppid: p.ppid as u32,
                    name,
                    path,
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
            let live: std::collections::HashSet<_> =
                out.iter().map(|p| (p.pid, p.created)).collect();
            self.paths.retain(|k, _| live.contains(k));
        }
        out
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

/// For tjenester vi ikke får åpne. Gir sti på formen \Device\HarddiskVolume3\...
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
                // Google Drive og lignende gir seg ut for å være faste disker, men har ingen egen plass å rydde.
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

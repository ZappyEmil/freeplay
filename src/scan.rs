//! Read-only disk scan. Reads folder listings only, never opens a file.

use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};

use crate::i18n::t;

/// Single files above this size are shown by name.
const BIG: u64 = 16 << 20;
/// Smaller folders are folded into their parent, so the result stays small in memory.
const SMALL_DIR: u64 = 1 << 20;

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub name: String,
    pub parent: u32,
    pub children: Vec<u32>,
    pub big: Vec<(String, u64)>,
    big_ids: Vec<u64>,
    /// Everything inside, subfolders included. Actual space on disk.
    pub bytes: u64,
    pub files: u64,
    /// Latest change (FILETIME) anywhere below.
    pub newest: i64,
    marks: u8,
    pub hit: Option<u32>,
}

const CARGO: u8 = 1;
const PACKAGE: u8 = 2;
const CACHETAG: u8 = 4;
const UPROJECT: u8 = 8;
const RUSTC: u8 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Built or downloaded again when needed.
    Rebuild,
    /// May be valuable. The user has to look.
    Review,
    /// Belongs to Windows. Explained, never suggested.
    System,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub node: Option<u32>,
    pub path: String,
    pub what: What,
    pub project: Option<String>,
    pub bytes: u64,
    pub newest: i64,
}

impl Hit {
    pub fn title(&self) -> String {
        match &self.project {
            Some(p) => crate::tf!("{} i {p}", "{} in {p}", self.what.title()),
            None => self.what.title().into(),
        }
    }
}

#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub denied: AtomicU64,
    pub stop: AtomicBool,
}

#[derive(Clone, Debug)]
pub struct Tree {
    pub root: PathBuf,
    pub nodes: Vec<Node>,
    pub hits: Vec<Hit>,
    pub denied: u64,
    pub links: u64,
    pub cloud: u64,
    pub hardlinks: u64,
    pub secs: f64,
    pub stopped: bool,
}

impl Tree {
    pub fn path(&self, mut i: u32) -> PathBuf {
        let mut parts = vec![];
        while i != 0 {
            parts.push(&self.nodes[i as usize].name);
            i = self.nodes[i as usize].parent;
        }
        let mut p = self.root.clone();
        p.extend(parts.into_iter().rev());
        p
    }
    pub fn letter(&self) -> char {
        self.root.to_string_lossy().chars().next().unwrap_or('?').to_ascii_uppercase()
    }
    pub fn is_volume(&self) -> bool {
        self.root.parent().is_none()
    }
}

/// File ids are already well spread, so a cheap hash will do.
#[derive(Default)]
struct IdHash(u64);
impl Hasher for IdHash {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, b: &[u8]) {
        for c in b {
            self.0 = self.0.rotate_left(8) ^ *c as u64;
        }
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0 ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}
/// Owner of a file with several names: lowest rank wins, whatever order the threads read in.
struct Owner {
    rank: u64,
    node: u32,
    size: u64,
}
type Ids = HashMap<u64, Owner, BuildHasherDefault<IdHash>>;

/// Stores that other folders borrow files from only own what nobody else uses.
fn rank(path: &Path) -> u64 {
    let p = path.to_string_lossy().to_lowercase();
    let store = p.contains("\\winsxs") || p.contains(".pnpm-store") || p.contains("\\uv\\cache") || p.contains("\\pnpm\\store");
    let mut h = IdHash::default();
    h.write(p.as_bytes());
    for c in p.as_bytes().chunks(8) {
        h.write_u64(c.iter().fold(0, |a, b| a << 8 | *b as u64));
    }
    h.finish() >> 1 | (store as u64) << 63
}

struct Shared {
    queue: Mutex<(VecDeque<(u32, PathBuf)>, usize)>,
    wake: Condvar,
    nodes: Mutex<Vec<Node>>,
    seen: [Mutex<Ids>; 16],
    links: AtomicU64,
    cloud: AtomicU64,
    hard: AtomicU64,
}

/// `gentle` keeps out of the way of a running game: two threads at Windows background priority.
pub fn scan(root: &Path, progress: &Arc<Progress>, gpu: &str, gentle: bool) -> Result<Tree, String> {
    let begun = Instant::now();
    if !root.is_absolute() {
        return Err(t("Oppgi en full sti, for eksempel C:\\Prosjekter.", "Give a full path, such as C:\\Projects.").into());
    }
    // \\?\ paths take neither forward slashes nor "..", so the path is cleaned first.
    let root = &std::path::absolute(root).map_err(|e| e.to_string())?;
    // Check the root first, so a wrong path gives an error and not an empty disk.
    std::fs::read_dir(root).map_err(|e| crate::tf!("Kan ikke lese {}: {e}", "Cannot read {}: {e}", root.display()))?;
    let sh = Shared {
        queue: Mutex::new((VecDeque::from([(0, root.to_path_buf())]), 1)),
        wake: Condvar::new(),
        nodes: Mutex::new(vec![Node { name: root.display().to_string(), ..Default::default() }]),
        seen: Default::default(),
        links: AtomicU64::new(0),
        cloud: AtomicU64::new(0),
        hard: AtomicU64::new(0),
    };
    let threads = if gentle { 2 } else { std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(2, 8) };
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                if gentle {
                    // Lowers processor, disk and memory priority for this thread alone.
                    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
                }
                worker(&sh, progress)
            });
        }
    });
    let mut nodes = sh.nodes.into_inner().unwrap();
    let seen = sh.seen.map(|m| m.into_inner().unwrap());
    for o in seen.iter().flat_map(|m| m.values()) {
        nodes[o.node as usize].bytes += o.size;
    }
    for (i, n) in nodes.iter_mut().enumerate() {
        let mut had = vec![];
        let ids = std::mem::take(&mut n.big_ids);
        let mut ids = ids.into_iter();
        n.big.retain(|_| {
            let id = ids.next().unwrap_or(0);
            let mine = seen[(id % 16) as usize].get(&id).is_some_and(|o| o.node == i as u32) && !had.contains(&id);
            had.push(id);
            mine
        });
    }
    drop(seen);
    let nodes = finish(nodes);
    let mut tree = Tree {
        root: root.to_path_buf(),
        nodes,
        hits: vec![],
        denied: progress.denied.load(Relaxed),
        links: sh.links.into_inner(),
        cloud: sh.cloud.into_inner(),
        hardlinks: sh.hard.into_inner(),
        secs: 0.0,
        stopped: progress.stop.load(Relaxed),
    };
    classify(&mut tree, gpu);
    tree.secs = begun.elapsed().as_secs_f64();
    Ok(tree)
}

fn worker(sh: &Shared, pr: &Progress) {
    let mut buf = vec![0u64; 1 << 14];
    loop {
        let (id, path) = {
            let mut q = sh.queue.lock().unwrap();
            loop {
                if q.1 == 0 || pr.stop.load(Relaxed) {
                    sh.wake.notify_all();
                    return;
                }
                if let Some(j) = q.0.pop_back() {
                    break j;
                }
                q = sh.wake.wait(q).unwrap();
            }
        };
        let mut dirs = vec![];
        let mut node = Node::default();
        // While reading, bytes is only what was new, for the progress display.
        if !list(&path, &mut buf, sh, pr, &mut node, &mut dirs, (id, rank(&path))) {
            pr.denied.fetch_add(1, Relaxed);
        }
        pr.files.fetch_add(node.files, Relaxed);
        pr.bytes.fetch_add(node.bytes, Relaxed);
        let first = {
            let mut all = sh.nodes.lock().unwrap();
            let first = all.len() as u32;
            let me = &mut all[id as usize];
            (me.files, me.marks, me.big, me.big_ids) = (node.files, node.marks, node.big, node.big_ids);
            me.newest = me.newest.max(node.newest);
            all.extend(dirs.iter().map(|n| Node { name: n.clone(), parent: id, ..Default::default() }));
            first
        };
        let mut q = sh.queue.lock().unwrap();
        q.1 += dirs.len();
        q.1 -= 1;
        for (i, n) in dirs.into_iter().enumerate() {
            q.0.push_back((first + i as u32, path.join(n)));
        }
        drop(q);
        sh.wake.notify_all();
    }
}

fn list(path: &Path, buf: &mut [u64], sh: &Shared, pr: &Progress, node: &mut Node, dirs: &mut Vec<String>, me: (u32, u64)) -> bool {
    // \\?\ lets deep folders past 260 characters be read too.
    // Network paths, and paths that already have the prefix, are used as they are.
    let mut w: Vec<u16> = vec![];
    if !path.as_os_str().as_encoded_bytes().starts_with(br"\\") {
        w.extend(r"\\?\".encode_utf16());
    }
    w.extend(path.as_os_str().encode_wide());
    w.push(0);
    unsafe {
        let h = CreateFileW(
            w.as_ptr(),
            FILE_LIST_DIRECTORY,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut ok = true;
        loop {
            let bytes = std::mem::size_of_val(buf) as u32;
            if GetFileInformationByHandleEx(h, FileIdExtdDirectoryInfo, buf.as_mut_ptr().cast(), bytes) == 0 {
                ok = GetLastError() == 18; // ERROR_NO_MORE_FILES
                break;
            }
            let base = buf.as_ptr() as *const u8;
            let mut off = 0usize;
            loop {
                let e = &*(base.add(off) as *const FILE_ID_EXTD_DIR_INFO);
                let name = std::slice::from_raw_parts(e.FileName.as_ptr(), e.FileNameLength as usize / 2);
                entry(e, name, sh, node, dirs, me);
                if e.NextEntryOffset == 0 {
                    break;
                }
                off += e.NextEntryOffset as usize;
            }
            if pr.stop.load(Relaxed) {
                break;
            }
        }
        CloseHandle(h);
        ok
    }
}

fn entry(e: &FILE_ID_EXTD_DIR_INFO, raw: &[u16], sh: &Shared, node: &mut Node, dirs: &mut Vec<String>, me: (u32, u64)) {
    let is = |a: u32| e.FileAttributes & a != 0;
    if raw == [46] || raw == [46, 46] {
        return;
    }
    let name = String::from_utf16_lossy(raw);
    if is(FILE_ATTRIBUTE_DIRECTORY) {
        // Links point to something counted elsewhere, and can go in circles.
        // Cloud folders are reparse points too, but do live on this disk.
        let cloud = e.ReparsePointTag & 0xFFFF_0FFF == 0x9000_001A;
        if is(FILE_ATTRIBUTE_REPARSE_POINT) && !cloud {
            sh.links.fetch_add(1, Relaxed);
        } else if is(FILE_ATTRIBUTE_RECALL_ON_OPEN) {
            // Opening the folder would fetch its listing from the cloud.
            sh.cloud.fetch_add(1, Relaxed);
        } else {
            dirs.push(name);
        }
        return;
    }
    if is(FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) {
        sh.cloud.fetch_add(1, Relaxed);
    }
    node.marks |= mark(&name);
    node.files += 1;
    node.newest = node.newest.max(e.LastWriteTime);
    let size = e.AllocationSize.max(0) as u64;
    if size == 0 {
        return;
    }
    let id = u64::from_le_bytes(e.FileId.Identifier[..8].try_into().unwrap())
        ^ u64::from_le_bytes(e.FileId.Identifier[8..].try_into().unwrap()).rotate_left(32);
    // One file can have several names (pnpm, WinSxS). It takes space only once.
    if size >= BIG {
        node.big.push((name, size));
        node.big_ids.push(id);
    }
    match sh.seen[(id % 16) as usize].lock().unwrap().entry(id) {
        std::collections::hash_map::Entry::Vacant(v) => {
            v.insert(Owner { rank: me.1, node: me.0, size });
            node.bytes += size;
        }
        std::collections::hash_map::Entry::Occupied(mut o) => {
            sh.hard.fetch_add(1, Relaxed);
            if me.1 < o.get().rank {
                (o.get_mut().rank, o.get_mut().node) = (me.1, me.0);
            }
        }
    }
}

/// Sums upwards and drops small folders. Children always have a higher number than their parent.
fn finish(mut n: Vec<Node>) -> Vec<Node> {
    for i in (1..n.len()).rev() {
        let (b, f, t, p) = (n[i].bytes, n[i].files, n[i].newest, n[i].parent as usize);
        n[p].bytes += b;
        n[p].files += f;
        n[p].newest = n[p].newest.max(t);
    }
    let mut map = vec![u32::MAX; n.len()];
    let mut out: Vec<Node> = vec![];
    for (i, mut x) in n.into_iter().enumerate() {
        if i > 0 {
            let up = map[x.parent as usize];
            if up == u32::MAX || x.bytes < SMALL_DIR {
                continue;
            }
            x.parent = up;
            let id = out.len() as u32;
            out[up as usize].children.push(id);
        }
        map[i] = out.len() as u32;
        x.big.sort_by_key(|b| std::cmp::Reverse(b.1));
        out.push(x);
    }
    for i in 0..out.len() {
        let mut c = std::mem::take(&mut out[i].children);
        c.sort_by_key(|k| std::cmp::Reverse(out[*k as usize].bytes));
        out[i].children = c;
    }
    out
}

/// What a folder or file is, when Spillrom recognises it. Everything the user reads about it is here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum What {
    NodeModules,
    RustTarget,
    WebBuild,
    UnrealCache,
    UnrealBuild,
    PythonEnv,
    PnpmStore,
    NpmCache,
    PackageCache,
    CrashDumps,
    SteamShaders,
    Shaders,
    /// Made for a make of graphics card that is no longer in the machine.
    OldCardShaders,
    Temp,
    RecycleBin,
    OldWindows,
    Components,
    Updates,
    Downloads,
    PageFile,
    Hibernation,
    SwapFile,
    Installer,
}

/// The way to free the space. Spillrom only ever does the first one itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Recycle,
    /// Settings > Storage, which knows what Windows can spare.
    Settings,
    Bin,
    Folder,
    Command(&'static str),
    None,
}

impl What {
    pub fn class(self) -> Class {
        use What::*;
        match self {
            NodeModules | RustTarget | WebBuild | UnrealCache | UnrealBuild | PnpmStore | NpmCache | PackageCache | OldCardShaders => Class::Rebuild,
            Components | PageFile | SwapFile => Class::System,
            _ => Class::Review,
        }
    }

    pub fn title(self) -> &'static str {
        use What::*;
        match self {
            NodeModules => "node_modules",
            RustTarget => t("Rust-byggefiler", "Rust build files"),
            WebBuild => t("Byggecache for nettprosjekt", "Web build cache"),
            UnrealCache => t("Unreal-cache", "Unreal cache"),
            UnrealBuild => t("Unreal-mellomfiler", "Unreal build files"),
            PythonEnv => t("Python-miljø", "Python environment"),
            PnpmStore => t("pnpm-lager", "pnpm store"),
            NpmCache => "npm-cache",
            PackageCache => t("Pakkecache", "Package cache"),
            CrashDumps => t("Krasjdumper", "Crash dumps"),
            SteamShaders => t("Shadercache fra Steam", "Steam shader cache"),
            Shaders => t("Shadercache", "Shader cache"),
            OldCardShaders => t("Shadercache fra et annet kort", "Shader cache from another card"),
            Temp => t("Midlertidige filer", "Temporary files"),
            RecycleBin => t("Papirkurven", "Recycle Bin"),
            OldWindows => t("Tidligere Windows", "Previous Windows"),
            Components => t("Windows-komponenter", "Windows components"),
            Updates => t("Nedlastede oppdateringer", "Downloaded updates"),
            Downloads => t("Nedlastinger", "Downloads"),
            PageFile => t("Sidefil", "Page file"),
            Hibernation => t("Dvalefil", "Hibernation file"),
            SwapFile => t("Vekslefil", "Swap file"),
            Installer => t("Nedlastet pakke", "Downloaded package"),
        }
    }

    /// Named after the project it belongs to.
    fn in_project(self) -> bool {
        use What::*;
        matches!(self, NodeModules | RustTarget | WebBuild | UnrealCache | UnrealBuild | PythonEnv)
    }

    /// What it costs to be without it.
    pub fn note(self) -> &'static str {
        use What::*;
        match self {
            NodeModules => t("Prosjektet virker ikke før pakkene er installert igjen.", "The project will not run until its packages are installed again."),
            RustTarget | WebBuild | UnrealBuild => t("Neste bygg tar lengre tid.", "The next build takes longer."),
            UnrealCache => t("Unreal må lage shadere og avledede data igjen. Det kan ta timer.", "Unreal has to make shaders and derived data again. That can take hours."),
            PythonEnv => t("Pakker du har installert for hånd, kan mangle i kravfilen.", "Packages you installed by hand may be missing from the requirements file."),
            PnpmStore => t("Pakker lastes ned igjen ved behov. Det prosjektene bruker, frigjøres ikke.", "Packages are downloaded again when needed. What your projects use is not freed."),
            NpmCache | PackageCache => t("Pakker lastes ned igjen ved behov.", "Packages are downloaded again when needed."),
            CrashDumps => t("Nyttige hvis du feilsøker et program som krasjer.", "Useful if you are looking into a program that crashes."),
            SteamShaders | Shaders => t("Spill kan hakke til shaderne er laget igjen. La den ligge hvis du ikke trenger plassen.", "Games may stutter until the shaders are made again. Leave it unless you need the space."),
            OldCardShaders => t("Laget for et NVIDIA-kort. Denne PC-en bruker AMD, så den gir trolig ingen nytte.", "Made for an NVIDIA card. This PC uses AMD, so it is probably of no use."),
            Temp => t("Programmer som er åpne, kan bruke filer her akkurat nå.", "Programs that are open may be using files here right now."),
            RecycleBin => t("Filene forsvinner for godt når du tømmer den.", "The files are gone for good once you empty it."),
            OldWindows => t("Du kan ikke lenger gå tilbake til forrige versjon.", "You can no longer go back to the previous version."),
            Components => t("Windows trenger denne mappen. Filer den deler med resten av Windows, er talt der de brukes.", "Windows needs this folder. Files it shares with the rest of Windows are counted where they are used."),
            Updates => t("Windows laster ned det som trengs igjen.", "Windows downloads whatever it needs again."),
            Downloads => t("Kan inneholde filer du ikke har andre steder.", "May hold files you have nowhere else."),
            PageFile => t("Gir programmer plass utover RAM. En for liten sidefil får spill til å krasje.", "Gives programs room beyond RAM. Too small a page file makes games crash."),
            Hibernation => t("Du mister dvale og hurtigstart. Vanlig hvilemodus virker fortsatt.", "You lose hibernation and fast startup. Ordinary sleep still works."),
            SwapFile => t("Brukes av Windows-apper.", "Used by Windows apps."),
            Installer => t("Sjekk først at innholdet er pakket ut eller installert.", "First check that the contents are unpacked or installed."),
        }
    }

    /// How to get it back.
    pub fn undo(self) -> &'static str {
        use What::*;
        match self {
            NodeModules => t("Kjør prosjektets installasjon, for eksempel npm install.", "Run the project's install step, such as npm install."),
            RustTarget | WebBuild | UnrealBuild => t("Bygg prosjektet på nytt.", "Build the project again."),
            UnrealCache => t("Åpne prosjektet på nytt.", "Open the project again."),
            PythonEnv => t("Lag miljøet på nytt fra kravfilen.", "Make the environment again from the requirements file."),
            PnpmStore => t("Kjør pnpm install.", "Run pnpm install."),
            NpmCache | PackageCache | Updates => t("Skjer av seg selv.", "Happens by itself."),
            SteamShaders | Shaders => t("Lages igjen mens du spiller.", "Made again while you play."),
            OldCardShaders => t("Lages igjen hvis du setter inn et NVIDIA-kort.", "Made again if you fit an NVIDIA card."),
            Hibernation => t("Kjør powercfg /h on som administrator.", "Run powercfg /h on as administrator."),
            Installer => t("Last ned på nytt.", "Download it again."),
            CrashDumps | Temp | RecycleBin | OldWindows | Downloads => t("Kan ikke gjenskapes.", "Cannot be recreated."),
            Components | PageFile | SwapFile => "",
        }
    }

    pub fn route(self) -> Route {
        use What::*;
        match self {
            NodeModules | RustTarget | WebBuild | UnrealCache | UnrealBuild | NpmCache | PackageCache => Route::Recycle,
            PnpmStore => Route::Command("pnpm store prune"),
            Hibernation => Route::Command("powercfg /h off"),
            Temp | OldWindows | Updates | Shaders => Route::Settings,
            RecycleBin => Route::Bin,
            PythonEnv | CrashDumps | SteamShaders | OldCardShaders | Downloads | Installer => Route::Folder,
            Components | PageFile | SwapFile => Route::None,
        }
    }
}

/// Recognises folders by path and by what lies next to them. A name alone is never enough when
/// the name is an ordinary word.
fn match_dir(path: &str, name: &str, own: u8, parent: u8) -> Option<What> {
    let ends = |s: &str| path.ends_with(s);
    Some(match name {
        "node_modules" => What::NodeModules,
        "target" if own & CACHETAG != 0 && parent & CARGO != 0 || own & RUSTC != 0 => What::RustTarget,
        ".next" | ".nuxt" | ".turbo" | ".parcel-cache" if parent & PACKAGE != 0 => What::WebBuild,
        "deriveddatacache" if parent & UPROJECT != 0 || ends("\\unrealengine\\common\\deriveddatacache") => What::UnrealCache,
        "intermediate" if parent & UPROJECT != 0 => What::UnrealBuild,
        ".venv" | "venv" => What::PythonEnv,
        ".pnpm-store" => What::PnpmStore,
        "store" if ends("\\pnpm\\store") => What::PnpmStore,
        "npm-cache" => What::NpmCache,
        "crashdumps" => What::CrashDumps,
        "shadercache" if path.contains("\\steamapps\\") => What::SteamShaders,
        "dxcache" | "dxccache" | "vkcache" | "d3dscache" => What::Shaders,
        "cache" if ends("\\pip\\cache") || ends("\\uv\\cache") || ends("\\yarn\\cache") => What::PackageCache,
        "temp" if ends("\\appdata\\local\\temp") => What::Temp,
        "$recycle.bin" => What::RecycleBin,
        "windows.old" => What::OldWindows,
        "winsxs" => What::Components,
        "download" if ends("\\softwaredistribution\\download") => What::Updates,
        "downloads" if path.matches('\\').count() == 3 && path.contains(":\\users\\") => What::Downloads,
        _ => return None,
    })
}

fn match_file(path: &str) -> Option<What> {
    let name = path.rsplit('\\').next()?;
    Some(match name {
        "pagefile.sys" => What::PageFile,
        "hiberfil.sys" => What::Hibernation,
        "swapfile.sys" => What::SwapFile,
        n if [".iso", ".zip", ".7z", ".rar", ".exe", ".msi"].iter().any(|x| n.ends_with(x)) && path.contains("\\downloads\\") => What::Installer,
        _ => return None,
    })
}

fn mark(name: &str) -> u8 {
    match name.to_ascii_lowercase().as_str() {
        "cargo.toml" => CARGO,
        "package.json" => PACKAGE,
        "cachedir.tag" => CACHETAG,
        ".rustc_info.json" => RUSTC,
        n if n.ends_with(".uproject") => UPROJECT,
        _ => 0,
    }
}

/// Looks at a folder on disk now, with the same rules as the scan.
pub fn rebuildable(p: &Path) -> Option<What> {
    let marks = |d: &Path| {
        let names = std::fs::read_dir(d).into_iter().flatten().flatten();
        names.fold(0, |m, e| m | mark(&e.file_name().to_string_lossy()))
    };
    let low = p.to_string_lossy().to_lowercase();
    match_dir(&low, low.rsplit('\\').next()?, marks(p), marks(p.parent()?))
}

/// The topmost match wins, so the same space is never counted twice.
fn classify(t: &mut Tree, gpu: &str) {
    let amd = gpu.contains("Radeon") || gpu.contains("AMD");
    let mut hits: Vec<Hit> = vec![];
    let mut stack = vec![(0u32, t.root.to_string_lossy().trim_end_matches('\\').to_string())];
    while let Some((i, path)) = stack.pop() {
        let low = path.to_lowercase();
        let n = &t.nodes[i as usize];
        let what = if i == 0 {
            None
        } else {
            match match_dir(&low, &n.name.to_lowercase(), n.marks, t.nodes[n.parent as usize].marks) {
                Some(What::Shaders) if amd && low.contains("\\nvidia\\") => Some(What::OldCardShaders),
                w => w,
            }
        };
        if let Some(what) = what.filter(|_| n.bytes >= 50 << 20 || cfg!(test)) {
            let project = what.in_project().then(|| t.nodes[n.parent as usize].name.trim_end_matches('\\').to_string());
            let id = hits.len() as u32;
            hits.push(Hit { node: Some(i), path: path.clone(), what, project, bytes: n.bytes, newest: n.newest });
            t.nodes[i as usize].hit = Some(id);
            continue;
        }
        for (f, b) in &n.big {
            let p = format!("{path}\\{f}");
            if let Some(what) = match_file(&p.to_lowercase()) {
                hits.push(Hit { node: None, path: p, what, project: None, bytes: *b, newest: 0 });
            }
        }
        for c in &n.children {
            stack.push((*c, format!("{path}\\{}", t.nodes[*c as usize].name)));
        }
    }
    // Sort by size, then point the folders at their new places.
    hits.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    for (id, h) in hits.iter().enumerate() {
        if let Some(n) = h.node {
            t.nodes[n as usize].hit = Some(id as u32);
        }
    }
    t.hits = hits;
}

/// One folder of a made-up disk: path below the root, bytes, files, days since last change, and
/// the names of files that identify it.
pub type Made = (&'static str, u64, u64, u64, &'static [&'static str]);

/// A tree without a disk behind it, for the demo and the tests.
pub fn synthetic(root: &str, items: &[Made], gpu: &str) -> Tree {
    let now = (crate::fmt::unix_now() as i64 + 11_644_473_600) * 10_000_000;
    let mut nodes = vec![Node { name: root.into(), ..Default::default() }];
    for (path, bytes, files, days, names) in items {
        let mut at = 0u32;
        for part in path.split('\\') {
            let found = nodes.iter().position(|n| n.parent == at && n.name == part).filter(|i| *i > 0);
            at = found.unwrap_or_else(|| {
                nodes.push(Node { name: part.into(), parent: at, ..Default::default() });
                nodes.len() - 1
            }) as u32;
        }
        let n = &mut nodes[at as usize];
        (n.bytes, n.files, n.newest) = (n.bytes + bytes, n.files + files, now - *days as i64 * 864_000_000_000);
        for f in *names {
            n.marks |= mark(f);
            if mark(f) == 0 {
                n.big.push(((*f).into(), *bytes));
            }
        }
    }
    let mut t = Tree { root: root.into(), nodes: finish(nodes), hits: vec![], denied: 0, links: 0, cloud: 0, hardlinks: 0, secs: 2.1, stopped: false };
    classify(&mut t, gpu);
    t
}

/// Whole days since a FILETIME.
pub fn days_since(ft: i64) -> Option<u64> {
    if ft <= 0 {
        return None;
    }
    let unix = ft / 10_000_000 - 11_644_473_600;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some(((now - unix).max(0) / 86400) as u64)
}

// ---- Reference for "what has grown since last time" ----

pub type Reference = std::collections::BTreeMap<String, u64>;

pub fn reference(t: &Tree) -> Reference {
    (0..t.nodes.len() as u32)
        .filter(|i| t.nodes[*i as usize].bytes >= 50 << 20 || *i == 0)
        .map(|i| (t.path(i).to_string_lossy().to_lowercase(), t.nodes[i as usize].bytes))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Made-up folders under target/. They are left there, so the tests need no code that deletes.
    fn dir(name: &str) -> PathBuf {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/testdata").join(format!("{name}-{}", std::process::id()));
        fs::create_dir_all(&p).unwrap();
        p
    }
    fn file(p: PathBuf, kb: usize) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![7u8; kb * 1024]).unwrap();
    }
    fn run(p: &Path) -> Tree {
        scan(p, &Default::default(), "AMD Radeon", true).unwrap()
    }
    fn size(t: &Tree, name: &str) -> u64 {
        t.nodes.iter().filter(|n| n.name == name).map(|n| n.bytes).sum()
    }

    #[test]
    fn sums_nested_folders() {
        let d = dir("sum");
        file(d.join("a/b/stor.bin"), 2048);
        file(d.join("a/liten.bin"), 1024);
        file(d.join("rot.bin"), 512);
        let t = run(&d);
        assert_eq!(t.nodes[0].bytes, (2048 + 1024 + 512) * 1024);
        assert_eq!(t.nodes[0].files, 3);
        assert_eq!(size(&t, "a"), 3072 * 1024);
        assert_eq!(t.denied, 0);
        // Forward slashes and ".." must give the same answer.
        let odd = PathBuf::from(format!("{}/a/..", d.display()).replace('\\', "/"));
        assert_eq!(run(&odd).nodes[0].bytes, t.nodes[0].bytes);
    }

    #[test]
    fn hard_links_count_once_and_belong_to_the_user_of_a_store() {
        let d = dir("lenker");
        file(d.join(".pnpm-store/x/pakke.bin"), 4096);
        fs::create_dir_all(d.join("prosjekt/lib")).unwrap();
        let _ = fs::hard_link(d.join(".pnpm-store/x/pakke.bin"), d.join("prosjekt/lib/pakke.bin"));
        for _ in 0..5 {
            let t = run(&d);
            assert_eq!(t.nodes[0].bytes, 4096 * 1024);
            assert_eq!(size(&t, "prosjekt"), 4096 * 1024);
            assert_eq!(size(&t, ".pnpm-store"), 0);
            assert_eq!(t.hardlinks, 1);
        }
    }

    #[test]
    fn recognises_rebuildable_folders_only_with_evidence() {
        let d = dir("funn");
        file(d.join("rust/Cargo.toml"), 1);
        file(d.join("rust/target/a.bin"), 2048);
        file(d.join("rust/target/.rustc_info.json"), 1);
        file(d.join("annet/Cargo.toml"), 1);
        file(d.join("annet/target/kart.bin"), 2048);
        file(d.join("bilder/target/a.bin"), 2048);
        file(d.join("web/node_modules/p/node_modules/q.bin"), 2048);
        file(d.join("NVIDIA/DXCache/c.bin"), 2048);
        let t = run(&d);
        let has = |end: &str| t.hits.iter().find(|h| h.path.ends_with(end));
        assert_eq!(has("rust\\target").unwrap().what, What::RustTarget);
        assert_eq!(rebuildable(&d.join("rust").join("target")), Some(What::RustTarget));
        assert_eq!(rebuildable(&d.join("bilder").join("target")), None);
        assert!(has("annet\\target").is_none(), "Cargo.toml alone does not prove what target is");
        assert!(has("bilder\\target").is_none(), "an ordinary folder called target is not build files");
        // Nested node_modules must not be counted twice.
        assert_eq!(t.hits.iter().filter(|h| h.path.contains("node_modules")).count(), 1);
        assert_eq!(has("DXCache").unwrap().what, What::OldCardShaders);
    }

    #[test]
    fn stops_and_reports_bad_paths() {
        assert!(scan(Path::new(r"C:\finnes\ikke\her"), &Default::default(), "", false).is_err());
        assert!(scan(Path::new("relativ"), &Default::default(), "", false).is_err());
        let p = Arc::new(Progress::default());
        p.stop.store(true, Relaxed);
        assert!(scan(&dir("stopp"), &p, "", false).unwrap().stopped);
    }

    #[test]
    fn handles_paths_over_260_characters() {
        let d = dir("lang");
        let deep = (0..12).fold(PathBuf::from(format!(r"\\?\{}", d.display().to_string().replace('/', "\\"))), |p, i| p.join(format!("en-ganske-lang-mappe-{i:04}")));
        file(deep.join("bunn.bin"), 1024);
        assert_eq!(run(&d).nodes[0].bytes, 1024 * 1024);
    }
}

//! Skrivebeskyttet diskskann. Leser bare mappelister, åpner aldri filinnhold.

use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::*;

/// Enkeltfiler over denne grensen vises med eget navn.
const BIG: u64 = 16 << 20;
/// Mindre mapper slås sammen med forelderen, så resultatet holder seg lite i minnet.
const SMALL_DIR: u64 = 1 << 20;

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub name: String,
    pub parent: u32,
    pub children: Vec<u32>,
    pub big: Vec<(String, u64)>,
    big_ids: Vec<u64>,
    /// Alt innhold, også undermapper. Faktisk plass på disk.
    pub bytes: u64,
    pub files: u64,
    /// Nyeste endring (FILETIME) i hele undertreet.
    pub newest: i64,
    marks: u8,
    pub hit: Option<u32>,
}

const CARGO: u8 = 1;
const PACKAGE: u8 = 2;
const CACHETAG: u8 = 4;
const UPROJECT: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Bygges eller lastes ned igjen ved behov.
    Rebuild,
    /// Kan være verdifullt. Brukeren må se på det selv.
    Review,
    /// Eies av Windows. Bare forklaring.
    System,
}

impl Class {
    pub fn plannable(self) -> bool {
        self != Class::System
    }
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub node: Option<u32>,
    pub path: String,
    pub title: String,
    pub class: Class,
    pub bytes: u64,
    pub newest: i64,
    pub note: &'static str,
    pub undo: &'static str,
    pub how: &'static str,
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

/// Fil-ID er allerede godt fordelt, så en billig hash holder.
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
/// Eieren av en fil med flere navn: laveste rang vinner, uansett rekkefølgen trådene leser i.
struct Owner {
    rank: u64,
    node: u32,
    size: u64,
}
type Ids = HashMap<u64, Owner, BuildHasherDefault<IdHash>>;

/// Lagre som andre mapper låner filer fra, eier bare det ingen andre bruker.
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

pub fn scan(root: &Path, progress: &Arc<Progress>, gpu: &str) -> Result<Tree, String> {
    let begun = Instant::now();
    if !root.is_absolute() {
        return Err("Oppgi en full sti, for eksempel C:\\Prosjekter.".into());
    }
    // \\?\-stier tåler ikke skråstrek eller «..», så stien gjøres ren først.
    let root = &std::path::absolute(root).map_err(|e| e.to_string())?;
    // Sjekk roten først, så en feil sti gir en feil og ikke en tom disk.
    std::fs::read_dir(root).map_err(|e| format!("Kan ikke lese {}: {e}", root.display()))?;
    let sh = Shared {
        queue: Mutex::new((VecDeque::from([(0, root.to_path_buf())]), 1)),
        wake: Condvar::new(),
        nodes: Mutex::new(vec![Node { name: root.display().to_string(), ..Default::default() }]),
        seen: Default::default(),
        links: AtomicU64::new(0),
        cloud: AtomicU64::new(0),
        hard: AtomicU64::new(0),
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(2, 8);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| worker(&sh, progress));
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
        // Under lesingen er bytes bare det nye som ble funnet, til fremdriften.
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
    // \\?\ gjør at dype utviklingsmapper over 260 tegn også kan leses.
    // Nettverksstier og stier som alt har forstavelsen, brukes som de er.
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
        // Koblinger peker til noe som telles et annet sted, og kan gå i ring.
        // Skymapper er også reparse points, men ligger på denne disken.
        let cloud = e.ReparsePointTag & 0xFFFF_0FFF == 0x9000_001A;
        if is(FILE_ATTRIBUTE_REPARSE_POINT) && !cloud {
            sh.links.fetch_add(1, Relaxed);
        } else if is(FILE_ATTRIBUTE_RECALL_ON_OPEN) {
            // Å åpne mappen ville hentet listen fra skyen.
            sh.cloud.fetch_add(1, Relaxed);
        } else {
            dirs.push(name);
        }
        return;
    }
    if is(FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) {
        sh.cloud.fetch_add(1, Relaxed);
    }
    match name.to_ascii_lowercase().as_str() {
        "cargo.toml" => node.marks |= CARGO,
        "package.json" => node.marks |= PACKAGE,
        "cachedir.tag" => node.marks |= CACHETAG,
        n if n.ends_with(".uproject") => node.marks |= UPROJECT,
        _ => {}
    }
    node.files += 1;
    node.newest = node.newest.max(e.LastWriteTime);
    let size = e.AllocationSize.max(0) as u64;
    if size == 0 {
        return;
    }
    let id = u64::from_le_bytes(e.FileId.Identifier[..8].try_into().unwrap())
        ^ u64::from_le_bytes(e.FileId.Identifier[8..].try_into().unwrap()).rotate_left(32);
    // Samme fil kan ha flere navn (pnpm, WinSxS). Den opptar plass bare én gang.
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

/// Summerer oppover og fjerner små mapper. Barn har alltid høyere nummer enn forelderen.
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

struct Rule {
    title: &'static str,
    class: Class,
    note: &'static str,
    undo: &'static str,
    how: &'static str,
}

const fn rule(title: &'static str, class: Class, note: &'static str, undo: &'static str, how: &'static str) -> Rule {
    Rule { title, class, note, undo, how }
}

/// Kjenner igjen mapper på sti og på hva som ligger ved siden av dem.
fn match_dir(path: &str, name: &str, own: u8, parent: u8) -> Option<Rule> {
    use Class::*;
    const SELF: &str = "Slett mappen i Utforsker når ingen programmer bruker prosjektet.";
    const BUILD: &str = "Bygg prosjektet på nytt.";
    let ends = |s: &str| path.ends_with(s);
    Some(match name {
        "node_modules" => rule("node_modules", Rebuild, "Prosjektet virker ikke før pakkene er installert igjen.", "Kjør prosjektets installasjon, for eksempel npm install.", SELF),
        "target" if own & CACHETAG != 0 || parent & CARGO != 0 => rule("Rust-byggefiler", Rebuild, "Neste bygg tar lengre tid.", BUILD, "Kjør cargo clean i prosjektet."),
        ".next" | ".nuxt" | ".turbo" | ".parcel-cache" if parent & PACKAGE != 0 => rule("Byggecache for nettprosjekt", Rebuild, "Neste bygg tar lengre tid.", BUILD, SELF),
        "deriveddatacache" => rule("Unreal-cache", Rebuild, "Unreal må lage shadere og avledede data igjen. Det kan ta timer.", "Åpne prosjektet på nytt.", "Lukk Unreal først, og slett mappen i Utforsker."),
        "intermediate" if parent & UPROJECT != 0 => rule("Unreal-mellomfiler", Rebuild, "Neste bygg tar lengre tid.", BUILD, SELF),
        ".venv" | "venv" => rule("Python-miljø", Review, "Pakker du har installert for hånd kan mangle i en kravfil.", "Lag miljøet på nytt fra prosjektets kravfil.", SELF),
        ".pnpm-store" => rule("pnpm-lager", Rebuild, "Pakker lastes ned igjen ved behov. Filer som prosjekter bruker, frigjøres ikke.", "Kjør pnpm install.", "Kjør pnpm store prune."),
        "npm-cache" => rule("npm-cache", Rebuild, "Pakker lastes ned igjen ved behov.", "Skjer av seg selv.", "Kjør npm cache clean --force."),
        "crashdumps" => rule("Krasjdumper", Review, "Kan være nyttige hvis du feilsøker et program som krasjer.", "Kan ikke gjenskapes.", "Slett innholdet i Utforsker."),
        "shadercache" if path.contains("\\steamapps\\") => rule("Shadercache fra Steam", Review, "Spill kan hakke til shaderne er laget igjen. Slett bare ved plassmangel.", "Bygges igjen mens du spiller.", "Slett mappen i Utforsker med Steam lukket."),
        "dxcache" | "dxccache" | "vkcache" | "d3dscache" => rule("Shadercache", Review, "Spill kan hakke til shaderne er laget igjen. Slett bare ved plassmangel.", "Bygges igjen mens du spiller.", "Bruk Diskopprydding og velg DirectX-skyggeleggerbuffer."),
        "cache" if ends("\\pip\\cache") || ends("\\uv\\cache") || ends("\\yarn\\cache") => rule("Pakkecache", Rebuild, "Pakker lastes ned igjen ved behov.", "Skjer av seg selv.", "Bruk pakkeverktøyets egen kommando for å tømme cachen."),
        "temp" if ends("\\appdata\\local\\temp") => rule("Midlertidige filer", Review, "Aktive programmer og agentøkter kan bruke filer her nå.", "Kan ikke gjenskapes.", "Bruk Innstillinger > System > Lagring > Midlertidige filer."),
        "$recycle.bin" => rule("Papirkurven", Review, "Filene forsvinner for godt.", "Kan ikke angres.", "Se gjennom papirkurven og tøm den selv."),
        "windows.old" => rule("Tidligere Windows", Review, "Du mister muligheten til å gå tilbake til forrige versjon.", "Kan ikke angres.", "Bruk Innstillinger > System > Lagring > Midlertidige filer."),
        "winsxs" => rule("Windows-komponenter", System, "Windows trenger denne mappen. Filer som deles med resten av Windows, er talt der de brukes.", "", ""),
        "download" if ends("\\softwaredistribution\\download") => rule("Nedlastede oppdateringer", Review, "Windows laster ned det som trengs igjen.", "Skjer av seg selv.", "Bruk Innstillinger > System > Lagring > Midlertidige filer."),
        "downloads" if path.matches('\\').count() == 3 && path.contains(":\\users\\") => rule("Nedlastinger", Review, "Kan inneholde filer du ikke har andre steder.", "Kan ikke gjenskapes automatisk.", "Åpne mappen og sorter etter størrelse."),
        _ => return None,
    })
}

fn match_file(path: &str) -> Option<Rule> {
    use Class::*;
    let name = path.rsplit('\\').next()?;
    Some(match name {
        "pagefile.sys" => rule("Sidefil", System, "Gir programmer plass utover RAM. Mindre sidefil kan få spill og byggverktøy til å krasje.", "", ""),
        "hiberfil.sys" => rule("Dvalefil", Review, "Du mister dvale og hurtigstart. Vanlig hvilemodus virker fortsatt.", "Kjør powercfg /h on som administrator.", "Kjør powercfg /h off i en terminal du selv åpner som administrator."),
        "swapfile.sys" => rule("Vekslefil", System, "Brukes av Windows-apper.", "", ""),
        n if [".iso", ".zip", ".7z", ".rar", ".exe", ".msi"].iter().any(|x| n.ends_with(x)) && path.contains("\\downloads\\") => {
            rule("Nedlastet pakke", Review, "Sjekk at innholdet er pakket ut eller installert først.", "Last ned på nytt.", "Slett filen i Utforsker.")
        }
        _ => return None,
    })
}

/// Øverste treff vinner, så samme plass aldri telles to ganger.
fn classify(t: &mut Tree, gpu: &str) {
    let amd = gpu.contains("Radeon");
    let mut hits: Vec<Hit> = vec![];
    let mut stack = vec![(0u32, t.root.to_string_lossy().trim_end_matches('\\').to_string())];
    while let Some((i, path)) = stack.pop() {
        let low = path.to_lowercase();
        let n = &t.nodes[i as usize];
        let hit = if i == 0 {
            None
        } else {
            match_dir(&low, &n.name.to_lowercase(), n.marks, t.nodes[n.parent as usize].marks)
        };
        // Cache fra et skjermkort som ikke lenger sitter i maskinen gir ingen nytte.
        let hit = match hit {
            Some(r) if r.title == "Shadercache" && amd && low.contains("\\nvidia\\") => Some(rule(
                "Shadercache fra NVIDIA",
                Class::Rebuild,
                "Denne PC-en bruker et AMD-kort. Cachen gir trolig ingen nytte her.",
                "Lages på nytt hvis du setter inn et NVIDIA-kort.",
                "Slett innholdet i mappen i Utforsker.",
            )),
            h => h,
        };
        if let Some(r) = hit.filter(|_| n.bytes >= 50 << 20 || cfg!(test)) {
            let title = match r.title {
                "node_modules" | "Rust-byggefiler" | "Byggecache for nettprosjekt" | "Unreal-cache" | "Unreal-mellomfiler" | "Python-miljø" => {
                    format!("{} i {}", r.title, t.nodes[n.parent as usize].name.trim_end_matches('\\'))
                }
                x => x.into(),
            };
            let id = hits.len() as u32;
            // Nedlastinger vises som sum, og enkeltfiler under den får ikke egne treff.
            hits.push(Hit { node: Some(i), path: path.clone(), title, class: r.class, bytes: n.bytes, newest: n.newest, note: r.note, undo: r.undo, how: r.how });
            t.nodes[i as usize].hit = Some(id);
            continue;
        }
        for (f, b) in &n.big {
            let p = format!("{path}\\{f}");
            if let Some(r) = match_file(&p.to_lowercase()) {
                hits.push(Hit { node: None, path: p, title: r.title.into(), class: r.class, bytes: *b, newest: 0, note: r.note, undo: r.undo, how: r.how });
            }
        }
        for c in &n.children {
            stack.push((*c, format!("{path}\\{}", t.nodes[*c as usize].name)));
        }
    }
    // Sorter etter størrelse og oppdater pekerne fra mappene.
    hits.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    for (id, h) in hits.iter().enumerate() {
        if let Some(n) = h.node {
            t.nodes[n as usize].hit = Some(id as u32);
        }
    }
    t.hits = hits;
}

/// Hele dager siden et FILETIME-tidspunkt.
pub fn days_since(ft: i64) -> Option<u64> {
    if ft <= 0 {
        return None;
    }
    let unix = ft / 10_000_000 - 11_644_473_600;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some(((now - unix).max(0) / 86400) as u64)
}

// ---- Referanse for «hva har vokst siden sist» ----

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

    /// Syntetiske mapper under target/. De blir liggende, så testene trenger ingen slettekode.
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
        scan(p, &Default::default(), "AMD Radeon").unwrap()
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
        // Skråstrek og «..» skal gi samme svar.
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
        file(d.join("bilder/target/a.bin"), 2048);
        file(d.join("web/node_modules/p/node_modules/q.bin"), 2048);
        file(d.join("NVIDIA/DXCache/c.bin"), 2048);
        let t = run(&d);
        let has = |end: &str| t.hits.iter().find(|h| h.path.ends_with(end));
        assert_eq!(has("rust\\target").unwrap().class, Class::Rebuild);
        assert!(has("bilder\\target").is_none(), "en vanlig mappe som heter target er ikke byggefiler");
        // Nøstede node_modules skal ikke telles to ganger.
        assert_eq!(t.hits.iter().filter(|h| h.path.contains("node_modules")).count(), 1);
        assert_eq!(has("DXCache").unwrap().title, "Shadercache fra NVIDIA");
    }

    #[test]
    fn stops_and_reports_bad_paths() {
        assert!(scan(Path::new(r"C:\finnes\ikke\her"), &Default::default(), "").is_err());
        assert!(scan(Path::new("relativ"), &Default::default(), "").is_err());
        let p = Arc::new(Progress::default());
        p.stop.store(true, Relaxed);
        assert!(scan(&dir("stopp"), &p, "").unwrap().stopped);
    }

    #[test]
    fn handles_paths_over_260_characters() {
        let d = dir("lang");
        let deep = (0..12).fold(PathBuf::from(format!(r"\\?\{}", d.display().to_string().replace('/', "\\"))), |p, i| p.join(format!("en-ganske-lang-mappe-{i:04}")));
        file(deep.join("bunn.bin"), 1024);
        assert_eq!(run(&d).nodes[0].bytes, 1024 * 1024);
    }
}

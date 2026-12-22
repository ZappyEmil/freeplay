//! Measures in the background, also while the window is hidden behind a game.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::demo::Demo;
use crate::games::{Game, Store};
use crate::model::{self, Family, Kind, Snapshot};
use crate::session::{Recorder, Session};
use crate::store::Files;
use crate::sys::{Raw, Reader};

/// How a running program is matched to an installed game.
#[derive(Clone, Debug)]
struct Known {
    id: String,
    name: String,
    /// Folder ending in a backslash, or the exact program, in lower case.
    at: String,
}

#[derive(Default)]
pub struct Live {
    pub snap: Option<Arc<Snapshot>>,
    pub rec: Option<Recorder>,
    /// Finished sessions the window has not picked up yet.
    pub done: Vec<Session>,
    /// RAM and time when each app was first seen.
    pub first: HashMap<String, (Instant, u64)>,
    /// Seconds in a row each background app has used more than a whole core.
    pub busy: HashMap<String, u32>,
    /// Something in front that behaves like a game but is not in the list: path and name.
    pub suspect: Option<(String, String)>,
    pub auto: bool,
    files: Files,
    known: Vec<Known>,
    /// A game whose recording was stopped by hand. Left alone until it closes.
    muted: Option<String>,
    streak: (String, u32),
    since_save: u32,
}

impl Live {
    pub fn new(files: Files, auto: bool) -> Self {
        Self { files, auto, ..Default::default() }
    }

    pub fn set_games(&mut self, games: &[Game]) {
        self.known = games
            .iter()
            .filter(|g| !g.dir.as_os_str().is_empty())
            .map(|g| Known {
                id: g.id.clone(),
                name: g.name.clone(),
                at: match (&g.exe, g.store) {
                    (Some(e), Store::Own) => e.to_string_lossy().to_lowercase(),
                    _ => format!("{}\\", g.dir.to_string_lossy().trim_end_matches('\\').to_lowercase()),
                },
            })
            .collect();
    }

    /// The installed game that is running now, if any. Helpers left behind by a closed game are small.
    fn running(&self, s: &Snapshot) -> Option<(&Known, String)> {
        let mut best: Option<(u64, &Known, String)> = None;
        for f in s.families.iter().filter(|f| f.kind == Kind::App && f.ram > 200 << 20) {
            let Some(k) = f.procs.iter().filter_map(|p| p.path.as_ref()).find_map(|p| {
                let p = p.to_lowercase();
                self.known.iter().find(|k| if k.at.ends_with('\\') { p.starts_with(&k.at) } else { p == k.at })
            }) else {
                continue;
            };
            if best.as_ref().is_none_or(|b| f.ram > b.0) {
                best = Some((f.ram, k, f.key.clone()));
            }
        }
        best.map(|b| (b.1, b.2))
    }

    pub fn push(&mut self, s: Snapshot) {
        for f in &s.families {
            self.first.entry(f.key.clone()).or_insert((s.at, f.ram));
        }
        self.first.retain(|k, _| s.family(k).is_some());
        let one = 100.0 / s.cores.len().max(1) as f32;
        for f in s.families.iter().filter(|f| f.key != "spillrom.exe") {
            let on = f.cpu > one && s.foreground.as_ref() != Some(&f.key);
            if on {
                *self.busy.entry(f.key.clone()).or_default() += 1;
            } else {
                self.busy.remove(&f.key);
            }
        }
        self.busy.retain(|k, _| s.family(k).is_some());
        self.record(&s);
        self.look_for_games(&s);
        self.snap = Some(Arc::new(s));
    }

    fn record(&mut self, s: &Snapshot) {
        if let Some(r) = &mut self.rec {
            let go = r.push(s);
            self.since_save += 1;
            if !go {
                self.stop(false);
            } else if self.since_save >= 120 {
                // A crash or a power cut should not cost the whole session.
                self.since_save = 0;
                let _ = self.files.save_session(&r.session());
            }
            return;
        }
        let found = self.running(s).map(|(k, key)| (k.id.clone(), k.name.clone(), key));
        match found {
            Some((id, _, _)) if self.muted.as_ref() == Some(&id) => {}
            Some((id, name, key)) if self.auto => self.rec = Some(Recorder::new(id, name, key, false, s)),
            Some(_) => {}
            None => self.muted = None,
        }
    }

    /// A program nobody has told us about, in front and working the card hard for a while.
    fn look_for_games(&mut self, s: &Snapshot) {
        let front = s.foreground.as_ref().and_then(|k| s.family(k));
        let looks = |f: &&Family| f.closable() && !f.is_work() && f.gpu >= 40.0 && f.vram.max(f.ram) > 1200 << 20;
        match front.filter(looks) {
            Some(f) if self.rec.is_none() => {
                self.streak = if self.streak.0 == f.key { (f.key.clone(), self.streak.1 + 1) } else { (f.key.clone(), 1) };
                let known = |p: &str| self.known.iter().any(|k| p.to_lowercase().starts_with(&k.at));
                if self.streak.1 >= 20
                    && let Some(p) = f.path.clone().filter(|p| !known(p))
                {
                    self.suspect = Some((p, f.name.clone()));
                }
            }
            _ => self.streak.1 = 0,
        }
    }

    /// Ends the recording and keeps it if it is long enough to say anything.
    pub fn stop(&mut self, by_hand: bool) {
        let Some(r) = self.rec.take() else { return };
        self.since_save = 0;
        let mut s = r.session();
        if by_hand {
            self.muted = Some(s.game.clone());
        }
        if s.secs >= 30.0 {
            s.thin(1200);
            let _ = self.files.save_session(&s);
            self.done.push(s);
        }
    }

    pub fn start(&mut self, game: &Game) -> bool {
        let Some(s) = self.snap.clone() else { return false };
        self.muted = None;
        let key = self.running(&s).filter(|r| r.0.id == game.id).map(|r| r.1);
        if let Some(key) = key {
            self.rec = Some(Recorder::new(game.id.clone(), game.name.clone(), key, true, &s));
        }
        self.rec.is_some()
    }
}

pub enum Source {
    Real(Box<Reader>),
    Demo(Arc<Mutex<Demo>>),
}

impl Source {
    fn read(&mut self) -> Raw {
        match self {
            Source::Real(r) => r.read(),
            Source::Demo(d) => d.lock().unwrap().read(),
        }
    }
    fn startup(&self) -> BTreeSet<String> {
        match self {
            Source::Real(_) => crate::sys::startup::programs(),
            Source::Demo(_) => crate::demo::startup(),
        }
    }
}

/// Once a second while someone is looking or a game is being measured, otherwise every third.
pub fn run(make: impl FnOnce() -> Source + Send + 'static, live: Arc<Mutex<Live>>, hidden: Arc<AtomicBool>, repaint: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let mut src = make();
        let mut prev = src.read();
        let mut startup = src.startup();
        let mut n = 0u32;
        std::thread::sleep(Duration::from_millis(300));
        loop {
            let begun = Instant::now();
            let raw = src.read();
            let snap = model::build(&raw, Some(&prev), &startup);
            prev = raw;
            let recording = {
                let mut l = live.lock().unwrap();
                l.push(snap);
                l.rec.is_some()
            };
            let quiet = hidden.load(Relaxed);
            if !quiet {
                repaint();
            }
            n += 1;
            if n.is_multiple_of(60) {
                startup = src.startup();
            }
            let every = Duration::from_secs(if quiet && !recording { 3 } else { 1 });
            std::thread::sleep(every.saturating_sub(begun.elapsed()));
        }
    });
}

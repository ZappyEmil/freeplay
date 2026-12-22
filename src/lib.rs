//! Freeplay: does the game fit, what is in the way, and what held it back.
//!
//! `sys` reads Windows, `model` turns that into apps and ledgers, `fit` and `session` draw
//! conclusions, `ui` shows them. Only `act` can change anything.

pub mod act;
pub mod demo;
pub mod fit;
pub mod fmt;
pub mod games;
pub mod i18n;
pub mod live;
pub mod model;
pub mod notes;
pub mod render;
pub mod scan;
pub mod session;
pub mod store;
pub mod sys;
pub mod treemap;
pub mod ui;
pub mod window;

/// One measurement as text, for comparing with other tools.
pub fn measure() -> String {
    let mut r = sys::Reader::new();
    let a = r.read();
    std::thread::sleep(std::time::Duration::from_secs(1));
    let t = std::time::Instant::now();
    let b = r.read();
    let took = t.elapsed();
    let s = model::build(&b, Some(&a), &sys::startup::programs());
    let mut o = format!("read in {took:?}, missing {:?}, no path {} of {}\n", s.missing, s.no_path, s.proc_count);
    o += &format!("{:#?}\n{:#?}\nRAM {:#?}\nCommit {:#?}\nVRAM {:#?}\n", s.mem, s.gpu, s.ram, s.commit, s.vram);
    for f in &s.families {
        o += &format!("{}\t{:?}\t{}\t{}\t{}\t{}\t{:.2}\n", f.name, f.kind, f.procs.len(), f.ram, f.commit, f.vram, f.cpu);
    }
    o
}

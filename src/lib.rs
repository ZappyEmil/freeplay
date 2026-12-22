pub mod fit;
pub mod fmt;
pub mod model;
pub mod plan;
pub mod scan;
pub mod session;
pub mod sys;
pub mod treemap;
pub mod ui;

/// Én måling som tekst, for sammenligning med andre verktøy.
pub fn snapshot_text() -> String {
    let mut r = sys::Reader::new();
    let a = r.read();
    std::thread::sleep(std::time::Duration::from_secs(1));
    let t = std::time::Instant::now();
    let b = r.read();
    let took = t.elapsed();
    let s = model::build(&b, Some(&a));
    let mut o = format!("lesetid {took:?}, mangler {:?}, uten sti {} av {}\n", s.missing, s.no_path, s.proc_count);
    o += &format!("{:#?}\n{:#?}\nRAM {:#?}\nCommit {:#?}\nVRAM {:#?}\n", s.mem, s.gpu, s.ram, s.commit, s.vram);
    for f in &s.families {
        o += &format!("{}\t{:?}\t{}\t{}\t{}\t{}\t{:.2}\n", f.name, f.kind, f.procs.len(), f.ram, f.commit, f.vram, f.cpu);
    }
    o
}

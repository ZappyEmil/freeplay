mod felles;
use felles::*;
use std::collections::{HashSet, VecDeque};
use std::time::Instant;

use spillrom::fit::{Need, margin, suggest};
use spillrom::model::{Kind, Level, Point, diagnose};
use spillrom::plan::Plan;
use spillrom::session::Session;
use spillrom::treemap::{R, layout};

#[test]
fn helpers_follow_their_app_but_games_stand_alone() {
    let s = snap();
    let orca = s.family("orca.exe").unwrap();
    assert_eq!(orca.procs.len(), 3, "node og claude hører til Orca");
    assert_eq!(s.family("chrome.exe").unwrap().ram, 3 * GB);
    assert_eq!(s.family("steam.exe").unwrap().procs.len(), 2);
    assert_eq!(s.family("spillet.exe").unwrap().procs.len(), 1, "spill skal ikke telles som Steam");
    assert!(s.family("node.exe").is_none());
    assert_eq!(s.foreground.as_deref(), Some("spillet.exe"));
}

#[test]
fn reused_parent_pid_does_not_adopt() {
    let mut r = raw();
    // Forelderen er yngre enn barnet, altså en gjenbrukt PID.
    r.procs.iter_mut().find(|p| p.pid == 20).unwrap().created = 9999;
    let s = spillrom::model::build(&r, None);
    assert!(s.family("node.exe").is_some());
}

#[test]
fn kinds_protect_windows_and_services() {
    let s = snap();
    for k in ["explorer.exe", "dwm.exe", "ukjent.exe"] {
        assert_eq!(s.family(k).unwrap().kind, Kind::System, "{k}");
        assert!(!s.family(k).unwrap().closable());
    }
    let svc = s.family("tredjepartsvc.exe").unwrap();
    assert_eq!(svc.kind, Kind::Service);
    assert!(!svc.closable());
}

#[test]
fn ledgers_always_add_up() {
    let s = snap();
    for l in [s.ram, s.commit, s.vram] {
        assert_eq!(l.sum(), l.total);
    }
    // Også når prosessene melder mer enn det som er i bruk.
    let mut r = raw();
    r.mem.available = 31 * GB;
    r.gpu.as_mut().unwrap().used = GB;
    let s = spillrom::model::build(&r, None);
    for l in [s.ram, s.commit, s.vram] {
        assert_eq!(l.sum(), l.total);
    }
}

#[test]
fn cpu_share_is_of_the_whole_machine() {
    let s = snap_at(Instant::now(), 1, |r| {
        r.procs.iter_mut().find(|p| p.pid == 50).unwrap().cpu_time += 10_000_000;
    });
    let cpu = s.family("discord.exe").unwrap().cpu;
    assert!((cpu - 6.25).abs() < 0.1, "ett sekund på én av 16 tråder er 6,25 %, fikk {cpu}");
}

#[test]
fn fit_prefers_fewest_apps_and_spares_work() {
    let s = snap();
    // 14 GB kan brukes. 13 + 1,5 gir et lite underskudd som Chrome alene dekker.
    let need = Need { ram: 13 * GB, vram: 0 };
    let r = suggest(&s, need, &HashSet::new());
    assert_eq!(r.close.len(), 1);
    assert!(r.after.fits());
    assert!(!s.family(&r.close[0]).unwrap().is_work());

    let keep = HashSet::from(["chrome.exe".to_string()]);
    let r = suggest(&s, Need { ram: 15 * GB, vram: 0 }, &keep);
    assert!(!r.close.contains(&"chrome.exe".into()));
}

#[test]
fn fit_uses_work_apps_only_when_needed_and_admits_defeat() {
    let s = snap();
    let r = suggest(&s, Need { ram: 20 * GB, vram: 0 }, &HashSet::new());
    assert!(r.after.fits() && r.close.contains(&"orca.exe".into()));
    let r = suggest(&s, Need { ram: 31 * GB, vram: 0 }, &HashSet::new());
    assert!(!r.after.fits());
    assert_eq!(suggest(&s, Need { ram: 2 * GB, vram: GB }, &HashSet::new()).close.len(), 0);
}

#[test]
fn margin_counts_reserve() {
    let m = margin(&snap(), Need { ram: 0, vram: 0 });
    assert_eq!(m.ram, (14 * GB - 3 * GB / 2) as i64);
    assert_eq!(m.vram, (11 * GB - GB / 2) as i64);
}

#[test]
fn diagnosis_needs_a_sustained_signal() {
    let s = snap();
    let calm: VecDeque<_> = vec![Point::default(); 10].into();
    let mut spike = calm.clone();
    spike.push_back(Point { cpu: 100.0, core: 100.0, ..Default::default() });
    let busy: VecDeque<_> = vec![Point { cpu: 95.0, core: 100.0, ..Default::default() }; 10].into();
    let cpu = |h| diagnose(&s, h).iter().any(|f| f.title.contains("rosessor"));
    assert!(!cpu(&calm) && !cpu(&spike) && cpu(&busy));
    let disk = diagnose(&s, &calm);
    assert_eq!(disk[0].level, Level::Watch);
    assert!(disk[0].title.starts_with("C:"));
}

#[test]
fn session_finds_game_events_and_growth() {
    let t = Instant::now();
    let mut x = Session::new(t);
    for i in 0..20 {
        x.push(&snap_at(t, i, |r| {
            r.procs.iter_mut().find(|p| p.pid == 42).unwrap().private_ws = (1 + i / 4) * GB;
            if (5..12).contains(&i) {
                r.procs.iter_mut().find(|p| p.pid == 50).unwrap().cpu_time += 30_000_000;
            }
            if i == 15 {
                r.mem.available = GB;
            }
        }));
    }
    let (k, tr) = x.main_app().unwrap();
    assert_eq!((k.as_str(), tr.peak_ram), ("spillet.exe", 5 * GB));
    assert_eq!(x.events.iter().filter(|e| e.text.contains("Discord")).count(), 1, "én hendelse per periode");
    assert_eq!(x.events.iter().filter(|e| e.text.contains("minne var ledig")).count(), 1);
    assert_eq!(x.growth()[0].1, 4 * GB as i64);
    assert!(x.report().contains("Spillet"));
    x.running = false;
    let n = x.samples.len();
    x.push(&snap());
    assert_eq!(x.samples.len(), n);
}

#[test]
fn plan_is_text_and_ignores_protected_apps() {
    let s = snap();
    let mut p = Plan::default();
    p.toggle_app(s.family("dwm.exe").unwrap());
    p.toggle_app(s.family("tredjepartsvc.exe").unwrap());
    assert!(p.items.is_empty());
    p.toggle_app(s.family("chrome.exe").unwrap());
    p.toggle_app(s.family("orca.exe").unwrap());
    assert_eq!(p.gain(&s).ram, 7 * GB);
    let t = p.text(&s);
    assert!(t.contains("Ingenting er utført") && t.contains("ulagret arbeid"));
    p.toggle_app(s.family("orca.exe").unwrap());
    assert_eq!(p.items.len(), 1);
}

#[test]
fn reports_never_overwrite() {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/testdata/rapporter");
    let a = spillrom::plan::save(&d, "plan", "en").unwrap();
    let b = spillrom::plan::save(&d, "plan", "to").unwrap();
    assert_ne!(a, b);
    assert_eq!(std::fs::read_to_string(a).unwrap(), "en");
}

#[test]
fn treemap_fills_area_without_overlap() {
    let v = [50.0, 20.0, 12.0, 8.0, 5.0, 3.0, 1.0, 1.0];
    let area = R { x: 10.0, y: 20.0, w: 400.0, h: 300.0 };
    let r = layout(&v, area);
    for (a, val) in r.iter().zip(v) {
        assert!((a.w * a.h - val as f32 / 100.0 * 120_000.0).abs() < 5.0);
        assert!(a.x >= 9.9 && a.y >= 19.9 && a.x + a.w <= 410.1 && a.y + a.h <= 320.1);
    }
    for i in 0..r.len() {
        for j in 0..i {
            let (a, b) = (r[i], r[j]);
            let ox = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
            let oy = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
            assert!(ox < 0.05 || oy < 0.05);
        }
    }
    assert_eq!(layout(&[0.0, 0.0], area).len(), 2);
}

#[test]
fn changes_point_to_the_deepest_cause() {
    use spillrom::ui::disk::changes;
    let map = |v: &[(&str, u64)]| v.iter().map(|x| (x.0.to_string(), x.1 * MB)).collect();
    let old = map(&[("c:\\", 1000), ("c:\\a", 500), ("c:\\a\\b", 100), ("c:\\borte", 300)]);
    let new = map(&[("c:\\", 1900), ("c:\\a", 1700), ("c:\\a\\b", 1300)]);
    let c = changes(&old, &new);
    assert_eq!(c[0], ("c:\\a\\b".into(), 1200 * MB as i64));
    assert!(c.iter().any(|x| x.0 == "c:\\borte" && x.1 < 0));
    assert!(!c.iter().any(|x| x.0 == "c:\\a"));
}

#[test]
fn numbers_are_norwegian() {
    use spillrom::fmt::*;
    assert_eq!(gb(3 * GB / 2), "1,5 GB");
    assert_eq!(gb(512 * MB), "512 MB");
    assert_eq!(count(1162367), "1\u{a0}162\u{a0}367");
    assert_eq!(clock(3725.0), "1:02:05");
}

#[test]
fn gpu_counter_names_are_parsed() {
    let p = spillrom::sys::parse_gpu_instance("pid_2180_luid_0x00000000_0x010A6561_phys_0_eng_3_engtype_3D").unwrap();
    assert_eq!(p, (2180, "0x00000000_0x010a6561".into(), "3_engtype_3d".into()));
    assert_eq!(spillrom::sys::parse_gpu_instance("luid_0x0_0x1_phys_0").unwrap().0, 0);
    assert!(spillrom::sys::parse_gpu_instance("tull").is_none());
}

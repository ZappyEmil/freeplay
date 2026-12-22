mod common;
use common::*;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

use freeplay::fit::{Gives, Need, RAM_RESERVE, VRAM_RESERVE, margin, suggest};
use freeplay::games::{Game, Store, Weight};
use freeplay::live::Live;
use freeplay::model::Kind;
use freeplay::notes::{Go, notes};
use freeplay::session::{Limit, Recorder, Session, limit, measured};
use freeplay::store::{Files, Settings};
use freeplay::treemap::{R, layout};

fn need(ram: u64, vram: u64) -> Need {
    Need { ram, commit: ram, vram }
}

#[test]
fn helpers_follow_their_app_but_games_stand_alone() {
    let s = snap();
    assert_eq!(s.family("code.exe").unwrap().procs.len(), 2, "node was started by VS Code");
    assert_eq!(s.family("chrome.exe").unwrap().ram, 3 * GB);
    assert_eq!(s.family("steam.exe").unwrap().procs.len(), 2);
    assert_eq!(s.family("game.exe").unwrap().procs.len(), 1, "a game does not count as Steam");
    assert!(s.family("node.exe").is_none());
    assert_eq!(s.foreground.as_deref(), Some("game.exe"));
}

#[test]
fn a_reused_parent_number_adopts_nobody() {
    let mut r = raw();
    // The parent is younger than the child, so the number has been used again.
    r.procs.iter_mut().find(|p| p.pid == 20).unwrap().created = 9999;
    assert!(build(&r).family("node.exe").is_some());
}

#[test]
fn windows_and_services_cannot_be_closed() {
    let s = snap();
    for k in ["explorer.exe", "dwm.exe", "unknown.exe"] {
        assert_eq!(s.family(k).unwrap().kind, Kind::System, "{k}");
        assert!(!s.family(k).unwrap().closable());
    }
    assert_eq!(s.family("somesvc.exe").unwrap().kind, Kind::Service);
    assert!(!s.family("somesvc.exe").unwrap().closable());
}

#[test]
fn ledgers_always_add_up() {
    let mut odd = raw();
    // Programs report more than is in use. Happens with shared memory.
    odd.mem.available = 31 * GB;
    odd.gpu.as_mut().unwrap().used = GB;
    for s in [snap(), build(&odd)] {
        for l in [&s.ram, &s.commit, &s.vram] {
            assert_eq!(l.sum(), l.total);
        }
    }
}

#[test]
fn processor_share_is_of_the_whole_machine() {
    let s = snap_at(Instant::now(), 1, |r| r.procs.iter_mut().find(|p| p.pid == 50).unwrap().cpu_time += 10_000_000);
    let cpu = s.family("discord.exe").unwrap().cpu;
    assert!((cpu - 6.25).abs() < 0.1, "one second on one of 16 threads is 6.25 %, got {cpu}");
}

#[test]
fn margin_keeps_a_reserve() {
    let m = margin(&snap(), need(0, 0));
    assert_eq!(m.ram, (14 * GB - RAM_RESERVE) as i64);
    assert_eq!(m.vram, (11 * GB - VRAM_RESERVE) as i64);
    assert_eq!(m.commit, 22 * GB as i64);
}

#[test]
fn closes_the_fewest_apps_and_spares_work() {
    let s = snap();
    let none = HashSet::new();
    assert!(suggest(&s, need(2 * GB, GB), &none).close.is_empty());
    // 12.5 GB can be used, so 13 leaves half a gigabyte missing. One app is enough, and not the editor.
    let r = suggest(&s, need(13 * GB, 0), &none);
    assert_eq!(r.close.len(), 1);
    assert!(r.after.fits() && !s.family(&r.close[0]).unwrap().is_work());
    // Kept apps are never suggested.
    let keep = HashSet::from(["chrome.exe".to_string()]);
    assert!(!suggest(&s, need(15 * GB, 0), &keep).close.contains(&"chrome.exe".into()));
}

#[test]
fn asks_work_apps_only_when_nothing_else_is_enough_and_admits_defeat() {
    let s = snap();
    let r = suggest(&s, need(19 * GB, 0), &HashSet::new());
    assert!(r.after.fits() && r.close.contains(&"code.exe".into()));
    let r = suggest(&s, need(31 * GB, 0), &HashSet::new());
    assert!(!r.after.fits());
    assert!(r.close.len() <= 3 && !r.close.contains(&"code.exe".into()), "{:?}", r.close);
}

#[test]
fn memory_counted_in_several_apps_is_not_given_back_twice() {
    let mut r = raw();
    // The programs say 4.4 GB between them, the card says 2.2.
    r.gpu.as_mut().unwrap().used = 2200 * MB;
    let s = build(&r);
    let gives = Gives::of(&s);
    let apps = s.families.iter().filter(|f| f.kind == Kind::App);
    let all: i64 = apps.map(|f| gives.back(f).vram).sum();
    assert!((all - s.vram.apps as i64).abs() < 100, "{all} of {}", s.vram.apps);
    // Chrome looks like 1.5 GB and gives half. Trusting the 1.5 would promise room that is not there.
    let short = need(GB, 16 * GB - 2200 * MB - VRAM_RESERVE + GB);
    let r = suggest(&s, short, &HashSet::new());
    assert!(r.close.len() > 1, "{:?}", r.close);
    // The headline and the drawing have to agree on what is left.
    let drawn: u64 = freeplay::ui::ready::blocks(&s, &s.vram, |f| f.vram, |k| r.close.iter().any(|c| c == k), None).iter().map(|b| b.size).sum();
    let left = (16 * GB - drawn - short.vram - VRAM_RESERVE) as i64;
    assert!((left - r.after.vram).abs() < 100, "drawn {left}, said {}", r.after.vram);
}

#[test]
fn reserved_memory_can_be_what_is_missing() {
    let mut r = raw();
    r.mem.commit = 47 * GB;
    let m = margin(&build(&r), need(4 * GB, 0));
    assert!(m.ram > 0 && m.commit < 0 && !m.fits());
    // Windows can grow the page file by itself, and that counts.
    r.mem.commit_room = 16 * GB;
    assert!(margin(&build(&r), need(4 * GB, 0)).fits());
}

#[test]
fn a_built_in_card_takes_its_memory_from_ram() {
    let mut r = raw();
    r.gpu.as_mut().unwrap().integrated = true;
    let s = build(&r);
    assert!(s.own_vram().is_none());
    let m = margin(&s, need(4 * GB, 2 * GB));
    assert_eq!(m.ram, (14 * GB - 6 * GB - RAM_RESERVE) as i64);
    assert_eq!(m.vram, 0);
}

#[test]
fn works_without_a_card_or_counters() {
    let mut r = raw();
    r.gpu = None;
    r.cores.clear();
    r.volumes.clear();
    r.missing = vec!["gpu"];
    let s = build(&r);
    assert!(margin(&s, need(4 * GB, 2 * GB)).fits());
    assert_eq!(limit(&s), Limit::Open);
    let _ = notes(&s, &HashMap::new(), &HashMap::new());
    r.mem = Default::default();
    r.procs.clear();
    let s = build(&r);
    assert!(suggest(&s, need(GB, 0), &HashSet::new()).close.is_empty());
}

#[test]
fn names_what_is_full() {
    let with = |f: fn(&mut freeplay::sys::Raw)| {
        let mut r = raw();
        f(&mut r);
        limit(&build(&r))
    };
    assert_eq!(with(|_| {}), Limit::Open);
    assert_eq!(with(|r| r.gpu.as_mut().unwrap().load = 97.0), Limit::Gpu);
    assert_eq!(with(|r| r.front_thread = 96.0), Limit::Cpu);
    assert_eq!(with(|r| r.gpu.as_mut().unwrap().used = 16 * GB - 100 * MB), Limit::Vram);
    assert_eq!(with(|r| r.mem.available = GB), Limit::Ram);
    // Little free RAM is fine until Windows starts reading it back from disk.
    assert_eq!(with(|r| r.mem.available = 3 * GB), Limit::Open);
    assert_eq!(with(|r| { r.mem.available = 3 * GB; r.mem.pages_in = 5000.0 }), Limit::Ram);
}

fn play(secs: u64, change: impl Fn(u64, &mut freeplay::sys::Raw)) -> Session {
    let t = Instant::now();
    let mut r = Recorder::new("steam:1".into(), "Game".into(), "game.exe".into(), false, &snap_at(t, 0, |_| {}));
    for i in 0..secs {
        assert!(r.push(&snap_at(t, i, |x| change(i, x))));
    }
    r.session()
}

#[test]
fn the_verdict_follows_the_measurements() {
    let gpu = play(100, |_, r| r.gpu.as_mut().unwrap().load = 98.0);
    assert_eq!(gpu.verdict().limit, Some(Limit::Gpu));
    // Memory trouble is named first even when the card is busy most of the time.
    let vram = play(100, |i, r| {
        let g = r.gpu.as_mut().unwrap();
        g.load = 98.0;
        if i % 4 == 0 {
            g.used = 16 * GB;
        }
    });
    assert_eq!(vram.verdict().limit, Some(Limit::Vram));
    assert!(vram.verdict().tips.iter().any(|t| t.contains("Chrome")), "names who held it");
    assert_eq!(play(20, |_, _| {}).verdict().limit, None, "too short to say");
    // Time in another window does not count.
    let away = play(100, |i, r| if i >= 40 { r.foreground = 30; r.front_thread = 99.0 });
    assert_eq!(away.shares().iter().find(|x| x.0 == Limit::Open).unwrap().1, 1.0);
}

#[test]
fn a_session_notes_events_once_and_keeps_the_peak() {
    let s = play(40, |i, r| {
        r.procs.iter_mut().find(|p| p.pid == 42).unwrap().private_ws = (1 + i / 10) * GB;
        if (5..15).contains(&i) {
            r.procs.iter_mut().find(|p| p.pid == 50).unwrap().cpu_time += 30_000_000;
        }
        if (20..25).contains(&i) {
            r.mem.available = GB;
        }
    });
    assert_eq!(s.peak.ram, 4 * GB);
    assert_eq!(s.events.len(), 2, "{:?}", s.events);
    assert!(s.events[0].text().contains("Discord"));
}

#[test]
fn a_measured_need_is_the_peak_of_real_sessions() {
    let mut a = play(130, |_, _| {});
    let mut b = play(130, |_, r| r.procs.iter_mut().find(|p| p.pid == 42).unwrap().private_ws = 6 * GB);
    let mut short = play(40, |_, r| r.procs.iter_mut().find(|p| p.pid == 42).unwrap().private_ws = 9 * GB);
    (a.begun, b.begun, short.begun) = (300, 200, 400);
    let all = [a, b, short];
    let (n, when) = measured(&all, "steam:1").unwrap();
    assert_eq!((n.ram, when), (6 * GB, 300), "the short one proves nothing");
    assert!(measured(&all, "steam:2").is_none());
}

#[test]
fn estimates_never_ask_for_most_of_a_small_machine() {
    for w in [Weight::Light, Weight::Medium, Weight::Heavy] {
        let n = w.need(8 * GB, 4 * GB);
        assert!(n.ram <= 5 * GB && n.vram <= 3 * GB, "{w:?} {n:?}");
    }
}

#[test]
fn notes_speak_only_when_there_is_something_to_say() {
    let s = snap();
    let none = HashMap::new();
    assert!(notes(&s, &HashMap::new(), &none).is_empty());
    let mut r = raw();
    r.volumes[0].free = 8 * GB;
    assert_eq!(notes(&build(&r), &HashMap::new(), &none)[0].go, Go::Disk('C'));
    r = raw();
    r.mem.commit = 46 * GB;
    assert_eq!(notes(&build(&r), &HashMap::new(), &none)[0].go, Go::None);
    let busy = HashMap::from([("discord.exe".to_string(), 12)]);
    assert_eq!(notes(&s, &HashMap::new(), &busy)[0].key.as_deref(), Some("discord.exe"));
    let first = HashMap::from([("chrome.exe".to_string(), (s.at, GB))]);
    assert_eq!(notes(&s, &first, &none)[0].key.as_deref(), Some("chrome.exe"), "it has grown");
}

fn installed() -> Vec<Game> {
    vec![Game {
        id: "steam:1".into(), name: "Game".into(), store: Store::Steam, dir: r"C:\Steam\steamapps\common\Game".into(),
        exe: None, bytes: GB, played: None, launch: None,
    }]
}

#[test]
fn finds_the_running_game_and_ends_by_itself() {
    let files = Files { dir: Some(dir("live")) };
    let mut l = Live::new(files.clone(), true);
    l.set_games(&installed());
    let t = Instant::now();
    for i in 0..60 {
        l.push(snap_at(t, i, |_| {}));
    }
    assert_eq!(l.rec.as_ref().unwrap().game(), "steam:1");
    for i in 60..75 {
        l.push(snap_at(t, i, |r| r.procs.retain(|p| p.pid != 42)));
    }
    assert!(l.rec.is_none());
    assert_eq!(l.done.len(), 1);
    assert_eq!(files.sessions().len(), 1, "kept on disk");
}

#[test]
fn stopping_by_hand_is_respected_until_the_game_closes() {
    let mut l = Live::new(Files::default(), true);
    l.set_games(&installed());
    let t = Instant::now();
    (0..5).for_each(|i| l.push(snap_at(t, i, |_| {})));
    l.stop(true);
    (5..10).for_each(|i| l.push(snap_at(t, i, |_| {})));
    assert!(l.rec.is_none(), "does not start again at once");
    l.push(snap_at(t, 10, |r| r.procs.retain(|p| p.pid != 42)));
    l.push(snap_at(t, 11, |_| {}));
    assert!(l.rec.is_some());
    let mut off = Live::new(Files::default(), false);
    off.set_games(&installed());
    (0..5).for_each(|i| off.push(snap_at(t, i, |_| {})));
    assert!(off.rec.is_none(), "automatic measuring is a choice");
}

#[test]
fn asks_about_an_unknown_game_after_a_while() {
    let mut l = Live::new(Files::default(), true);
    let t = Instant::now();
    let hard = |r: &mut freeplay::sys::Raw| {
        let p = r.procs.iter_mut().find(|p| p.pid == 42).unwrap();
        (p.gpu, p.private_ws) = (80.0, 3 * GB);
    };
    (0..19).for_each(|i| l.push(snap_at(t, i, hard)));
    assert!(l.suspect.is_none());
    (19..22).for_each(|i| l.push(snap_at(t, i, hard)));
    assert_eq!(l.suspect.as_ref().unwrap().1, "Game");
}

#[test]
fn settings_and_sessions_survive_bad_files() {
    let f = Files { dir: Some(dir("store")) };
    assert!(!f.settings().welcomed, "starts from nothing");
    let mut s = Settings { welcomed: true, ..Default::default() };
    s.keep.insert("discord.exe".into());
    f.save_settings(&s).unwrap();
    assert!(f.settings().keep.contains("discord.exe"));
    let x = play(40, |_, _| {});
    f.save_session(&x).unwrap();
    let d = f.dir.clone().unwrap();
    std::fs::write(d.join("sessions/1.json"), "{ half a file").unwrap();
    assert_eq!(f.sessions().len(), 1);
    assert!(d.join("sessions/1.json").exists(), "a file nobody understands is left alone");
    f.forget_session(x.begun).unwrap();
    assert!(f.sessions().is_empty());
    std::fs::write(d.join("settings.json"), "nonsense").unwrap();
    assert!(!f.settings().welcomed);
    // Settings from an older or newer version keep what is understood.
    std::fs::write(d.join("settings.json"), r#"{"welcomed":true,"new_thing":3,"lang":"klingon","keep":["a.exe"]}"#).unwrap();
    assert!(f.settings().welcomed && f.settings().keep.contains("a.exe"));
}

#[test]
fn long_sessions_are_thinned_without_losing_the_peak() {
    let mut s = play(300, |i, r| if i == 151 { r.mem.available = GB });
    let top = s.samples.iter().map(|x| x.ram).max();
    s.thin(50);
    assert!(s.samples.len() <= 50);
    assert_eq!(s.samples.iter().map(|x| x.ram).max(), top);
}

#[test]
fn the_map_fills_its_area_without_overlap() {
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
fn only_known_build_folders_can_be_recycled() {
    use freeplay::act::{Hands, check_recycle};
    let d = dir("recycle");
    let p = |s: &str| d.join(s).to_string_lossy().replace('/', "\\");
    std::fs::create_dir_all(d.join("app/target/debug")).unwrap();
    std::fs::create_dir_all(d.join("photos/target")).unwrap();
    std::fs::write(d.join("app/Cargo.toml"), "").unwrap();
    std::fs::write(d.join("app/target/CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55").unwrap();
    std::fs::write(d.join("app/target/debug/x.bin"), [0; 2000]).unwrap();
    let room = Some(2000);
    assert_eq!(check_recycle(&p("app/target"), 2000, room), Ok(()));
    for bad in [p("photos/target"), p("app"), p("gone"), "C:\\".into(), r"C:\Windows\System32".into(), "target".into(), format!(r"{}\..\target", p("app/target"))] {
        assert!(check_recycle(&bad, 10, room).is_err(), "{bad}");
    }
    assert!(check_recycle(&p("app/target"), 2001, room).is_err(), "larger than the Recycle Bin");
    assert!(check_recycle(&p("app/target"), 0, None).is_err(), "nobody knows whether there is a Recycle Bin");
    let h = Hands::pretend();
    h.recycle(&p("app/target"), 2000).unwrap();
    assert!(d.join("app/target/debug/x.bin").exists(), "pretending touches nothing");
}

#[test]
fn opens_only_known_kinds_of_places() {
    use freeplay::act::{Hands, Place};
    let h = Hands::pretend();
    for bad in [
        Place::Game("https://example.com".into()),
        Place::Game("file:///C:/x.exe".into()),
        Place::Folder(r"C:\does\not\exist".into()),
        Place::Program(r"C:\Windows\win.ini".into()),
    ] {
        assert!(h.open(&bad).is_err(), "{bad:?}");
    }
    h.open(&Place::Game("steam://rungameid/1".into())).unwrap();
}

/// Uses the real Recycle Bin, so it only runs when asked for:
/// `.\build.ps1 test --test logic -- --ignored`
#[test]
#[ignore = "puts a small made-up folder in the real Recycle Bin"]
fn a_made_up_build_folder_goes_to_the_real_bin() {
    let d = dir("freeplay-real-bin");
    std::fs::create_dir_all(d.join("app/target/debug")).unwrap();
    std::fs::write(d.join("app/Cargo.toml"), "").unwrap();
    std::fs::write(d.join("app/target/CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55").unwrap();
    std::fs::write(d.join("app/target/debug/x.bin"), [7; 2000]).unwrap();
    let p = d.join("app/target").to_string_lossy().replace('/', "\\");
    freeplay::act::Hands::Real.recycle(&p, 2000).unwrap();
    assert!(!d.join("app/target").exists() && d.join("app/Cargo.toml").exists());
}

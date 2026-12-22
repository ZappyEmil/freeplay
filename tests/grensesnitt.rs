//! Klikker seg gjennom appen via tilgjengelighetstreet, med oppdiktede data.
mod felles;
use felles::*;

use eframe::egui;
use egui_kittest::{Harness, kittest::Queryable};
use spillrom::session::Session;
use spillrom::ui::{App, Live, VIEWS, View, theme};

fn app() -> App {
    let mut l = Live::default();
    for _ in 0..6 {
        l.push(snap());
    }
    App::with_data(l, std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/testdata/ui"))
}

fn harness(size: [f32; 2]) -> Harness<'static, App> {
    Harness::builder()
        .with_size(size)
        .with_context_setup(theme::install)
        .build_ui_state(|ui, a: &mut App| a.show(ui), app())
}

fn label(v: View) -> &'static str {
    VIEWS.iter().find(|x| x.0 == v).unwrap().1
}

#[test]
fn every_view_opens_at_wide_and_narrow_size() {
    for size in [[1280.0, 820.0], [560.0, 460.0]] {
        let mut h = harness(size);
        for (v, name) in VIEWS {
            h.get_by_role_and_label(egui::Role::Tab, name).click();
            h.run_steps(3);
            assert_eq!(h.state().view, v, "{size:?}");
        }
    }
}

#[test]
fn number_keys_switch_views() {
    let mut h = harness([1280.0, 820.0]);
    h.key_press(egui::Key::Num2);
    h.run_steps(2);
    assert_eq!(h.state().view, View::Apps);
}

#[test]
fn need_to_suggestion_to_plan() {
    let mut h = harness([1280.0, 1000.0]);
    h.get_by_role_and_label(egui::Role::Tab, label(View::Fit)).click();
    h.run_steps(3);
    h.get_by_label("Krevende").click();
    h.run_steps(3);
    h.get_by_label_contains("Det holder å lukke");
    h.get_by_label("Legg forslaget i planen").click();
    h.run_steps(3);
    let n = h.state().plan.items.len();
    assert!(n > 0);
    h.get_by_role_and_label(egui::Role::Tab, &format!("Plan ({n})")).click();
    h.run_steps(3);
    h.get_by_label("Lagre planen som tekst").click();
    h.run_steps(3);
    assert!(h.state().toast.as_ref().unwrap().0.starts_with("Lagret"));
}

#[test]
fn keep_removes_app_from_suggestion() {
    let mut h = harness([1280.0, 1000.0]);
    h.state_mut().view = View::Fit;
    h.state_mut().need = spillrom::fit::Need { ram: 13 * GB, vram: 0 };
    h.run_steps(3);
    h.get_by_label("Behold").click();
    h.run_steps(3);
    assert_eq!(h.state().keep.len(), 1);
}

#[test]
fn suggestion_rows_do_not_overlap_the_button() {
    for w in [560.0, 620.0, 940.0, 1280.0] {
        let mut h = harness([w, 1400.0]);
        h.state_mut().view = View::Fit;
        h.state_mut().need = spillrom::fit::Need { ram: 19 * GB, vram: 0 };
        h.run_steps(3);
        let warn = h.get_all_by_label("Kan ha ulagret arbeid").next().expect("arbeidsapp i forslaget").rect();
        for b in h.get_all_by_label("Behold") {
            assert!(!b.rect().intersects(warn), "bredde {w}: {:?} dekker {warn:?}", b.rect());
        }
    }
}

#[test]
fn apps_can_be_filtered_and_opened() {
    let mut h = harness([1280.0, 820.0]);
    h.state_mut().view = View::Apps;
    h.state_mut().apps.filter = "chro".into();
    h.run_steps(3);
    assert!(h.query_by_label_contains("Discord,").is_none());
    h.get_by_label("Chrome, 3,0 GB RAM").click();
    h.run_steps(3);
    assert!(h.state().apps.open.contains("chrome.exe"));
    h.get_by_label("Til plan").click();
    h.run_steps(3);
    assert!(h.state().plan.has_app("chrome.exe"));
}

#[test]
fn scan_runs_through_the_text_field_path() {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("testdata").join("ui-skann");
    std::fs::create_dir_all(d.join("mappe")).unwrap();
    std::fs::write(d.join("mappe/fil.bin"), vec![1u8; 3 << 20]).unwrap();
    let mut h = harness([1280.0, 820.0]);
    h.state_mut().view = View::Disk;
    h.state_mut().disk.path = d.display().to_string();
    h.run_steps(3);
    h.get_by_label("Skann mappen").click();
    for _ in 0..200 {
        h.step();
        if !h.state().disk.trees.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(h.state().disk.trees[0].nodes[0].bytes, 3 << 20);
    h.run_steps(2);
    h.get_by_label("Lagre som referanse");
}

#[test]
fn bad_path_gives_a_message() {
    let mut h = harness([1280.0, 820.0]);
    h.state_mut().view = View::Disk;
    h.state_mut().disk.path = r"C:\finnes\virkelig\ikke".into();
    h.run_steps(3);
    h.get_by_label("Skann mappen").click();
    for _ in 0..100 {
        h.step();
        if h.state().disk.error.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run_steps(2);
    h.get_by_label_contains("Kan ikke lese");
}

#[test]
fn session_can_start_stop_and_feed_the_need() {
    let mut h = harness([1280.0, 1400.0]);
    h.state_mut().view = View::Session;
    h.run_steps(3);
    h.get_by_label("Start målingen").click();
    h.run_steps(3);
    {
        let live = h.state().live.clone();
        let mut l = live.lock().unwrap();
        l.session = Some(Session::new(std::time::Instant::now()));
        for _ in 0..8 {
            l.push(snap());
        }
    }
    h.run_steps(3);
    h.get_by_label("Stopp målingen").click();
    h.run_steps(3);
    h.get_by_label("Bruk toppen som behov").click();
    h.run_steps(3);
    assert_eq!(h.state().view, View::Fit);
    assert_eq!(h.state().need.ram, GB);
}

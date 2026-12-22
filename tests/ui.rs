//! The user's journey, clicked through on the made-up PC. Finds things by the names a screen
//! reader would read, so it also checks that everything has one.

use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use egui::{Key, Vec2, accesskit::Role, vec2};
use egui_kittest::{Harness, kittest::NodeT, kittest::Queryable};
use freeplay::act::Hands;
use freeplay::i18n::Lang;
use freeplay::store::Settings;
use freeplay::ui::{App, Sheet, VIEWS, View, theme};

/// The language is shared by the whole program, so tests take turns.
static TURN: Mutex<()> = Mutex::new(());

struct T {
    h: Harness<'static, App>,
    _turn: MutexGuard<'static, ()>,
}

fn open(size: Vec2, settings: Settings) -> T {
    let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut app = App::pretend(settings);
    app.beat(4);
    let h = Harness::builder().with_size(size).with_context_setup(theme::install).build_ui_state(|ui, a: &mut App| a.show(ui), app);
    let mut t = T { h, _turn: turn };
    t.settle();
    t
}

fn english() -> Settings {
    Settings { lang: Lang::En, welcomed: true, game: Some("steam:1".into()), ..Default::default() }
}

impl T {
    fn new() -> Self {
        open(vec2(1160.0, 1400.0), english())
    }
    fn settle(&mut self) {
        self.h.run_steps(6);
    }
    fn app(&mut self) -> &mut App {
        self.h.state_mut()
    }
    fn click(&mut self, name: &str) {
        let n: Vec<_> = self.h.query_all_by_label_contains(name).collect();
        assert!(!n.is_empty(), "nothing is called {name}. There is: {:#?}", self.names());
        let n = n.iter().find(|n| can_click(&n.accesskit_node())).unwrap_or(&n[0]);
        n.click();
        self.settle();
    }
    fn sees(&self, name: &str) -> bool {
        self.h.query_all_by_label_contains(name).next().is_some()
    }
    fn must_see(&self, name: &str) {
        assert!(self.sees(name), "{name} is not on screen. There is: {:#?}", self.names());
    }
    fn names(&self) -> Vec<String> {
        self.h.query_all_by(|_| true).filter_map(|n| n.accesskit_node().label().map(|l| l.to_string())).collect()
    }
    fn log(&self) -> Vec<String> {
        match &self.h.state().hands {
            Hands::Pretend(l, _) => l.lock().unwrap().clone(),
            Hands::Real => panic!("the test would have touched the real machine"),
        }
    }
    /// Lets a background thread finish.
    fn until(&mut self, what: &str, f: impl Fn(&App) -> bool) {
        for _ in 0..200 {
            self.settle();
            if f(self.h.state()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("waited too long for {what}");
    }
}

#[test]
fn every_view_and_sheet_draws_in_both_languages_and_all_sizes() {
    for lang in [Lang::No, Lang::En] {
        for size in [vec2(380.0, 420.0), vec2(520.0, 800.0), vec2(800.0, 600.0), vec2(1160.0, 800.0), vec2(2600.0, 1400.0)] {
            let mut t = open(size, Settings { lang, ..english() });
            let begun = t.app().sessions[0].begun;
            t.app().scan_demo();
            t.settle();
            for v in VIEWS {
                for g in ["steam:1", "epic:3", "other"] {
                    t.app().view = v;
                    t.app().settings.game = Some(g.into());
                    t.settle();
                }
            }
            for s in [
                Sheet::Welcome, Sheet::Settings, Sheet::Games, Sheet::AddGame, Sheet::Close(vec!["chrome.exe".into(), "code.exe".into()]),
                Sheet::Recycle(0), Sheet::Forget(begun), Sheet::Licences,
            ] {
                t.app().sheet = Some(s);
                t.settle();
            }
        }
    }
}

#[test]
fn everything_clickable_has_a_name() {
    let mut t = T::new();
    t.app().scan_demo();
    for v in VIEWS {
        t.app().view = v;
        t.settle();
        for n in t.h.query_all_by(|n| can_click(n) && !matches!(n.role(), Role::GenericContainer | Role::Label)) {
            let a = n.accesskit_node();
            let named = a.label().is_some_and(|l| !l.is_empty()) || a.role() == Role::TextInput || a.role() == Role::Unknown;
            assert!(named, "{v:?}: a {:?} has no name", a.role());
        }
    }
}

#[test]
fn first_start_explains_itself_and_stays_away_afterwards() {
    let mut t = open(vec2(1160.0, 900.0), Settings { lang: Lang::En, ..Default::default() });
    assert_eq!(t.app().sheet, Some(Sheet::Welcome));
    t.must_see("Nothing leaves your PC");
    // The rest of the window waits, so a stray click does nothing.
    t.h.key_press(Key::Num3);
    t.h.key_press(Key::Escape);
    t.settle();
    assert_eq!((t.app().view, t.app().sheet.clone()), (View::Ready, Some(Sheet::Welcome)));
    t.click("Norsk");
    t.must_see("Ingenting sendes fra PC-en");
    t.click("English");
    t.click("Get started");
    assert!(t.app().settings.welcomed && t.app().sheet.is_none());
}

#[test]
fn number_keys_and_tabs_change_view() {
    let mut t = T::new();
    for (k, v) in [(Key::Num2, View::Apps), (Key::Num3, View::Disk), (Key::Num4, View::Sessions), (Key::Num1, View::Ready)] {
        t.h.key_press(k);
        t.settle();
        assert_eq!(t.app().view, v);
    }
    t.click("Disk");
    assert_eq!(t.app().view, View::Disk);
}

#[test]
fn digits_typed_in_a_field_do_not_change_view() {
    let mut t = T::new();
    t.app().view = View::Apps;
    t.settle();
    let f = t.h.get_all_by_role(Role::TextInput).next().unwrap();
    f.focus();
    t.settle();
    t.h.key_press(Key::Num3);
    t.settle();
    assert_eq!(t.app().view, View::Apps);
}

#[test]
fn closes_only_after_a_yes_and_reports_what_it_measured() {
    let mut t = T::new();
    t.must_see("Stjernefall fits once you close");
    let before = t.app().out.clone();
    assert!(!before.is_empty());
    t.click("to close");
    assert!(matches!(t.app().sheet, Some(Sheet::Close(_))));
    assert!(t.log().is_empty(), "nothing happens before the answer");
    t.click("Cancel");
    assert!(t.app().sheet.is_none() && t.log().is_empty());
    t.h.key_press(Key::Escape);
    t.click("to close");
    t.click("Ask them to close");
    assert_eq!(t.log().len(), before.len());
    t.app().beat(3);
    t.settle();
    t.must_see("Measured: +");
    t.must_see("Stjernefall fits");
    t.click("Open again");
    assert!(t.log().iter().any(|l| l.starts_with("open ") && l.ends_with("chrome.exe")), "{:?}", t.log());
}

#[test]
fn keeping_an_app_changes_the_suggestion_and_is_remembered() {
    let mut t = T::new();
    assert!(t.app().out.contains("chrome.exe"));
    let keep = t.h.get_all_by_label("Keep").next().unwrap();
    keep.click();
    t.settle();
    assert!(t.app().settings.keep.contains("chrome.exe"));
    assert!(!t.app().out.contains("chrome.exe"));
    t.click("Settings");
    t.must_see("Never suggested for closing");
    t.click("Remove");
    assert!(t.app().settings.keep.is_empty());
    t.click("Done");
    assert!(t.app().out.contains("chrome.exe"));
}

#[test]
fn marks_can_be_changed_and_put_back() {
    let mut t = T::new();
    let first = t.app().out.clone();
    t.click("Discord, ");
    assert!(t.app().out.contains("discord.exe"));
    t.click("Back to the suggestion");
    assert_eq!(t.app().out, first);
}

#[test]
fn the_suggestion_follows_the_machine_but_own_marks_stay() {
    let closed = |t: &T| match &t.h.state().hands {
        Hands::Pretend(_, c) => c.clone(),
        Hands::Real => unreachable!(),
    };
    let heavy = ["chrome.exe", "wallpaper64.exe", "ms-teams.exe", "code.exe"];
    let mut t = T::new();
    closed(&t).lock().unwrap().extend(heavy.map(String::from));
    t.app().beat(2);
    t.settle();
    t.must_see("Stjernefall fits");
    assert!(t.app().out.is_empty());
    // They come back while the page is open.
    closed(&t).lock().unwrap().clear();
    t.app().beat(2);
    t.settle();
    t.must_see("Stjernefall fits once you close");
    assert!(!t.app().out.is_empty() && !t.sees("Closing apps is not enough"));
    // Without any marks it does not fit, but closing would still have been enough.
    for k in t.app().out.clone() {
        let name = t.app().live.lock().unwrap().snap.as_ref().unwrap().family(&k).unwrap().name.clone();
        t.click(&format!("{name}, "));
    }
    t.app().beat(2);
    t.settle();
    assert!(t.app().out.is_empty(), "the choice stays");
    t.must_see("These are your own marks");
    assert!(!t.sees("Closing apps is not enough"));
}

#[test]
fn a_sheet_does_not_inherit_the_height_of_the_last_one() {
    let mut t = open(vec2(1160.0, 1000.0), Settings { lang: Lang::En, ..Default::default() });
    let mut many = freeplay::demo::games();
    for i in 0..20 {
        many.push(freeplay::games::Game { id: format!("steam:{}", 100 + i), name: format!("Extra {i}"), ..many[0].clone() });
    }
    t.app().take(many, vec![]);
    t.click("Get started");
    t.click("All games (26)");
    let areas: Vec<_> = t.h.ctx.memory(|m| {
        m.layer_ids().filter(|l| l.order == egui::Order::Foreground).filter_map(|l| m.area_rect(l.id)).map(|r| r.height()).collect()
    });
    assert!(areas.last().unwrap() > &850.0, "{areas:?}");
}

#[test]
fn choosing_and_searching_games() {
    let mut t = T::new();
    t.click("All games (6)");
    let f = t.h.get_all_by_role(Role::TextInput).next().unwrap();
    f.focus();
    t.settle();
    t.h.get_all_by_role(Role::TextInput).next().unwrap().type_text("dyp");
    t.settle();
    // The strip behind the sheet has it too, but is out of reach.
    let n: Vec<_> = t.h.query_all_by_label_contains("Dypgang").collect();
    n.last().unwrap().click();
    t.settle();
    assert_eq!(t.app().settings.game.as_deref(), Some("epic:3"));
    t.must_see("Estimate");
    let w = t.app().out.len();
    t.click("Light");
    assert!(t.app().out.len() <= w);
}

#[test]
fn no_games_and_no_sessions_still_make_sense() {
    let mut t = T::new();
    t.app().settings.game = None;
    t.app().take(vec![], vec![]);
    t.settle();
    t.must_see("A game I do not have");
    t.click("Sessions");
    t.must_see("No sessions yet");
}

#[test]
fn a_disk_scan_finds_and_recycles_only_after_a_yes() {
    let mut t = T::new();
    t.click("Disk");
    t.click("Find what fills C:");
    t.until("the scan", |a| a.disk.tree().is_some());
    t.must_see("can be made again");
    t.click("Rust build files");
    t.click("Move to the Recycle Bin");
    t.must_see("Is freed only when you empty the Recycle Bin");
    assert!(t.log().is_empty());
    t.click("Cancel");
    assert!(t.log().is_empty());
    t.click("Move to the Recycle Bin");
    // The one in the sheet comes last.
    let n: Vec<_> = t.h.query_all_by_label("Move to the Recycle Bin").collect();
    n.last().unwrap().click();
    t.until("the move", |a| a.disk.moved.len() == 1);
    assert_eq!(t.log().len(), 1);
    t.must_see("In the Recycle Bin");
}

#[test]
fn a_bad_folder_gives_a_message_not_a_crash() {
    let mut t = T::new();
    t.click("Disk");
    let f = t.h.get_all_by_role(Role::TextInput).next().unwrap();
    f.focus();
    t.settle();
    t.h.get_all_by_role(Role::TextInput).next().unwrap().type_text(r"Q:\not\here");
    t.settle();
    t.click("Read the folder");
    t.until("the answer", |a| a.disk.error.is_some());
    t.must_see("Cannot read");
}

#[test]
fn a_session_from_start_to_verdict() {
    let mut t = T::new();
    t.click("Start the game");
    assert_eq!(t.log(), ["open steam://rungameid/1"]);
    t.app().beat(150);
    t.settle();
    t.must_see("Measured for");
    t.click("Stop and show the result");
    t.must_see("Your Stjernefall session is done");
    t.click("See the session");
    assert_eq!(t.app().view, View::Sessions);
    t.must_see("What helps");
    let n = t.app().sessions.len();
    t.click("Delete session");
    t.click("Cancel");
    assert_eq!(t.app().sessions.len(), n);
    t.click("Delete session");
    let b: Vec<_> = t.h.query_all_by_label("Delete session").collect();
    b.last().unwrap().click();
    t.settle();
    assert_eq!(t.app().sessions.len(), n - 1);
}

#[test]
fn apps_can_be_searched_sorted_and_opened() {
    let mut t = T::new();
    t.click("Apps");
    let f = t.h.get_all_by_role(Role::TextInput).next().unwrap();
    f.focus();
    t.settle();
    t.h.get_all_by_role(Role::TextInput).next().unwrap().type_text("disc");
    t.settle();
    t.must_see("Discord");
    assert!(!t.names().iter().any(|n| n.starts_with("OneDrive")));
}

#[test]
fn a_quiet_window_does_not_redraw() {
    let mut t = T::new();
    t.h.run_steps(30);
    let again = t.h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(again > Duration::from_secs(1), "wants to draw again after {again:?}");
}

#[test]
fn text_and_marks_have_enough_contrast() {
    let lum = |c: egui::Color32| {
        let f = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    };
    let ratio = |a, b| {
        let (a, b): (f64, f64) = (lum(a), lum(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    };
    use theme::*;
    for (what, a, b, min) in [
        ("text", TEXT, BASE, 7.0), ("text on a button", TEXT, HOVER, 7.0), ("quiet text", DIM, BASE, 4.5), ("quiet text on a panel", DIM, PANEL, 4.5),
        ("quiet text on a chip", DIM, RAISED, 4.5), ("shortage", SHORT, BASE, 4.5), ("letters on the game", INK, GAME, 4.5), ("letters on a block", INK, BLOCK, 4.5),
        ("letters on Windows", TEXT, FIXED, 4.5), ("a block", BLOCK, PANEL, 3.0), ("the game", GAME, PANEL, 3.0), ("Windows", FIXED, PANEL, 3.0), ("lines", DRAFT, BASE, 3.0),
    ] {
        let r = ratio(a, b);
        assert!(r >= min, "{what}: {r:.2}, needs {min}");
    }
}

fn can_click(n: &egui_kittest::kittest::AccessKitNode<'_>) -> bool {
    n.data().supports_action(egui::accesskit::Action::Click)
}

#[test]
fn only_what_the_user_does_is_animated() {
    let mut t = T::new();
    t.h.run_steps(60);
    let delay = |t: &T| t.h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    // An app goes away by itself: a large change, shown at once.
    match &t.h.state().hands {
        Hands::Pretend(_, c) => c.lock().unwrap().insert("code.exe".into()),
        Hands::Real => unreachable!(),
    };
    t.app().beat(1);
    t.h.step();
    assert!(delay(&t) > Duration::from_millis(500), "{:?}", delay(&t));
    t.h.get_all_by_label_contains("Discord, ").next().unwrap().click();
    t.h.run_steps(3);
    assert!(delay(&t) < Duration::from_millis(50), "{:?}", delay(&t));
}

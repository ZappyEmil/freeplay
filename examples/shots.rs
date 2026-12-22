//! Draws the app without a window, on the made-up PC, and saves each scene as PNG.
//!
//! `cargo run --example shots -- <folder> [name filter]`

use freeplay::act::Hands;
use freeplay::i18n::Lang;
use freeplay::render::Canvas;
use freeplay::store::Settings;
use freeplay::ui::{App, Sheet, View, theme};

struct Scene {
    name: &'static str,
    size: [f32; 2],
    scale: f32,
    lang: Lang,
    set: fn(&mut App, &egui::Context),
}

const S: Scene = Scene { name: "", size: [1160.0, 800.0], scale: 1.0, lang: Lang::No, set: |_, _| {} };

fn game(a: &mut App, id: &str) {
    a.settings.game = Some(id.into());
}

fn play(a: &mut App, id: &str, secs: u32) {
    if let Some(d) = &a.demo {
        d.lock().unwrap().playing = Some(id.into());
    }
    a.beat(secs);
}

fn scan(a: &mut App, c: &egui::Context, root: &str) {
    a.view = View::Disk;
    a.disk.root = Some(root.into());
    let s = a.live.lock().unwrap().snap.clone().unwrap();
    a.scan(root, &s, c);
}

fn scenes() -> Vec<Scene> {
    vec![
        Scene { name: "01-klar", set: |a, _| game(a, "steam:1"), ..S },
        Scene { name: "02-klar-passer", set: |a, _| game(a, "steam:4"), ..S },
        Scene { name: "03-klar-anslag", set: |a, _| game(a, "epic:3"), ..S },
        Scene { name: "04-spiller", set: |a, _| { a.hands.ask_to_close(a.live.lock().unwrap().snap.clone().unwrap().family("chrome.exe").unwrap()).unwrap(); play(a, "steam:2", 150) }, ..S },
        Scene { name: "05-apper", set: |a, _| { a.view = View::Apps; a.apps.open = Some("chrome.exe".into()) }, ..S },
        Scene { name: "06-disk", set: |a, _| a.view = View::Disk, ..S },
        Scene { name: "07-disk-lest", size: [1160.0, 1250.0], set: |a, c| scan(a, c, "C:\\"), ..S },
        Scene { name: "08-okter", size: [1160.0, 1100.0], set: |a, _| a.view = View::Sessions, ..S },
        Scene { name: "09-velkommen", set: |a, _| a.sheet = Some(Sheet::Welcome), ..S },
        Scene { name: "10-innstillinger", set: |a, _| a.sheet = Some(Sheet::Settings), ..S },
        Scene { name: "11-velg-spill", set: |a, _| a.sheet = Some(Sheet::Games), ..S },
        Scene { name: "12-lukk", set: |a, _| a.sheet = Some(Sheet::Close(vec!["chrome.exe".into(), "code.exe".into(), "wallpaper64.exe".into()])), ..S },
        Scene { name: "13-lukket", set: |a, _| {
            game(a, "steam:1");
            let s = a.live.lock().unwrap().snap.clone().unwrap();
            a.ask(&s, &["chrome.exe".into()]);
            a.beat(3);
        }, ..S },
        Scene { name: "14-smal", size: [520.0, 900.0], set: |a, _| game(a, "steam:1"), ..S },
        Scene { name: "15-smal-disk", size: [520.0, 1500.0], set: |a, c| scan(a, c, "C:\\"), ..S },
        Scene { name: "16-smal-okter", size: [520.0, 1300.0], set: |a, _| a.view = View::Sessions, ..S },
        Scene { name: "17-smal-apper", size: [520.0, 900.0], set: |a, _| { a.view = View::Apps; a.apps.open = Some("chrome.exe".into()) }, ..S },
        Scene { name: "18-200", size: [960.0, 640.0], scale: 2.0, set: |a, _| game(a, "steam:1"), ..S },
        Scene { name: "19-125", size: [1100.0, 700.0], scale: 1.25, set: |a, _| a.view = View::Sessions, ..S },
        Scene { name: "20-en-ready", lang: Lang::En, set: |a, _| game(a, "steam:1"), ..S },
        Scene { name: "21-en-apps", lang: Lang::En, set: |a, _| a.view = View::Apps, ..S },
        Scene { name: "22-en-disk", size: [1160.0, 1000.0], lang: Lang::En, set: |a, c| { scan(a, c, "C:\\"); a.disk.open = Some(1) }, ..S },
        Scene { name: "23-en-sessions", size: [1160.0, 1000.0], lang: Lang::En, set: |a, _| a.view = View::Sessions, ..S },
        Scene { name: "24-tom", set: |a, _| { a.take(vec![], vec![]); a.view = View::Sessions }, ..S },
        Scene { name: "25-ingen-spill", set: |a, _| a.take(vec![], vec![]), ..S },
        Scene { name: "26-smal-lukk", size: [520.0, 560.0], set: |a, _| a.sheet = Some(Sheet::Close(vec!["chrome.exe".into(), "code.exe".into()])), ..S },
        Scene { name: "27-papirkurv", size: [1160.0, 800.0], set: |a, c| { scan(a, c, "C:\\"); a.sheet = Some(Sheet::Recycle(1)) }, ..S },
        Scene { name: "28-stor", size: [2200.0, 1200.0], set: |a, _| game(a, "steam:1"), ..S },
        Scene { name: "29-ferdig-okt", set: |a, _| { play(a, "steam:1", 200); a.live.lock().unwrap().stop(true); a.demo.as_ref().unwrap().lock().unwrap().playing = None; a.beat(2) }, ..S },
    ]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = std::path::PathBuf::from(args.first().expect("give a folder"));
    std::fs::create_dir_all(&dir).unwrap();
    std::thread::scope(|s| {
        // The language is shared, so scenes in different languages must not run side by side.
        for lang in [Lang::No, Lang::En] {
            let list: Vec<Scene> = scenes().into_iter().filter(|x| x.lang == lang && args.get(1).is_none_or(|f| x.name.contains(f.as_str()))).collect();
            let jobs: Vec<_> = list.into_iter().map(|x| { let dir = &dir; s.spawn(move || shot(&x, dir)) }).collect();
            jobs.into_iter().for_each(|j| j.join().unwrap());
        }
    });
}

fn shot(x: &Scene, dir: &std::path::Path) {
    let ctx = egui::Context::default();
    theme::install(&ctx);
    let mut app = App::pretend(Settings { lang: x.lang, welcomed: true, ..Default::default() });
    assert!(matches!(app.hands, Hands::Pretend(..)));
    app.beat(4);
    (x.set)(&mut app, &ctx);
    let mut canvas = Canvas::default();
    let (w, h) = ((x.size[0] * x.scale) as usize, (x.size[1] * x.scale) as usize);
    for i in 0..8 {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, x.size.into())),
            time: Some(i as f64),
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(x.scale);
        let mut out = ctx.run_ui(input, |ui| app.show(ui));
        let prims = ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        canvas.resize(w, h);
        canvas.load(&out.textures_delta);
        canvas.paint(&prims, out.pixels_per_point, theme::BASE);
        canvas.unload(&mut out.textures_delta);
    }
    let f = std::fs::File::create(dir.join(format!("{}.png", x.name))).unwrap();
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&canvas.rgba()).unwrap();
}

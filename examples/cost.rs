//! What one second of Freeplay costs, part by part. `cargo run --profile quick --example cost`

use std::time::Instant;

use freeplay::live::Live;
use freeplay::render::Canvas;
use freeplay::store::{Files, Settings};
use freeplay::ui::{App, theme};
use freeplay::{model, sys};

fn main() {
    let ms = |t: Instant, n: u32| t.elapsed().as_secs_f64() * 1000.0 / n as f64;
    let mut r = sys::Reader::new();
    let mut prev = r.read();
    let startup = sys::startup::programs();
    let mut live = Live::new(Files::default(), true);
    live.set_games(&freeplay::games::installed(&sys::volumes(), &[]));
    const N: u32 = 12;
    let (mut read, mut build, mut push) = (0.0, 0.0, 0.0);
    for _ in 0..N {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let t = Instant::now();
        let raw = r.read();
        read += ms(t, N);
        let t = Instant::now();
        let s = model::build(&raw, Some(&prev), &startup);
        build += ms(t, N);
        let t = Instant::now();
        live.push(s);
        push += ms(t, N);
        prev = raw;
    }
    let t = Instant::now();
    (0..N).for_each(|_| drop(sys::windows::with_visible_window()));
    let windows = ms(t, N);
    println!("read {read:.2} ms (windows {windows:.2}), build {build:.2} ms, detect {push:.2} ms");

    let ctx = egui::Context::default();
    theme::install(&ctx);
    let mut app = App::pretend(Settings { welcomed: true, ..Default::default() });
    app.beat(3);
    let mut canvas = Canvas::default();
    canvas.resize(1160, 800);
    let mut sums = [0.0; 3];
    for i in 0..40 {
        if i % 2 == 0 {
            app.beat(1);
        }
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1160.0, 800.0))), time: Some(i as f64), ..Default::default() };
        let t = Instant::now();
        let mut out = ctx.run_ui(input, |ui| app.show(ui));
        let a = ms(t, 1);
        let t = Instant::now();
        let prims = ctx.tessellate(std::mem::take(&mut out.shapes), 1.0);
        let b = ms(t, 1);
        let t = Instant::now();
        canvas.load(&out.textures_delta);
        let rows = canvas.paint(&prims, 1.0, theme::BASE);
        canvas.unload(&mut out.textures_delta);
        let c = ms(t, 1);
        if i > 3 {
            for (s, v) in sums.iter_mut().zip([a, b, c]) {
                *s += v / 36.0;
            }
        }
        if i == 0 || i == 39 {
            println!("frame {i}: ui {a:.2}, tessellate {b:.2}, paint {c:.2} ms, {} rows changed", rows.iter().map(|r| r.1).sum::<usize>());
        }
    }
    println!("mean frame: ui {:.2}, tessellate {:.2}, paint {:.2} ms", sums[0], sums[1], sums[2]);
    let mut clock = 100.0;
    for sheet in [None, Some(freeplay::ui::Sheet::Welcome)] {
        app.sheet = sheet.clone();
        for _ in 0..4 {
            println!("{sheet:?}: {:?} frames, ms", settle(&mut app, &ctx, &mut canvas, &mut clock));
        }
    }
}

/// Frames egui asks for after new figures arrive, and what they cost in all.
fn settle(app: &mut App, ctx: &egui::Context, canvas: &mut Canvas, clock: &mut f64) -> (u32, f64) {
    app.beat(1);
    let begun = Instant::now();
    let mut n = 0;
    loop {
        n += 1;
        *clock += 0.012;
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1160.0, 800.0))), time: Some(*clock), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| app.show(ui));
        let prims = ctx.tessellate(std::mem::take(&mut out.shapes), 1.0);
        canvas.load(&out.textures_delta);
        canvas.paint(&prims, 1.0, theme::BASE);
        canvas.unload(&mut out.textures_delta);
        let again = out.viewport_output.values().any(|v| v.repaint_delay < std::time::Duration::from_millis(100));
        if !again || n > 200 {
            *clock += 0.7;
            return (n, begun.elapsed().as_secs_f64() * 1000.0);
        }
    }
}

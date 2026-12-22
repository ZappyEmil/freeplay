#![windows_subsystem = "windows"]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use spillrom::ui::{App, VIEWS, View};

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let opt = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned();

    // spillrom.exe --maaling fil.txt : skriver én måling til fil og avslutter.
    if let Some(p) = opt("--maaling") {
        std::fs::write(&p, spillrom::snapshot_text()).expect("kunne ikke skrive målingen");
        return Ok(());
    }
    // spillrom.exe --bilder mappe [--bredde 1280 --hoyde 800] [--skann sti] : tar bilde av hver visning.
    let shots = opt("--bilder").map(PathBuf::from);
    let num = |n: &str, d: f32| opt(n).and_then(|v| v.parse().ok()).unwrap_or(d);
    let size = [num("--bredde", 1280.0), num("--hoyde", 820.0)];
    let scan = opt("--skann");

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Spillrom")
            .with_inner_size(size)
            .with_min_inner_size([560.0, 460.0])
            .with_icon(spillrom::ui::theme::icon()),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: graphics(),
        ..Default::default()
    };
    eframe::run_native(
        "Spillrom",
        options,
        Box::new(move |cc| {
            let app = App::start(&cc.egui_ctx);
            Ok(match shots {
                Some(dir) => Box::new(Shots::new(app, dir, scan)) as Box<dyn eframe::App>,
                None => Box::new(app),
            })
        }),
    )
}

/// Direct3D 12. OpenGL ga hvitt vindu på maskinen appen er laget for.
fn graphics() -> eframe::egui_wgpu::WgpuConfiguration {
    let mut c = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(n) = &mut c.wgpu_setup {
        n.instance_descriptor.backends = wgpu::Backends::DX12;
        // Målt her: innebygd grafikk sparte 30 MB skjermminne på spillkortet, men kostet 90 MB mer RAM.
        n.power_preference = wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::HighPerformance);
        // Små minneblokker. Standardvalget setter av plass som et spill, ikke som et lite vindu.
        let base = n.device_descriptor.clone();
        n.device_descriptor = Arc::new(move |a| wgpu::DeviceDescriptor { memory_hints: wgpu::MemoryHints::MemoryUsage, ..base(a) });
    }
    c
}

/// Går gjennom visningene i det ekte vinduet og lagrer bilder til kontroll.
struct Shots {
    app: App,
    dir: PathBuf,
    scan: Option<String>,
    step: usize,
    wait: u32,
    done: Arc<Mutex<bool>>,
}

impl Shots {
    fn new(app: App, dir: PathBuf, scan: Option<String>) -> Self {
        std::fs::create_dir_all(&dir).expect("kunne ikke lage bildemappen");
        Self { app, dir, scan, step: 0, wait: 0, done: Arc::new(Mutex::new(false)) }
    }

    fn prepare(&mut self, ctx: &egui::Context) {
        let snap = self.app.live.lock().unwrap().snap.clone();
        let Some(s) = snap else { return };
        match VIEWS[self.step].0 {
            View::Now => {
                self.app.live.lock().unwrap().session = Some(spillrom::session::Session::new(std::time::Instant::now()));
                if let Some(p) = self.scan.take() {
                    self.app.start_scan(p.into(), 0, s.gpu.as_ref().map_or(String::new(), |g| g.name.clone()), ctx);
                }
            }
            View::Fit => {
                let gb = spillrom::model::GB;
                self.app.need = spillrom::fit::Need { ram: (18.0 * gb) as u64, vram: (13.0 * gb) as u64 };
            }
            View::Disk => self.app.need = Default::default(),
            View::Plan => {
                for f in s.families.iter().filter(|f| f.closable() && !f.is_work()).take(2) {
                    self.app.plan.toggle_app(f);
                }
                if let Some(t) = self.app.disk.trees.last().cloned() {
                    for h in t.hits.iter().filter(|h| h.class.plannable()).take(2) {
                        self.app.plan.toggle_hit(h, t.letter());
                    }
                }
            }
            _ => {}
        }
    }
}

impl eframe::App for Shots {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ctx.request_repaint_after(Duration::from_millis(100));
        let ready = self.app.live.lock().unwrap().history.len() >= 6;
        if ready && self.step < VIEWS.len() {
            if std::mem::take(&mut *self.done.lock().unwrap()) {
                self.step += 1;
                self.wait = 0;
                if self.step == VIEWS.len() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
            }
            self.app.view = VIEWS[self.step].0;
            if self.wait == 0 {
                self.prepare(&ctx);
            }
            let busy = VIEWS[self.step].0 == View::Disk && self.app.disk.job.is_some();
            if !busy {
                self.wait += 1;
            }
            if self.wait == 8 {
                let (done, path) = (self.done.clone(), self.dir.join(format!("{}.png", self.step + 1)));
                ctx.request_screenshot(move |img| {
                    save_png(&path, &img);
                    *done.lock().unwrap() = true;
                });
            }
        }
        self.app.show(ui);
    }
}

fn save_png(path: &std::path::Path, img: &egui::ColorImage) {
    let f = std::fs::File::create(path).expect("kunne ikke lage bildefilen");
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), img.resolution()[0] as u32, img.resolution()[1] as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    let data: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
    e.write_header().and_then(|mut w| w.write_image_data(&data)).expect("kunne ikke skrive bildet");
}

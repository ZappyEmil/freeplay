//! The window: turns Windows messages into egui input, and copies finished rows to the screen.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_winit::winit;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Icon, Theme, Window, WindowId};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;

use crate::render::Canvas;
use crate::ui::{App, theme};

pub enum Wake {
    /// egui wants a new frame after this long.
    Repaint(Duration),
    Access(egui_winit::accesskit_winit::Event),
}
impl From<egui_winit::accesskit_winit::Event> for Wake {
    fn from(e: egui_winit::accesskit_winit::Event) -> Self {
        Wake::Access(e)
    }
}

/// Animations are capped here. There is no vertical sync to wait for.
const FRAME: Duration = Duration::from_millis(12);

struct Shell {
    app: App,
    ctx: egui::Context,
    proxy: EventLoopProxy<Wake>,
    open: Option<Open>,
    size: [f32; 2],
    due: Option<Instant>,
    last: Instant,
}

struct Open {
    window: Arc<Window>,
    state: egui_winit::State,
    info: egui::ViewportInfo,
    canvas: Canvas,
    hwnd: HWND,
}

pub fn run(app: App, ctx: egui::Context, size: [f32; 2]) -> Result<(), String> {
    let events = EventLoop::<Wake>::with_user_event().build().map_err(|e| e.to_string())?;
    let proxy = events.create_proxy();
    let p = proxy.clone();
    ctx.set_request_repaint_callback(move |r| {
        let _ = p.send_event(Wake::Repaint(r.delay));
    });
    let mut shell = Shell { app, ctx, proxy, open: None, size, due: None, last: Instant::now() };
    events.run_app(&mut shell).map_err(|e| e.to_string())
}

impl Shell {
    fn schedule(&mut self, after: Duration) {
        let Some(at) = Instant::now().checked_add(after) else { return };
        let at = at.max(self.last + FRAME);
        self.due = Some(self.due.map_or(at, |d| d.min(at)));
    }

    fn frame(&mut self, el: &ActiveEventLoop, everything: bool) {
        self.due = None;
        let Some(o) = &mut self.open else { return };
        let px = o.window.inner_size();
        let hidden = px.width == 0 || px.height == 0 || o.window.is_minimized() == Some(true);
        self.app.set_hidden(hidden);
        if hidden {
            return;
        }
        self.last = Instant::now();
        egui_winit::update_viewport_info(&mut o.info, &self.ctx, &o.window, false);
        let mut input = o.state.take_egui_input(&o.window);
        input.viewports = std::iter::once((egui::ViewportId::ROOT, o.info.clone())).collect();
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| app.show(ui));
        o.info.events.clear();
        o.state.handle_platform_output_with_event_loop(&o.window, el, std::mem::take(&mut out.platform_output));
        let prims = self.ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        o.canvas.resize(px.width as usize, px.height as usize);
        o.canvas.load(&out.textures_delta);
        let changed = o.canvas.paint(&prims, out.pixels_per_point, theme::BASE);
        o.canvas.unload(&mut out.textures_delta);
        if everything {
            present(o.hwnd, &o.canvas, &[(0, o.canvas.h)]);
        } else {
            present(o.hwnd, &o.canvas, &changed);
        }
        let mut again = Duration::MAX;
        for (_, v) in out.viewport_output {
            again = again.min(v.repaint_delay);
            let mut asked = vec![];
            egui_winit::process_viewport_commands(&self.ctx, &mut o.info, v.commands, &o.window, &mut asked);
        }
        if o.info.close_requested() {
            el.exit();
        }
        if again < Duration::from_secs(3600) {
            self.schedule(again);
        }
    }
}

impl ApplicationHandler<Wake> for Shell {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.open.is_some() {
            return;
        }
        let icon = theme::icon(32);
        let icon = Icon::from_rgba(icon.0, icon.1, icon.1).ok();
        let screen = el.primary_monitor().map(|m| m.size().to_logical::<f32>(m.scale_factor()));
        let (w, h) = screen.map_or((self.size[0], self.size[1]), |s| (self.size[0].min(s.width - 40.0), self.size[1].min(s.height - 90.0)));
        let attrs = Window::default_attributes()
            .with_title("Spillrom")
            .with_inner_size(LogicalSize::new(w.max(520.0), h.max(420.0)))
            .with_min_inner_size(LogicalSize::new(520.0, 420.0))
            .with_window_icon(icon)
            .with_theme(Some(Theme::Dark))
            // Shown after the first frame, so there is never an empty flash.
            .with_visible(false);
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("could not open a window: {e}");
                return el.exit();
            }
        };
        let hwnd = match window.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get() as HWND,
            _ => return el.exit(),
        };
        tint_title_bar(hwnd);
        let scale = Some(window.scale_factor() as f32);
        let mut state = egui_winit::State::new(self.ctx.clone(), egui::ViewportId::ROOT, &window, scale, Some(Theme::Dark), Some(8192));
        state.init_accesskit(el, &window, self.proxy.clone());
        let mut info = egui::ViewportInfo::default();
        egui_winit::update_viewport_info(&mut info, &self.ctx, &window, true);
        self.open = Some(Open { window, state, info, canvas: Canvas::default(), hwnd });
        self.frame(el, false);
        if let Some(o) = &self.open {
            o.window.set_visible(true);
        }
        self.frame(el, true);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        match &e {
            WindowEvent::RedrawRequested => return self.frame(el, true),
            WindowEvent::CloseRequested => {
                if let Some(o) = &self.open {
                    let s: LogicalSize<f32> = o.window.inner_size().to_logical(o.window.scale_factor());
                    if o.window.is_minimized() != Some(true) && !o.window.is_maximized() {
                        self.app.closing([s.width, s.height]);
                    } else {
                        self.app.closing(self.size);
                    }
                }
                return el.exit();
            }
            _ => {}
        }
        let Some(o) = &mut self.open else { return };
        let r = o.state.on_window_event(&o.window, &e);
        if let WindowEvent::Resized(PhysicalSize { width: 1.., height: 1.. }) = e {
            // Drawn at once, so the content follows the edge while the user drags it.
            return self.frame(el, true);
        }
        if r.repaint {
            self.schedule(Duration::ZERO);
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, e: Wake) {
        match e {
            Wake::Repaint(d) => self.schedule(d),
            Wake::Access(e) => {
                use egui_winit::accesskit_winit::WindowEvent as A;
                let Some(o) = &mut self.open else { return };
                match e.window_event {
                    A::InitialTreeRequested => self.ctx.enable_accesskit(),
                    A::ActionRequested(r) => o.state.on_accesskit_action_request(r),
                    A::AccessibilityDeactivated => self.ctx.disable_accesskit(),
                }
                self.schedule(Duration::ZERO);
            }
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.due.is_some_and(|d| d <= Instant::now()) {
            self.frame(el, false);
        }
        el.set_control_flow(self.due.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

fn tint_title_bar(hwnd: HWND) {
    let bgr = |c: egui::Color32| c.r() as u32 | (c.g() as u32) << 8 | (c.b() as u32) << 16;
    // 35 = caption colour, 34 = border colour. Windows 10 ignores both.
    for (id, c) in [(35, theme::BASE), (34, theme::LINE)] {
        let v = bgr(c);
        unsafe { DwmSetWindowAttribute(hwnd, id, (&raw const v).cast(), 4) };
    }
}

fn present(hwnd: HWND, c: &Canvas, rows: &[(usize, usize)]) {
    if rows.is_empty() || c.w == 0 {
        return;
    }
    unsafe {
        let dc = GetDC(hwnd);
        for (y, h) in rows {
            let mut i: BITMAPINFO = std::mem::zeroed();
            i.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: c.w as i32,
                biHeight: -(*h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let px = &c.px[y * c.w..(y + h) * c.w];
            SetDIBitsToDevice(dc, 0, *y as i32, c.w as u32, *h as u32, 0, 0, 0, *h as u32, px.as_ptr().cast(), &i, DIB_RGB_COLORS);
        }
        ReleaseDC(hwnd, dc);
    }
}

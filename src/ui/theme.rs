//! Colours, type and the icon.
//!
//! The look is an engineering drawing of a clearance: what is taken is solid, what is free is an
//! open gap with a dimension line. Only the game has a colour, so the eye always finds it.

use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke};

pub const BASE: Color32 = Color32::from_rgb(0x10, 0x1a, 0x1c);
pub const PANEL: Color32 = Color32::from_rgb(0x16, 0x22, 0x25);
pub const RAISED: Color32 = Color32::from_rgb(0x1f, 0x2e, 0x32);
pub const HOVER: Color32 = Color32::from_rgb(0x2a, 0x3c, 0x41);
pub const LINE: Color32 = Color32::from_rgb(0x2b, 0x3c, 0x40);
/// Dimension lines and other thin drawing.
pub const DRAFT: Color32 = Color32::from_rgb(0x7f, 0x96, 0x98);

pub const TEXT: Color32 = Color32::from_rgb(0xf3, 0xee, 0xe2);
pub const DIM: Color32 = Color32::from_rgb(0xa8, 0xb4, 0xb2);
pub const INK: Color32 = Color32::from_rgb(0x12, 0x1b, 0x1d);

/// Apps the user can do something about.
pub const BLOCK: Color32 = Color32::from_rgb(0xd8, 0xd0, 0xbe);
/// Windows, services and everything else that stays.
pub const FIXED: Color32 = Color32::from_rgb(0x5c, 0x6d, 0x6f);
pub const GAME: Color32 = Color32::from_rgb(0xff, 0xb8, 0x1c);
pub const SHORT: Color32 = Color32::from_rgb(0xff, 0x6a, 0x5c);

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn install(ctx: &egui::Context) {
    let mut f = FontDefinitions::empty();
    let mut add = |id: &str, mut d: FontData| {
        // Hinting closes the gap under the dot of an "i" in small sizes, so it reads as "I".
        d.tweak.hinting = Some(false);
        f.font_data.insert(id.into(), Arc::new(d));
    };
    // Barlow by Jeremy Tribby, SIL Open Font License. Figures are remapped to equal widths.
    add("regular", FontData::from_static(include_bytes!("../../assets/fonts/Barlow-Regular.ttf")));
    add("medium", FontData::from_static(include_bytes!("../../assets/fonts/Barlow-Medium.ttf")));
    add("bold", FontData::from_static(include_bytes!("../../assets/fonts/Barlow-SemiBold.ttf")));
    // App and folder names can be in any script. Windows' own font covers the rest.
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let more = std::fs::read(format!(r"{dir}\Fonts\segoeui.ttf")).ok();
    let has = more.is_some();
    if let Some(b) = more {
        add("segoe", FontData::from_owned(b));
    }
    let list = |id: &str| if has { vec![id.to_string(), "segoe".into()] } else { vec![id.to_string()] };
    f.families.insert(FontFamily::Proportional, list("regular"));
    f.families.insert(FontFamily::Monospace, list("regular"));
    f.families.insert(FontFamily::Name("medium".into()), list("medium"));
    f.families.insert(FontFamily::Name("bold".into()), list("bold"));
    ctx.set_fonts(f);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        use egui::TextStyle::*;
        s.text_styles = [(Heading, bold(22.0)), (Body, body(15.0)), (Button, medium(15.0)), (Small, body(13.0)), (Monospace, body(15.0))].into();
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.menu_margin = egui::Margin::same(6);
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.25;
        let v = &mut s.visuals;
        v.panel_fill = BASE;
        v.window_fill = RAISED;
        v.window_stroke = Stroke::new(1.0, HOVER);
        v.extreme_bg_color = PANEL;
        v.text_edit_bg_color = Some(PANEL);
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = Color32::from_rgb(0x3a, 0x55, 0x5b);
        v.selection.stroke = Stroke::new(1.5, TEXT);
        for (w, fill) in [
            (&mut v.widgets.noninteractive, PANEL),
            (&mut v.widgets.inactive, RAISED),
            (&mut v.widgets.hovered, HOVER),
            (&mut v.widgets.active, HOVER),
            (&mut v.widgets.open, HOVER),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::NONE;
            w.corner_radius = CornerRadius::same(3);
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, HOVER);
    });
}

/// The mark: a block, the game, and the clearance to the wall. Square RGBA, `n` pixels wide.
pub fn icon(n: u32) -> (Vec<u8>, u32) {
    // Shapes in 32nds: left, top, right, bottom, corner radius, colour.
    let shapes = [
        (0.0, 0.0, 32.0, 32.0, 6.5, BASE),
        (5.0, 9.0, 12.0, 23.0, 0.8, BLOCK),
        (13.5, 9.0, 21.0, 23.0, 0.8, GAME),
        (25.5, 6.0, 28.0, 26.0, 0.6, TEXT),
    ];
    let inside = |x: f32, y: f32, s: &(f32, f32, f32, f32, f32, Color32)| {
        let (dx, dy) = ((s.0 + s.4 - x).max(x - s.2 + s.4).max(0.0), (s.1 + s.4 - y).max(y - s.3 + s.4).max(0.0));
        dx * dx + dy * dy <= s.4 * s.4
    };
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    const S: u32 = 5;
    for y in 0..n {
        for x in 0..n {
            let mut sum = [0u32; 4];
            for k in 0..S * S {
                let at = |v: u32, i: u32| (v as f32 + (i as f32 + 0.5) / S as f32) * 32.0 / n as f32;
                let (px, py) = (at(x, k % S), at(y, k / S));
                if let Some(s) = shapes.iter().rev().find(|s| inside(px, py, s)) {
                    let c = s.5;
                    for (a, b) in sum.iter_mut().zip([c.r(), c.g(), c.b(), 255]) {
                        *a += b as u32;
                    }
                }
            }
            let hits = (sum[3] / 255).max(1);
            out.extend([(sum[0] / hits) as u8, (sum[1] / hits) as u8, (sum[2] / hits) as u8, (sum[3] / (S * S)) as u8]);
        }
    }
    (out, n)
}

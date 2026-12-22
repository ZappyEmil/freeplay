use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke};

pub const BG: Color32 = Color32::from_rgb(0x12, 0x14, 0x17);
pub const PANEL: Color32 = Color32::from_rgb(0x1a, 0x1c, 0x1f);
pub const RAISED: Color32 = Color32::from_rgb(0x25, 0x28, 0x2d);
pub const HOVER: Color32 = Color32::from_rgb(0x2f, 0x33, 0x39);
pub const LINE: Color32 = Color32::from_rgb(0x2c, 0x30, 0x35);
pub const TEXT: Color32 = Color32::from_rgb(0xec, 0xee, 0xf0);
pub const DIM: Color32 = Color32::from_rgb(0xa9, 0xaf, 0xb7);
pub const INK: Color32 = Color32::from_rgb(0x0b, 0x0e, 0x12);

// Validert mot flaten med tre serier om gangen.
pub const APPS: Color32 = Color32::from_rgb(0x33, 0x8c, 0xed);
pub const WINDOWS: Color32 = Color32::from_rgb(0x00, 0xa8, 0x88);
pub const NEED: Color32 = Color32::from_rgb(0xe7, 0x66, 0x24);
pub const REBUILD: Color32 = WINDOWS;
pub const REVIEW: Color32 = NEED;
pub const UNKNOWN: Color32 = Color32::from_rgb(0x6b, 0x72, 0x7b);
pub const CACHE: Color32 = Color32::from_rgb(0x33, 0x41, 0x52);

pub const WARN: Color32 = Color32::from_rgb(0xfb, 0xb3, 0x15);
pub const BAD: Color32 = Color32::from_rgb(0xf0, 0x60, 0x5f);
pub const GOOD: Color32 = Color32::from_rgb(0x2f, 0xbd, 0x45);

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn install(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let fallback = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut bold = fallback.clone();
    // Windows' egne skrifter leses fra disk. Mangler de, brukes de innebygde.
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    for (id, file, list) in [
        ("segoe", "segoeui.ttf", f.families.entry(FontFamily::Proportional).or_default()),
        ("segoe-bold", "seguisb.ttf", &mut bold),
    ] {
        if let Ok(b) = std::fs::read(format!(r"{dir}\Fonts\{file}")) {
            f.font_data.insert(id.into(), Arc::new(FontData::from_owned(b)));
            list.insert(0, id.into());
        }
    }
    f.families.insert(FontFamily::Name("bold".into()), bold);
    ctx.set_fonts(f);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        use egui::TextStyle::*;
        s.text_styles = [
            (Heading, self::bold(22.0)),
            (Body, body(14.0)),
            (Button, body(14.0)),
            (Small, body(12.5)),
            (Monospace, FontId::monospace(13.0)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.slider_width = 220.0;
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.15;
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = RAISED;
        v.window_stroke = Stroke::new(1.0, HOVER);
        v.extreme_bg_color = PANEL;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = Color32::from_rgb(0x1f, 0x4f, 0x86);
        v.selection.stroke = Stroke::new(1.5, APPS);
        v.slider_trailing_fill = true;
        for (w, fill) in [
            (&mut v.widgets.noninteractive, PANEL),
            (&mut v.widgets.inactive, RAISED),
            (&mut v.widgets.hovered, HOVER),
            (&mut v.widgets.active, CACHE),
            (&mut v.widgets.open, HOVER),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::NONE;
            w.corner_radius = CornerRadius::same(6);
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        v.widgets.inactive.bg_fill = HOVER;
    });
}

/// Ikonet: et rom som er delvis fylt.
pub fn icon() -> egui::IconData {
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let c = if !(4..60).contains(&x) || !(4..60).contains(&y) {
                continue;
            } else if !(10..54).contains(&x) || !(10..54).contains(&y) {
                TEXT
            } else if y >= 34 && x < 32 {
                APPS
            } else if y >= 34 {
                WINDOWS
            } else {
                BG
            };
            rgba[(y * n + x) * 4..][..4].copy_from_slice(&[c.r(), c.g(), c.b(), 255]);
        }
    }
    egui::IconData { rgba, width: n as u32, height: n as u32 }
}

//! Fully customisable theme: presets + per-colour editing, saved in settings.json.
use egui::{Color32, FontFamily, FontId, Rounding, Stroke, TextStyle, Visuals};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Theme {
    pub name: String,
    pub background: Color32,
    pub glass: Color32,
    pub accent: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub glass_opacity: f32, // 0..1
    pub rounding: f32,
    pub font_scale: f32,
    pub frosted: bool, // brighter edge + deeper shadow (egui cannot blur what is behind a panel)
}

impl Default for Theme {
    fn default() -> Self {
        presets().remove(0)
    }
}

fn t(name: &str, bg: [u8; 3], glass: [u8; 3], accent: [u8; 3], text: [u8; 3], dim: [u8; 3]) -> Theme {
    let c = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    Theme {
        name: name.into(),
        background: c(bg),
        glass: c(glass),
        accent: c(accent),
        text: c(text),
        text_dim: c(dim),
        glass_opacity: 0.80,
        rounding: 16.0,
        font_scale: 1.0,
        frosted: true,
    }
}

pub fn presets() -> Vec<Theme> {
    vec![
        t("REX Night", [0x11, 0x13, 0x18], [0x18, 0x1B, 0x24], [0xAE, 0xC6, 0xFF], [0xE6, 0xE8, 0xF0], [0x7C, 0x84, 0x96]),
        t("AMOLED Black", [0, 0, 0], [0x0C, 0x0C, 0x0C], [0xFF, 0xFF, 0xFF], [0xF2, 0xF2, 0xF2], [0x80, 0x80, 0x80]),
        t("Midnight Blue", [0x0A, 0x10, 0x24], [0x12, 0x1B, 0x3A], [0x5C, 0x9D, 0xFF], [0xE4, 0xEC, 0xFF], [0x7A, 0x8A, 0xB8]),
        t("Forest", [0x0D, 0x16, 0x12], [0x14, 0x24, 0x1C], [0x7F, 0xE0, 0xA1], [0xE3, 0xF3, 0xEA], [0x7F, 0x9A, 0x8A]),
        t("Rose", [0x1A, 0x0F, 0x16], [0x2A, 0x16, 0x24], [0xFF, 0x8F, 0xB8], [0xFA, 0xE6, 0xEE], [0xAA, 0x7F, 0x94]),
        t("Sunset", [0x1A, 0x10, 0x0C], [0x2B, 0x19, 0x12], [0xFF, 0xA5, 0x5C], [0xFF, 0xEE, 0xE0], [0xB0, 0x8A, 0x70]),
        t("Violet", [0x14, 0x0F, 0x22], [0x20, 0x17, 0x38], [0xC1, 0x9B, 0xFF], [0xEE, 0xE6, 0xFF], [0x8F, 0x82, 0xB0]),
        t("Light", [0xF4, 0xF5, 0xFA], [0xFF, 0xFF, 0xFF], [0x44, 0x5E, 0x91], [0x1A, 0x1B, 0x20], [0x5F, 0x64, 0x72]),
    ]
}

impl Theme {
    pub fn glass_fill(&self) -> Color32 {
        let [r, g, b, _] = self.glass.to_array();
        Color32::from_rgba_unmultiplied(r, g, b, (self.glass_opacity.clamp(0.0, 1.0) * 255.0) as u8)
    }
    pub fn is_light(&self) -> bool {
        let [r, g, b, _] = self.background.to_array();
        (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) > 140.0
    }
    pub fn hex(c: Color32) -> String {
        let [r, g, b, _] = c.to_array();
        format!("#{r:02X}{g:02X}{b:02X}")
    }
}

pub fn apply(ctx: &egui::Context, th: &Theme) {
    let mut v = if th.is_light() { Visuals::light() } else { Visuals::dark() };
    let r = Rounding::same(th.rounding);
    v.panel_fill = th.background;
    v.window_fill = th.glass_fill();
    v.window_rounding = Rounding::same(th.rounding + 4.0);
    v.menu_rounding = r;
    v.window_stroke = Stroke::new(1.0_f32, if th.frosted { th.text.gamma_multiply(0.22_f32) } else { th.text.gamma_multiply(0.08_f32) });
    v.window_shadow.color = Color32::from_black_alpha(if th.frosted { 140 } else { 60 });
    v.popup_shadow.color = Color32::from_black_alpha(120);
    v.override_text_color = Some(th.text);
    v.hyperlink_color = th.accent;
    v.selection.bg_fill = th.accent.gamma_multiply(0.45_f32);
    v.selection.stroke = Stroke::new(1.0_f32, th.accent);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.rounding = r;
    }
    v.widgets.inactive.weak_bg_fill = th.text.gamma_multiply(0.07_f32);
    v.widgets.inactive.bg_fill = th.text.gamma_multiply(0.12_f32);
    v.widgets.hovered.weak_bg_fill = th.accent.gamma_multiply(0.22_f32);
    v.widgets.hovered.bg_fill = th.accent.gamma_multiply(0.35_f32);
    v.widgets.active.weak_bg_fill = th.accent.gamma_multiply(0.45_f32);
    v.widgets.active.bg_fill = th.accent.gamma_multiply(0.6_f32);
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, th.accent);
    v.widgets.active.fg_stroke = Stroke::new(2.0_f32, th.accent);
    ctx.set_visuals(v);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    let s = th.font_scale.clamp(0.7, 1.6);
    style.text_styles.insert(TextStyle::Body, FontId::new(15.0 * s, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Button, FontId::new(16.0 * s, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Heading, FontId::new(22.0 * s, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Small, FontId::new(12.0 * s, FontFamily::Proportional));
    ctx.set_style(style);
}

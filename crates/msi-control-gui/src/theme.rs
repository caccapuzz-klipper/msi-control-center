use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Margin, Shadow, Stroke, Vec2, Visuals};
use msi_ec_core::config::ThemeMode;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_card: Color32,
    pub bg_card_elevated: Color32,
    pub border_subtle: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub crimson: Color32,
    pub crimson_soft: Color32,
    pub cyan: Color32,
    pub emerald: Color32,
    pub amber: Color32,
    pub violet: Color32,
    pub is_dark: bool,
}

impl Palette {
    pub fn from_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                bg_canvas: Color32::from_rgb(11, 14, 20),
                bg_sidebar: Color32::from_rgb(15, 19, 29),
                bg_card: Color32::from_rgb(20, 25, 37),
                bg_card_elevated: Color32::from_rgb(27, 34, 51),
                border_subtle: Color32::from_rgb(36, 44, 64),
                text_primary: Color32::from_rgb(241, 245, 249),
                text_secondary: Color32::from_rgb(138, 151, 175),
                crimson: Color32::from_rgb(229, 36, 59),
                crimson_soft: Color32::from_rgba_unmultiplied(229, 36, 59, 36),
                cyan: Color32::from_rgb(56, 189, 248),
                emerald: Color32::from_rgb(34, 197, 94),
                amber: Color32::from_rgb(245, 158, 11),
                violet: Color32::from_rgb(168, 85, 247),
                is_dark: true,
            },
            ThemeMode::Light => Self {
                bg_canvas: Color32::from_rgb(241, 245, 249),
                bg_sidebar: Color32::from_rgb(226, 232, 240),
                bg_card: Color32::from_rgb(255, 255, 255),
                bg_card_elevated: Color32::from_rgb(248, 250, 252),
                border_subtle: Color32::from_rgb(203, 213, 225),
                text_primary: Color32::from_rgb(15, 23, 42),
                text_secondary: Color32::from_rgb(71, 85, 105),
                crimson: Color32::from_rgb(212, 24, 48),
                crimson_soft: Color32::from_rgba_unmultiplied(212, 24, 48, 24),
                cyan: Color32::from_rgb(2, 132, 199),
                emerald: Color32::from_rgb(22, 163, 74),
                amber: Color32::from_rgb(217, 119, 6),
                violet: Color32::from_rgb(147, 51, 234),
                is_dark: false,
            },
        }
    }

    pub fn thermal_color(&self, temp_c: u8) -> Color32 {
        if temp_c < 55 {
            self.cyan
        } else if temp_c < 72 {
            self.emerald
        } else if temp_c < 84 {
            self.amber
        } else {
            self.crimson
        }
    }
}

/// Carica i font nativi di Windows (`Segoe UI` + `Consolas` per cifre tabulari) con fallback sicuro.
pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts.font_data.insert("segoe_ui".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
            fam.insert(0, "segoe_ui".into());
        }
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts.font_data.insert("consolas".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
            fam.insert(0, "consolas".into());
        }
    }

    ctx.set_fonts(fonts);
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) -> Palette {
    let p = Palette::from_mode(mode);
    let mut visuals = if p.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.panel_fill = p.bg_canvas;
    visuals.window_fill = p.bg_card;
    visuals.extreme_bg_color = p.bg_sidebar;
    visuals.faint_bg_color = p.bg_card_elevated;
    visuals.selection.bg_fill = p.crimson;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.noninteractive.bg_fill = p.bg_card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.widgets.inactive.bg_fill = p.bg_card_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
    visuals.widgets.hovered.bg_fill = p.crimson_soft;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.crimson);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    visuals.widgets.active.bg_fill = p.crimson;
    visuals.widgets.active.corner_radius = CornerRadius::same(8);
    visuals.window_shadow = Shadow::NONE;
    ctx.set_visuals(visuals);

    ctx.style_mut(|style| {
        style.spacing.item_spacing = Vec2::new(10.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.window_margin = Margin::same(14);
    });

    p
}

/// Somma di margini interni (16 * 2) + bordo (1 * 2) di `bento_card`.
const CARD_HORIZONTAL_CHROME: f32 = 34.0;

pub fn bento_card(p: &Palette, glow_accent: Option<Color32>) -> egui::Frame {
    let border = match glow_accent {
        Some(c) => Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 130),
        None => p.border_subtle,
    };
    let shadow = if p.is_dark {
        Shadow::NONE
    } else {
        Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(15, 23, 42, 16),
        }
    };
    egui::Frame::new()
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(12))
        .shadow(shadow)
        .inner_margin(Margin::same(16))
}

/// Colonna Bento sicura: forza `Layout::top_down` e larghezza esatta così nessuna card dentro
/// `ui.horizontal_top` viene mai schiacciata o tagliata a destra.
pub fn bento_column(
    ui: &mut egui::Ui,
    width: f32,
    p: &Palette,
    glow_accent: Option<Color32>,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    ui.allocate_ui_with_layout(
        Vec2::new(width, 0.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            bento_card(p, glow_accent).show(ui, |ui| {
                ui.set_width((width - CARD_HORIZONTAL_CHROME).max(180.0));
                add_contents(ui);
            });
        },
    );
}

pub fn thermal_status_label(temp_c: u8) -> &'static str {
    if temp_c == 0 {
        "SLEEP"
    } else if temp_c < 60 {
        "FRESCO"
    } else if temp_c < 75 {
        "NORMALE"
    } else if temp_c < 85 {
        "CALDO"
    } else {
        "ALTO"
    }
}

pub fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    let bg = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 30);
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 110)))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(11.0).strong().color(color));
        });
}

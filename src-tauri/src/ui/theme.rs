//! Thème Fluent (Windows 11) pour egui : palette claire/sombre, accent
//! système, polices Segoe UI (avec repli sur les polices egui).

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke,
    TextStyle, Theme,
};
use std::sync::Arc;

/// Nom de la famille « semi-gras » (Segoe UI Semibold, repli : police normale).
pub const SEMIBOLD: &str = "semibold";

/// Palette de couleurs de l'interface (clair ou sombre, avec ou sans Mica).
#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub backdrop: bool,
    pub accent: Color32,
    pub on_accent: Color32,
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub card_border: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub control_border: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub muted: Color32,
    pub green: Color32,
    pub yellow: Color32,
    pub red: Color32,
    pub accent_soft: Color32,
    pub hover_fill: Color32,
    pub ghost_hover: Color32,
    pub ghost_pressed: Color32,
}

impl Palette {
    /// Construit la palette : couleurs Fluent claires ou sombres, accent
    /// Windows (texte `on_accent` lisible calculé par luminance) et
    /// translucidité quand le fond Mica est actif.
    pub fn build(dark: bool, accent: Color32, backdrop: bool) -> Self {
        let luminance = (0.2126 * f32::from(accent.r())
            + 0.7152 * f32::from(accent.g())
            + 0.0722 * f32::from(accent.b()))
            / 255.0;
        let on_accent = if luminance > 0.45 {
            Color32::from_rgb(16, 16, 16)
        } else {
            Color32::WHITE
        };
        let rgb = Color32::from_rgb;
        let (bg, sidebar, card, card_hover, card_border, control, control_hover, control_border, text, secondary, muted, green, yellow, red) =
            if dark {
                (
                    rgb(31, 31, 31),
                    rgb(24, 24, 24),
                    rgb(42, 42, 42),
                    rgb(52, 52, 52),
                    rgb(62, 62, 62),
                    rgb(47, 47, 47),
                    rgb(58, 58, 58),
                    rgb(76, 76, 76),
                    rgb(255, 255, 255),
                    rgb(178, 178, 178),
                    rgb(140, 140, 140),
                    rgb(108, 203, 95),
                    rgb(249, 196, 64),
                    rgb(244, 112, 103),
                )
            } else {
                (
                    rgb(244, 244, 244),
                    rgb(235, 235, 235),
                    rgb(255, 255, 255),
                    rgb(248, 248, 248),
                    rgb(226, 226, 226),
                    rgb(255, 255, 255),
                    rgb(249, 249, 249),
                    rgb(206, 206, 206),
                    rgb(27, 27, 27),
                    rgb(92, 92, 92),
                    rgb(120, 120, 120),
                    rgb(15, 123, 15),
                    rgb(157, 93, 0),
                    rgb(196, 43, 28),
                )
            };
        let alpha = |c: Color32, a: u8| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a);
        let (bg, sidebar, card, card_hover, control, control_hover) = if backdrop {
            (
                alpha(bg, 170),
                alpha(sidebar, 140),
                alpha(card, 200),
                alpha(card_hover, 225),
                alpha(control, 215),
                alpha(control_hover, 230),
            )
        } else {
            (bg, sidebar, card, card_hover, control, control_hover)
        };
        Palette {
            dark,
            backdrop,
            accent,
            on_accent,
            bg,
            sidebar,
            card,
            card_hover,
            card_border,
            control,
            control_hover,
            control_border,
            text,
            secondary,
            muted,
            green,
            yellow,
            red,
            accent_soft: alpha(accent, if dark { 42 } else { 30 }),
            hover_fill: if dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 16)
            } else {
                Color32::from_rgba_unmultiplied(0, 0, 0, 12)
            },
            ghost_hover: if dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 18)
            } else {
                Color32::from_rgba_unmultiplied(0, 0, 0, 14)
            },
            ghost_pressed: if dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 28)
            } else {
                Color32::from_rgba_unmultiplied(0, 0, 0, 22)
            },
        }
    }
}

/// Police normale à la taille demandée.
pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Police semi-grasse (titres, boutons, noms).
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Copie `color` avec un canal alpha multiplié par `factor` (fondu).
pub fn with_alpha(color: Color32, factor: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (f32::from(color.a()) * factor.clamp(0.0, 1.0)).round() as u8,
    )
}

/// Fond teinté translucide dérivé d'une couleur (pastilles, bandeaux).
pub fn tint(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// Installe les polices : Segoe UI (Windows) en police principale, Segoe UI
/// Semibold pour les titres, polices egui en repli (symboles, emojis).
/// Appelée une seule fois au démarrage (pas à chaque bascule de thème).
pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut regular_chain: Vec<String> = Vec::new();
    let mut semibold_chain: Vec<String> = Vec::new();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoeui".to_owned(), Arc::new(FontData::from_owned(bytes)));
        regular_chain.push("segoeui".to_owned());
        semibold_chain.push("segoeui".to_owned());
    }
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisb.ttf") {
        fonts
            .font_data
            .insert("seguisb".to_owned(), Arc::new(FontData::from_owned(bytes)));
        semibold_chain.insert(0, "seguisb".to_owned());
    }
    regular_chain.extend(fallback.iter().cloned());
    semibold_chain.extend(fallback.iter().cloned());
    if regular_chain.is_empty() {
        regular_chain = fallback.clone();
    }
    if semibold_chain.is_empty() {
        semibold_chain = fallback;
    }
    fonts
        .families
        .insert(FontFamily::Proportional, regular_chain);
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD.into()), semibold_chain);
    ctx.set_fonts(fonts);
}

/// Applique la palette à egui : styles, couleurs des widgets, espacements.
/// Les polices sont installées séparément par `install_fonts` au démarrage.
pub fn apply(ctx: &Context, p: &Palette) {
    let mut visuals = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.override_text_color = Some(p.text);
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.window_fill = p.card;
    visuals.window_stroke = Stroke::new(1.0, p.card_border);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.extreme_bg_color = p.control;
    visuals.faint_bg_color = p.card_hover;
    visuals.selection.bg_fill = p.accent;
    visuals.selection.stroke = Stroke::new(1.0, p.on_accent);
    visuals.hyperlink_color = p.accent;
    visuals.error_fg_color = p.red;
    visuals.warn_fg_color = p.yellow;
    visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(80),
    };
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(60),
    };
    let radius = CornerRadius::same(6);
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = p.card;
    widgets.noninteractive.weak_bg_fill = p.card;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.card_border);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    widgets.noninteractive.corner_radius = radius;

    widgets.inactive.bg_fill = p.control;
    widgets.inactive.weak_bg_fill = p.control;
    widgets.inactive.bg_stroke = Stroke::new(1.0, p.control_border);
    widgets.inactive.fg_stroke = Stroke::new(1.0, p.text);
    widgets.inactive.corner_radius = radius;

    widgets.hovered.bg_fill = p.control_hover;
    widgets.hovered.weak_bg_fill = p.control_hover;
    widgets.hovered.bg_stroke = Stroke::new(1.0, p.muted);
    widgets.hovered.fg_stroke = Stroke::new(1.0, p.text);
    widgets.hovered.corner_radius = radius;

    widgets.active.bg_fill = p.control_hover;
    widgets.active.weak_bg_fill = p.control_hover;
    widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    widgets.active.fg_stroke = Stroke::new(1.0, p.text);
    widgets.active.corner_radius = radius;

    widgets.open.bg_fill = p.control;
    widgets.open.weak_bg_fill = p.control;
    widgets.open.bg_stroke = Stroke::new(1.0, p.control_border);
    widgets.open.fg_stroke = Stroke::new(1.0, p.text);
    widgets.open.corner_radius = radius;

    let mut style = egui::Style {
        visuals,
        text_styles: [
            (TextStyle::Heading, semibold(26.0)),
            (TextStyle::Body, regular(14.0)),
            (TextStyle::Button, semibold(13.5)),
            (TextStyle::Small, regular(12.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into(),
        ..Default::default()
    };
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.interact_size = egui::vec2(36.0, 28.0);
    style.spacing.combo_width = 200.0;
    style.animation_time = 0.12;
    ctx.set_style_of(Theme::Dark, style.clone());
    ctx.set_style_of(Theme::Light, style);
    ctx.set_theme(if p.dark { Theme::Dark } else { Theme::Light });
}

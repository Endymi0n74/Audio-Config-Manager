//! Petits composants dessinés à la main pour coller au style Fluent :
//! boutons, interrupteur, pastilles, barre latérale, cartes, icônes.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Painter, Pos2, Rect, Response, Role,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};

use super::theme::{self, Palette};

/// Tonalité d'un message (barreau de statut, toast, pastille).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Success,
    Error,
    Info,
}

impl Tone {
    pub fn color(self, p: &Palette) -> Color32 {
        match self {
            Tone::Neutral => p.secondary,
            Tone::Success => p.green,
            Tone::Error => p.red,
            Tone::Info => p.accent,
        }
    }
}

/// Style de bouton.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Action principale : fond accent, texte contrasté.
    Primary,
    /// Action secondaire : contour discret, fond transparent.
    Ghost,
    /// Action destructrice : fond rouge.
    Danger,
    /// Action destructrice secondaire : texte rouge, fond au survol.
    DangerGhost,
}

/// Icônes vectorielles simples (tracés dans un carré de référence 0..1).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Home,
    Folder,
    List,
    Gear,
    Speaker,
    Mic,
    Download,
    Alert,
    ChevronRight,
}

/// Accessibilité d'un contrôle peint : rôle + libellé pour les lecteurs
/// d'écran (UIA) et anneau de focus quand il a le focus clavier. Entrée et
/// Espace activent déjà ces contrôles (`Sense::click()` + `Response::clicked`).
fn a11y(
    ui: &Ui,
    rect: Rect,
    response: &Response,
    info: egui::WidgetInfo,
    enabled: bool,
    p: &Palette,
) {
    response.widget_info(|| info.clone());
    if enabled && response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(8),
            Stroke::new(1.5, p.accent),
            StrokeKind::Outside,
        );
    }
}

/// Bouton Fluent : taille calculée sur le texte, états survol/appui/désactivé.
pub fn button(ui: &mut Ui, label: &str, kind: ButtonKind, p: &Palette) -> Response {
    let enabled = ui.is_enabled();
    let dim = |c: Color32| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 110);
    // Couleur du texte choisie AVANT la mise en page : le galley egui est
    // peint avec sa propre couleur (texte clair sur bouton accentué, même en
    // thème clair — sinon texte sombre sur fond violet).
    let text_color = match kind {
        ButtonKind::Primary => {
            if enabled {
                p.on_accent
            } else {
                theme::with_alpha(p.on_accent, 0.6)
            }
        }
        ButtonKind::Ghost => {
            if enabled {
                p.text
            } else {
                p.muted
            }
        }
        ButtonKind::Danger => Color32::WHITE,
        ButtonKind::DangerGhost => {
            if enabled {
                p.red
            } else {
                dim(p.red)
            }
        }
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), theme::semibold(13.5), text_color);
    let padding = Vec2::new(16.0, 7.0);
    let size = Vec2::new(
        (galley.size().x + padding.x * 2.0).max(64.0),
        (galley.size().y + padding.y * 2.0).max(32.0),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let (fill, stroke_color) = match kind {
        ButtonKind::Primary => {
            let fill = if !enabled {
                dim(p.accent)
            } else if pressed {
                Color32::from_rgba_unmultiplied(
                    (p.accent.r() as f32 * 0.84) as u8,
                    (p.accent.g() as f32 * 0.84) as u8,
                    (p.accent.b() as f32 * 0.84) as u8,
                    p.accent.a(),
                )
            } else if hovered {
                Color32::from_rgba_unmultiplied(
                    (p.accent.r() as f32 * 0.92) as u8,
                    (p.accent.g() as f32 * 0.92) as u8,
                    (p.accent.b() as f32 * 0.92) as u8,
                    p.accent.a(),
                )
            } else {
                p.accent
            };
            (fill, Color32::TRANSPARENT)
        }
        ButtonKind::Ghost => {
            let fill = if !enabled {
                Color32::TRANSPARENT
            } else if pressed {
                p.ghost_pressed
            } else if hovered {
                p.ghost_hover
            } else {
                Color32::TRANSPARENT
            };
            (fill, p.control_border)
        }
        ButtonKind::Danger => {
            let fill = if !enabled {
                dim(p.red)
            } else if pressed || hovered {
                Color32::from_rgba_unmultiplied(
                    (p.red.r() as f32 * 0.88) as u8,
                    (p.red.g() as f32 * 0.88) as u8,
                    (p.red.b() as f32 * 0.88) as u8,
                    p.red.a(),
                )
            } else {
                p.red
            };
            (fill, Color32::TRANSPARENT)
        }
        ButtonKind::DangerGhost => {
            let fill = if !enabled {
                Color32::TRANSPARENT
            } else if pressed {
                theme::tint(p.red, 56)
            } else if hovered {
                theme::tint(p.red, 36)
            } else {
                Color32::TRANSPARENT
            };
            (fill, Color32::TRANSPARENT)
        }
    };
    let painter = ui.painter();
    let radius = CornerRadius::same(6);
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, radius, fill);
    }
    if stroke_color != Color32::TRANSPARENT {
        painter.rect_stroke(rect, radius, Stroke::new(1.0, stroke_color), StrokeKind::Inside);
    }
    painter.galley(rect.center() - galley.size() / 2.0, galley, text_color);
    a11y(
        ui,
        rect,
        &response,
        egui::WidgetInfo::labeled(Role::Button, enabled, label),
        enabled,
        p,
    );
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Interrupteur Fluent (piste arrondie + bouton animé).
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str, p: &Palette) -> Response {
    let enabled = ui.is_enabled();
    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(44.0, 24.0), Sense::click());
    if response.clicked() && enabled {
        *on = !*on;
        response.mark_changed();
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id, *on, 0.12);
    let track = Rect::from_center_size(rect.center(), Vec2::new(40.0, 20.0));
    let painter = ui.painter();
    if *on {
        let fill = if enabled {
            p.accent
        } else {
            Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 120)
        };
        painter.rect_filled(track, CornerRadius::same(10), fill);
    } else {
        painter.rect_stroke(
            track,
            CornerRadius::same(10),
            Stroke::new(1.5, if enabled { p.muted } else { p.control_border }),
            StrokeKind::Inside,
        );
    }
    let knob_x = egui::lerp((track.left() + 10.0)..=(track.right() - 10.0), t);
    let knob_color = if *on {
        p.on_accent
    } else if enabled {
        p.secondary
    } else {
        p.control_border
    };
    painter.circle_filled(Pos2::new(knob_x, track.center().y), 6.0, knob_color);
    a11y(
        ui,
        rect,
        &response,
        egui::WidgetInfo::selected(Role::CheckBox, enabled, *on, label),
        enabled,
        p,
    );
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Pastille arrondie avec texte (badges « En lecture », « Active »…).
pub fn chip(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme::semibold(11.5), fg);
    let size = Vec2::new(galley.size().x + 16.0, galley.size().y + 6.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(9), bg);
    painter.galley(rect.center() - galley.size() / 2.0, galley, fg);
    response
}

/// Barreau de statut / d'avertissement (même rôle que `.status-bar` /
/// `.module-banner` de l'ancienne interface web).
pub fn status_bar(ui: &mut Ui, text: &str, tone: Tone, p: &Palette) {
    let fg = tone.color(p);
    let frame = egui::Frame::new()
        .fill(theme::tint(fg, if p.dark { 30 } else { 22 }))
        .stroke(Stroke::new(1.0, theme::tint(fg, 130)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(14, 10));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
            let painter = ui.painter();
            let c = rect.center();
            painter.circle_stroke(c, 6.0, Stroke::new(1.4, fg));
            painter.line_segment(
                [Pos2::new(c.x, c.y - 2.8), Pos2::new(c.x, c.y + 1.0)],
                Stroke::new(1.4, fg),
            );
            painter.circle_filled(Pos2::new(c.x, c.y + 2.9), 0.9, fg);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(text)
                        .font(theme::regular(13.0))
                        .color(p.text),
                )
                .wrap(),
            );
        });
    });
}

/// Entrée de navigation de la barre latérale : icône + texte, surbrillance
/// accent quand sélectionnée.
pub fn nav_item(ui: &mut Ui, icon: Icon, label: &str, selected: bool, p: &Palette) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::click());
    let painter = ui.painter();
    let radius = CornerRadius::same(6);
    if selected {
        painter.rect_filled(rect, radius, p.accent_soft);
        let bar = Rect::from_min_size(
            Pos2::new(rect.left(), rect.center().y - 9.0),
            Vec2::new(3.0, 18.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), p.accent);
    } else if response.hovered() {
        painter.rect_filled(rect, radius, p.hover_fill);
    }
    let fg = if selected { p.text } else { p.secondary };
    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 28.0, rect.center().y),
        Vec2::splat(18.0),
    );
    paint_icon(
        painter,
        icon_rect,
        icon,
        if selected { p.accent } else { fg },
    );
    painter.text(
        Pos2::new(rect.left() + 48.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        if selected {
            theme::semibold(14.0)
        } else {
            theme::regular(14.0)
        },
        fg,
    );
    a11y(
        ui,
        rect,
        &response,
        egui::WidgetInfo::selected(Role::Button, true, selected, label),
        true,
        p,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Grande carte cliquable (vue d'ensemble) : icône, titre, description
/// multi-ligne et appel à l'action « Créer › » / « Gérer › ».
pub fn action_card(
    ui: &mut Ui,
    icon: Icon,
    title: &str,
    desc: &str,
    cta: &str,
    p: &Palette,
    width: f32,
) -> Response {
    let height = 158.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter().clone();
    let radius = CornerRadius::same(8);
    painter.rect_filled(rect, radius, if hovered { p.card_hover } else { p.card });
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, if hovered { p.accent } else { p.card_border }),
        StrokeKind::Inside,
    );
    let pad = 18.0;
    let left = rect.left() + pad;
    let icon_rect = Rect::from_min_size(Pos2::new(left, rect.top() + pad), Vec2::splat(20.0));
    paint_icon(&painter, icon_rect, icon, p.accent);

    let title_galley = painter.layout_no_wrap(title.to_owned(), theme::semibold(15.5), p.text);
    let title_pos = Pos2::new(left, rect.top() + pad + 32.0);
    let title_height = title_galley.size().y;
    painter.galley(title_pos, title_galley, p.text);

    let desc_galley = painter.layout(
        desc.to_owned(),
        theme::regular(12.5),
        p.secondary,
        width - pad * 2.0,
    );
    painter.galley(
        Pos2::new(left, title_pos.y + title_height + 8.0),
        desc_galley,
        p.secondary,
    );

    let cta_galley = painter.layout_no_wrap(cta.to_owned(), theme::semibold(13.0), p.accent);
    let cta_size = cta_galley.size();
    let cta_pos = Pos2::new(left, rect.bottom() - pad - cta_size.y);
    let chevron_rect = Rect::from_center_size(
        Pos2::new(cta_pos.x + cta_size.x + 12.0, cta_pos.y + cta_size.y / 2.0),
        Vec2::splat(12.0),
    );
    paint_icon(&painter, chevron_rect, Icon::ChevronRight, p.accent);
    painter.galley(cta_pos, cta_galley, p.accent);
    a11y(
        ui,
        rect,
        &response,
        egui::WidgetInfo::labeled(Role::Button, true, title),
        true,
        p,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Tronque `text` avec une ellipsis pour tenir dans `max_width`.
pub fn truncate_to_width(painter: &Painter, text: &str, font: FontId, max_width: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    let fits = |candidate: &str| {
        painter
            .layout_no_wrap(candidate.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x
            <= max_width
    };
    if fits(text) {
        return text.to_owned();
    }
    // Recherche dichotomique du plus long préfixe qui tient avec « … ».
    let chars: Vec<char> = text.chars().collect();
    let (mut low, mut high) = (0usize, chars.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if fits(&candidate) {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut truncated: String = chars[..low].iter().collect();
    truncated.push('…');
    truncated
}

/// Dessine une icône vectorielle dans `rect` (tracé 0..1 mis à l'échelle).
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), Vec2::splat(s));
    let p = |x: f32, y: f32| Pos2::new(r.left() + x * s, r.top() + y * s);
    let stroke = Stroke::new((s * 0.085).clamp(1.3, 2.2), color);
    let line = |pts: Vec<Pos2>| {
        painter.add(Shape::line(pts, stroke));
    };
    let seg = |a: Pos2, b: Pos2| {
        painter.line_segment([a, b], stroke);
    };
    match icon {
        Icon::Home => {
            line(vec![p(0.12, 0.50), p(0.50, 0.16), p(0.88, 0.50)]);
            line(vec![
                p(0.24, 0.44),
                p(0.24, 0.84),
                p(0.76, 0.84),
                p(0.76, 0.44),
            ]);
        }
        Icon::Folder => {
            line(vec![
                p(0.10, 0.30),
                p(0.40, 0.30),
                p(0.50, 0.42),
                p(0.90, 0.42),
                p(0.90, 0.80),
                p(0.10, 0.80),
                p(0.10, 0.30),
            ]);
            seg(p(0.10, 0.52), p(0.90, 0.52));
        }
        Icon::List => {
            for y in [0.28, 0.50, 0.72] {
                painter.circle_filled(p(0.22, y), s * 0.045, color);
                seg(p(0.38, y), p(0.88, y));
            }
        }
        Icon::Gear => {
            painter.circle_stroke(p(0.5, 0.5), s * 0.17, stroke);
            painter.circle_filled(p(0.5, 0.5), s * 0.05, color);
            for i in 0..8 {
                let angle = i as f32 * std::f32::consts::TAU / 8.0;
                let (sin, cos) = angle.sin_cos();
                seg(
                    p(0.5 + cos * 0.27, 0.5 + sin * 0.27),
                    p(0.5 + cos * 0.40, 0.5 + sin * 0.40),
                );
            }
        }
        Icon::Speaker => {
            line(vec![
                p(0.10, 0.40),
                p(0.28, 0.40),
                p(0.46, 0.22),
                p(0.46, 0.78),
                p(0.28, 0.60),
                p(0.10, 0.60),
                p(0.10, 0.40),
            ]);
            let mut arc = Vec::new();
            for i in 0..=8 {
                let t = -0.9 + 1.8 * i as f32 / 8.0;
                arc.push(p(0.46 + t.cos() * 0.30, 0.5 + t.sin() * 0.30));
            }
            line(arc);
        }
        Icon::Mic => {
            let cap = Rect::from_min_max(p(0.38, 0.12), p(0.62, 0.56));
            painter.rect_stroke(
                cap,
                CornerRadius::same((s * 0.12).round() as u8),
                stroke,
                StrokeKind::Inside,
            );
            let mut arc = Vec::new();
            for i in 0..=10 {
                let t = std::f32::consts::PI * (0.15 + 0.70 * i as f32 / 10.0);
                arc.push(p(0.5 + t.cos() * 0.30, 0.46 + t.sin() * 0.30));
            }
            line(arc);
            seg(p(0.5, 0.76), p(0.5, 0.86));
            seg(p(0.34, 0.86), p(0.66, 0.86));
        }
        Icon::Download => {
            seg(p(0.5, 0.14), p(0.5, 0.62));
            line(vec![p(0.33, 0.46), p(0.5, 0.63), p(0.67, 0.46)]);
            line(vec![
                p(0.18, 0.64),
                p(0.18, 0.84),
                p(0.82, 0.84),
                p(0.82, 0.64),
            ]);
        }
        Icon::Alert => {
            line(vec![p(0.5, 0.14), p(0.92, 0.82), p(0.08, 0.82), p(0.5, 0.14)]);
            seg(p(0.5, 0.38), p(0.5, 0.60));
            painter.circle_filled(p(0.5, 0.71), s * 0.045, color);
        }
        Icon::ChevronRight => {
            line(vec![p(0.36, 0.20), p(0.62, 0.50), p(0.36, 0.80)]);
        }
    }
}

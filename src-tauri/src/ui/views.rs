//! Vues de l'application (vue d'ensemble, profils, applications,
//! paramètres), modale d'aperçu et actions (dialogues natifs + tâches).

use eframe::egui::{
    self, Align2, CornerRadius, Label, Margin, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};

use super::theme::{self, Palette};
use super::widgets::{self, ButtonKind, Icon, Tone};
use super::{AudioConfigApp, FlowKey, UiMsg, View};
use crate::profiles::ProfileEntry;
use crate::service::{AppSessionsResult, DeviceRef, PreviewResult};
use crate::settings::ThemePreference;
use crate::app_routing::{AppPreviewRow, AppSessionRow};

const EMPTY_PROFILES_TEXT: &str =
    "Aucun profil dans ce dossier. Créez le premier avec « Nouveau profil ».";
const EMPTY_APPS_TEXT: &str = "Aucune application audio active pour le moment. Lancez un lecteur, un jeu ou un navigateur qui joue du son, puis actualisez.";

/// Action demandée par la vue Profils (appliquée après le rendu).
enum ProfileAction {
    Save,
    Import,
    OpenFolder,
    ChooseFolder,
    Restore(ProfileEntry),
    Delete(ProfileEntry),
}

/// Changement de route demandé par un sélecteur de la vue Applications.
struct RouteChange {
    pid: u32,
    flow: FlowKey,
    device_id: Option<String>,
    target: String,
    name: String,
}

// ---------------------------------------------------------------------------
// Helpers de rendu
// ---------------------------------------------------------------------------

/// En-tête de vue : titre + sous-titre.
fn header(ui: &mut Ui, p: &Palette, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).font(theme::semibold(26.0)).color(p.text));
    ui.add_space(2.0);
    ui.add(
        Label::new(
            RichText::new(subtitle)
                .font(theme::regular(13.0))
                .color(p.secondary),
        )
        .wrap(),
    );
    ui.add_space(12.0);
}

/// État vide (carte centrée avec un message).
fn empty_state(ui: &mut Ui, p: &Palette, text: &str) {
    let frame = egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.card_border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(20, 26));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(text)
                    .font(theme::regular(13.0))
                    .color(p.secondary),
            );
        });
    });
}

/// Bandeau d'avertissement (routage indisponible…).
fn banner(ui: &mut Ui, p: &Palette, title: &str, text: &str) {
    let fg = p.red;
    let frame = egui::Frame::new()
        .fill(theme::tint(fg, if p.dark { 26 } else { 20 }))
        .stroke(Stroke::new(1.0, theme::tint(fg, 120)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(16, 12));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(20.0, 20.0), Sense::hover());
            let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(18.0));
            widgets::paint_icon(ui.painter(), icon_rect, Icon::Alert, fg);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).font(theme::semibold(14.0)).color(p.text));
                ui.add(
                    Label::new(
                        RichText::new(text)
                            .font(theme::regular(12.5))
                            .color(p.secondary),
                    )
                    .wrap(),
                );
            });
        });
    });
}

/// Carte de résumé (vue d'ensemble) : icône, libellé, valeur, détail.
#[allow(clippy::too_many_arguments)]
fn summary_card(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    value: &str,
    detail: &str,
    width: f32,
    empty: bool,
) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 116.0), Sense::hover());
    let painter = ui.painter().clone();
    let radius = CornerRadius::same(8);
    painter.rect_filled(rect, radius, p.card);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, p.card_border),
        StrokeKind::Inside,
    );
    let pad = 16.0;
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + pad, rect.top() + pad),
        Vec2::splat(18.0),
    );
    widgets::paint_icon(&painter, icon_rect, icon, p.accent);
    painter.text(
        Pos2::new(rect.left() + pad + 26.0, rect.top() + pad + 9.0),
        Align2::LEFT_CENTER,
        label,
        theme::semibold(12.0),
        p.secondary,
    );
    let max_w = (width - pad * 2.0).max(10.0);
    let shown = widgets::truncate_to_width(&painter, value, theme::semibold(16.0), max_w);
    painter.text(
        Pos2::new(rect.left() + pad, rect.top() + pad + 44.0),
        Align2::LEFT_CENTER,
        shown,
        theme::semibold(16.0),
        if empty { p.muted } else { p.text },
    );
    let shown_detail = widgets::truncate_to_width(&painter, detail, theme::regular(12.0), max_w);
    painter.text(
        Pos2::new(rect.left() + pad, rect.top() + pad + 70.0),
        Align2::LEFT_CENTER,
        shown_detail,
        theme::regular(12.0),
        p.secondary,
    );
    let _ = response.on_hover_text(value);
}

/// Ligne de profil : nom, date • taille, boutons Restaurer / Supprimer.
fn profile_row(ui: &mut Ui, p: &Palette, profile: &ProfileEntry, action: &mut Option<ProfileAction>) {
    let width = ui.available_width();
    let height = 62.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter().clone();
    let radius = CornerRadius::same(8);
    painter.rect_filled(rect, radius, p.card);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, p.card_border),
        StrokeKind::Inside,
    );
    let pad = 16.0;
    let text_max = (width - pad * 2.0 - 240.0).max(80.0);
    let name = widgets::truncate_to_width(&painter, &profile.name, theme::semibold(14.0), text_max);
    painter.text(
        Pos2::new(rect.left() + pad, rect.top() + 20.0),
        Align2::LEFT_CENTER,
        name,
        theme::semibold(14.0),
        p.text,
    );
    let detail = format!(
        "{} • {}",
        format_date(&profile.modified),
        format_size(profile.size)
    );
    let detail = widgets::truncate_to_width(&painter, &detail, theme::regular(12.0), text_max);
    painter.text(
        Pos2::new(rect.left() + pad, rect.top() + 42.0),
        Align2::LEFT_CENTER,
        detail,
        theme::regular(12.0),
        p.secondary,
    );
    let buttons_rect = Rect::from_min_max(
        Pos2::new(rect.right() - pad - 232.0, rect.top() + 13.0),
        Pos2::new(rect.right() - pad, rect.bottom() - 13.0),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(buttons_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    if widgets::button(&mut child, "Supprimer", ButtonKind::DangerGhost, p).clicked() {
        *action = Some(ProfileAction::Delete(profile.clone()));
    }
    if widgets::button(&mut child, "Restaurer", ButtonKind::Primary, p).clicked() {
        *action = Some(ProfileAction::Restore(profile.clone()));
    }
}

/// Ligne d'application audio : nom + badge « En lecture » + détail à gauche,
/// sélecteurs Sortie / Entrée à droite.
fn app_row(
    ui: &mut Ui,
    p: &Palette,
    session: &AppSessionRow,
    all: &AppSessionsResult,
    pending: &std::collections::HashSet<(u32, FlowKey)>,
    change: &mut Option<RouteChange>,
) {
    let frame = egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.card_border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(16, 12));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let total = ui.available_width();
        let col_w = 196.0;
        let gap = 16.0;
        let selectors_w = col_w * 2.0 + gap;
        let info_w = (total - selectors_w - 20.0).max(150.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.allocate_ui_with_layout(
                Vec2::new(info_w, 46.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        let name = ui.label(
                            RichText::new(&session.process_name)
                                .font(theme::semibold(14.5))
                                .color(p.text),
                        );
                        if let Some(exe) = &session.executable_path {
                            name.on_hover_text(exe);
                        }
                        if session.playing {
                            widgets::chip(
                                ui,
                                "En lecture",
                                p.green,
                                theme::tint(p.green, 40),
                            );
                        }
                    });
                    let detail = match &session.executable_path {
                        Some(exe) => format!("{exe} • PID {}", session.pid),
                        None => format!("PID {}", session.pid),
                    };
                    let shown = widgets::truncate_to_width(
                        ui.painter(),
                        &detail,
                        theme::regular(12.0),
                        info_w - 10.0,
                    );
                    ui.label(
                        RichText::new(shown)
                            .font(theme::regular(12.0))
                            .color(p.secondary),
                    );
                },
            );
            // Pousse les deux sélecteurs (Sortie puis Entrée) à droite.
            let rest = ui.available_width();
            if rest > selectors_w {
                ui.add_space(rest - selectors_w);
            }
            ui.allocate_ui_with_layout(
                Vec2::new(col_w, 46.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    route_select(
                        ui,
                        p,
                        FlowKey::Output,
                        &all.playback_devices,
                        session,
                        pending,
                        change,
                    );
                },
            );
            ui.add_space(gap);
            ui.allocate_ui_with_layout(
                Vec2::new(col_w, 46.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    route_select(
                        ui,
                        p,
                        FlowKey::Input,
                        &all.recording_devices,
                        session,
                        pending,
                        change,
                    );
                },
            );
        });
    });
}

/// Sélecteur de périphérique d'un flux pour une application : liste
/// déroulante « Périphérique système » + périphériques actifs (+ option
/// grisée « (introuvable) » si la route pointe vers un périphérique absent).
fn route_select(
    ui: &mut Ui,
    p: &Palette,
    flow: FlowKey,
    devices: &[DeviceRef],
    session: &AppSessionRow,
    pending: &std::collections::HashSet<(u32, FlowKey)>,
    change: &mut Option<RouteChange>,
) {
    let is_pending = pending.contains(&(session.pid, flow));
    let current = match flow {
        FlowKey::Output => session.output.as_ref(),
        FlowKey::Input => session.input.as_ref(),
    };
    let current_in_list = current
        .map(|target| devices.iter().any(|d| d.id == target.device_id))
        .unwrap_or(true);
    let selected_label = match current {
        None => "Périphérique système (par défaut)".to_string(),
        Some(target) if current_in_list => devices
            .iter()
            .find(|d| d.id == target.device_id)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| target.device_id.clone()),
        Some(target) => format!(
            "{} (introuvable)",
            target
                .device_name
                .clone()
                .unwrap_or_else(|| target.device_id.clone())
        ),
    };
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(
            RichText::new(flow.label())
                .font(theme::regular(11.5))
                .color(p.secondary),
        );
        ui.add_enabled_ui(!is_pending, |ui| {
            let shown = widgets::truncate_to_width(
                ui.painter(),
                &selected_label,
                theme::regular(12.5),
                150.0,
            );
            egui::ComboBox::from_id_salt(("route", session.pid, flow.as_str()))
                .width(192.0)
                .selected_text(RichText::new(shown).font(theme::regular(12.5)).color(p.text))
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(
                            current.is_none(),
                            RichText::new("Périphérique système (par défaut)")
                                .font(theme::regular(12.5)),
                        )
                        .clicked()
                    {
                        *change = Some(RouteChange {
                            pid: session.pid,
                            flow,
                            device_id: None,
                            target: "périphérique système".to_string(),
                            name: session.process_name.clone(),
                        });
                        ui.close();
                    }
                    for device in devices {
                        let selected = current.is_some_and(|t| t.device_id == device.id);
                        if ui
                            .selectable_label(
                                selected,
                                RichText::new(&device.name).font(theme::regular(12.5)),
                            )
                            .clicked()
                        {
                            *change = Some(RouteChange {
                                pid: session.pid,
                                flow,
                                device_id: Some(device.id.clone()),
                                target: device.name.clone(),
                                name: session.process_name.clone(),
                            });
                            ui.close();
                        }
                    }
                    if let Some(target) = current.filter(|_| !current_in_list) {
                        let label = format!(
                            "{} (introuvable)",
                            target
                                .device_name
                                .clone()
                                .unwrap_or_else(|| target.device_id.clone())
                        );
                        // Déjà la route courante : le clic referme simplement la liste.
                        let _ = ui.selectable_label(
                            true,
                            RichText::new(label).font(theme::regular(12.5)),
                        );
                    }
                });
        });
    });
}

/// Ligne « libellé + indication à gauche, contrôle à droite » (paramètres).
fn setting_row(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    hint: &str,
    add_control: impl FnOnce(&mut Ui),
) {
    let width = ui.available_width();
    let control_w = 380.0_f32.min(width * 0.5);
    let left_w = (width - control_w - 16.0).max(160.0);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(left_w, 46.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
                ui.label(RichText::new(title).font(theme::semibold(14.0)).color(p.text));
                ui.add(
                    Label::new(
                        RichText::new(hint)
                            .font(theme::regular(12.0))
                            .color(p.secondary),
                    )
                    .wrap(),
                );
            },
        );
        let rest = ui.available_width();
        ui.allocate_ui_with_layout(
            Vec2::new(rest, 46.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| add_control(ui),
        );
    });
    ui.add_space(8.0);
}

fn row_divider(ui: &mut Ui, p: &Palette) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, p.card_border);
}

/// Date de modification d'un profil (RFC 3339 → date locale française).
fn format_date(rfc3339: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(rfc3339) {
        Ok(date) => date
            .with_timezone(&chrono::Local)
            .format("%d/%m/%Y %H:%M")
            .to_string(),
        Err(_) => "?".to_string(),
    }
}

/// Taille de fichier lisible (« 512 o », « 4.2 Ko »).
fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} o")
    } else {
        format!("{:.1} Ko", bytes as f64 / 1024.0)
    }
}

// ---------------------------------------------------------------------------
// Contenu de la modale d'aperçu
// ---------------------------------------------------------------------------

pub(super) fn preview_content(ui: &mut Ui, p: &Palette, result: &PreviewResult) {
    let info = &result.info;
    preview_device_row(
        ui,
        p,
        "Lecture par défaut",
        info.playback_name.as_deref(),
        info.playback_volume,
        info.playback_found,
    );
    ui.add_space(6.0);
    preview_device_row(
        ui,
        p,
        "Enregistrement par défaut",
        info.recording_name.as_deref(),
        info.recording_volume,
        info.recording_found,
    );
    if !result.applications.is_empty() {
        ui.add_space(14.0);
        ui.label(
            RichText::new("Routage par application")
                .font(theme::semibold(13.5))
                .color(p.text),
        );
        ui.add_space(6.0);
        for application in &result.applications {
            application_preview_row(ui, p, application);
            ui.add_space(6.0);
        }
    }
}

fn preview_device_row(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    name: Option<&str>,
    volume: Option<f64>,
    found: bool,
) {
    let frame = egui::Frame::new()
        .fill(p.card_hover)
        .stroke(Stroke::new(1.0, p.card_border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 9));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new(label)
                        .font(theme::semibold(11.5))
                        .color(p.secondary),
                );
                match name {
                    Some(name) => {
                        ui.label(RichText::new(name).font(theme::regular(14.0)).color(p.text));
                    }
                    None => {
                        ui.label(
                            RichText::new("Non enregistré")
                                .font(theme::regular(14.0))
                                .color(p.muted),
                        );
                    }
                }
            });
            if name.is_some() {
                if let Some(volume) = volume {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("Volume : {} %", volume.round() as i64))
                                .font(theme::regular(13.0))
                                .color(p.secondary),
                        );
                    });
                }
            }
        });
        if name.is_some() && !found {
            ui.add_space(5.0);
            widgets::chip(ui, "Introuvable sur cette machine", p.yellow, theme::tint(p.yellow, 36));
        }
    });
}

fn application_preview_row(ui: &mut Ui, p: &Palette, application: &AppPreviewRow) {
    let frame = egui::Frame::new()
        .fill(p.card_hover)
        .stroke(Stroke::new(1.0, p.card_border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 9));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let name = ui.label(
                RichText::new(&application.process_name)
                    .font(theme::semibold(13.5))
                    .color(p.text),
            );
            if let Some(path) = &application.executable_path {
                name.on_hover_text(path);
            }
            if application.running {
                widgets::chip(ui, "Active", p.green, theme::tint(p.green, 40));
            } else {
                widgets::chip(
                    ui,
                    "Application non active",
                    p.red,
                    theme::tint(p.red, 36),
                );
            }
        });
        for (label, target) in [("Sortie", &application.output), ("Entrée", &application.input)] {
            let Some(target) = target else {
                continue;
            };
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                let device = target
                    .device_name
                    .clone()
                    .unwrap_or_else(|| target.device_id.clone());
                ui.label(
                    RichText::new(format!("{label} : {device}"))
                        .font(theme::regular(12.5))
                        .color(p.secondary),
                );
                if !target.present {
                    widgets::chip(ui, "Périphérique absent", p.red, theme::tint(p.red, 36));
                }
            });
        }
    });
}

// ---------------------------------------------------------------------------
// Vues
// ---------------------------------------------------------------------------

impl AudioConfigApp {
    pub(super) fn view_overview(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let ctx = ui.ctx().clone();
        header(
            ui,
            &p,
            "Vue d'ensemble",
            "Périphériques par défaut et état du système audio.",
        );

        let (playback_value, playback_detail, playback_empty, recording_value, recording_detail, recording_empty) =
            match &self.overview {
                None => (
                    "Chargement…".to_string(),
                    String::new(),
                    false,
                    "Chargement…".to_string(),
                    String::new(),
                    false,
                ),
                Some(Ok(overview)) => (
                    overview
                        .default_playback
                        .as_ref()
                        .map(|device| device.name.clone())
                        .unwrap_or_else(|| "Aucune sortie détectée".to_string()),
                    format!("{} sortie(s) détectée(s)", overview.playback_count),
                    overview.default_playback.is_none(),
                    overview
                        .default_recording
                        .as_ref()
                        .map(|device| device.name.clone())
                        .unwrap_or_else(|| "Aucune entrée détectée".to_string()),
                    format!("{} entrée(s) détectée(s)", overview.recording_count),
                    overview.default_recording.is_none(),
                ),
                Some(Err(_)) => (
                    "Indisponible".to_string(),
                    String::new(),
                    true,
                    "Indisponible".to_string(),
                    String::new(),
                    true,
                ),
            };
        let profiles_value = match &self.profiles {
            None => "—".to_string(),
            Some(Ok(folder)) if folder.profiles.is_empty() => "Aucun profil".to_string(),
            Some(Ok(folder)) => folder.profiles.len().to_string(),
            Some(Err(_)) => "Indisponible".to_string(),
        };
        let profiles_empty = profiles_value == "Aucun profil" || profiles_value == "Indisponible";

        let gap = 14.0;
        let card_w = ((ui.available_width() - gap * 2.0) / 3.0).floor();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            summary_card(
                ui,
                &p,
                Icon::Speaker,
                "Sortie par défaut",
                &playback_value,
                &playback_detail,
                card_w,
                playback_empty,
            );
            summary_card(
                ui,
                &p,
                Icon::Mic,
                "Entrée par défaut",
                &recording_value,
                &recording_detail,
                card_w,
                recording_empty,
            );
            summary_card(
                ui,
                &p,
                Icon::Folder,
                "Profils",
                &profiles_value,
                "dans le dossier de profils",
                card_w,
                profiles_empty,
            );
        });
        ui.add_space(gap);

        if let Some(Err(error)) = &self.overview {
            let error = error.clone();
            widgets::status_bar(ui, &error, Tone::Error, &p);
            ui.add_space(gap);
        }

        let action_w = ((ui.available_width() - gap) / 2.0).floor();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let save = widgets::action_card(
                ui,
                Icon::Download,
                "Sauvegarder un profil",
                "Exporter la configuration audio courante (périphériques par défaut et volumes) vers un profil JSON.",
                "Créer",
                &p,
                action_w,
            );
            if save.clicked() {
                self.start_save(&ctx);
            }
            let manage = widgets::action_card(
                ui,
                Icon::Folder,
                "Gérer les profils",
                "Restaurer, importer ou supprimer des profils audio enregistrés.",
                "Gérer",
                &p,
                action_w,
            );
            if manage.clicked() {
                self.switch_view(View::Profiles, &ctx);
            }
        });
    }

    pub(super) fn view_profiles(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let ctx = ui.ctx().clone();
        let profiles_state = self.profiles.take();
        let folder_path = match &profiles_state {
            Some(Ok(folder)) => folder.path.clone(),
            _ => String::new(),
        };
        header(
            ui,
            &p,
            "Profils audio",
            if folder_path.is_empty() {
                "Dossier des profils"
            } else {
                &folder_path
            },
        );
        let mut action: Option<ProfileAction> = None;
        ui.add_enabled_ui(self.busy == 0, |ui| {
            ui.horizontal(|ui| {
                if widgets::button(ui, "Nouveau profil", ButtonKind::Primary, &p).clicked() {
                    action = Some(ProfileAction::Save);
                }
                if widgets::button(ui, "Importer", ButtonKind::Ghost, &p).clicked() {
                    action = Some(ProfileAction::Import);
                }
                if widgets::button(ui, "Ouvrir le dossier", ButtonKind::Ghost, &p).clicked() {
                    action = Some(ProfileAction::OpenFolder);
                }
                if widgets::button(ui, "Changer de dossier…", ButtonKind::Ghost, &p).clicked() {
                    action = Some(ProfileAction::ChooseFolder);
                }
            });
        });
        ui.add_space(14.0);
        match &profiles_state {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Lecture des profils…")
                            .font(theme::regular(13.0))
                            .color(p.secondary),
                    );
                });
            }
            Some(Err(error)) => widgets::status_bar(ui, error, Tone::Error, &p),
            Some(Ok(folder)) if folder.profiles.is_empty() => {
                empty_state(ui, &p, EMPTY_PROFILES_TEXT)
            }
            Some(Ok(folder)) => {
                let enabled = self.busy == 0;
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_enabled_ui(enabled, |ui| {
                            for profile in &folder.profiles {
                                profile_row(ui, &p, profile, &mut action);
                                ui.add_space(8.0);
                            }
                        });
                    });
            }
        }
        self.profiles = profiles_state;
        match action {
            Some(ProfileAction::Save) => self.start_save(&ctx),
            Some(ProfileAction::Import) => self.start_import(&ctx),
            Some(ProfileAction::OpenFolder) => self.start_open_folder(),
            Some(ProfileAction::ChooseFolder) => self.start_choose_folder(&ctx),
            Some(ProfileAction::Restore(profile)) => self.open_preview(&profile, &ctx),
            Some(ProfileAction::Delete(profile)) => self.confirm_delete = Some(profile),
            None => {}
        }
    }

    pub(super) fn view_apps(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let ctx = ui.ctx().clone();
        header(
            ui,
            &p,
            "Applications audio",
            "Routez chaque application vers le périphérique de votre choix. L'indicateur « En lecture » suit en temps réel les applications qui jouent du son.",
        );
        ui.horizontal(|ui| {
            if widgets::button(ui, "Actualiser", ButtonKind::Ghost, &p).clicked() {
                self.apps_loaded_at = None;
                self.refresh_apps(&ctx);
            }
            if self.apps_pending {
                ui.spinner();
            }
        });
        ui.add_space(12.0);

        let apps_state = self.apps.take();
        let mut route_change: Option<RouteChange> = None;
        match &apps_state {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Lecture des applications audio…")
                            .font(theme::regular(13.0))
                            .color(p.secondary),
                    );
                });
            }
            Some(Err(error)) => widgets::status_bar(ui, error, Tone::Error, &p),
            Some(Ok(result)) => {
                if !result.available || result.error.is_some() {
                    banner(
                        ui,
                        &p,
                        "Routage par application indisponible",
                        result
                            .error
                            .as_deref()
                            .unwrap_or("Routage par application indisponible sur ce système."),
                    );
                } else if result.sessions.is_empty() {
                    empty_state(ui, &p, EMPTY_APPS_TEXT);
                } else {
                    let pending = &self.route_pending;
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for session in &result.sessions {
                                app_row(ui, &p, session, result, pending, &mut route_change);
                                ui.add_space(8.0);
                            }
                        });
                }
            }
        }
        self.apps = apps_state;
        if let Some(change) = route_change {
            let RouteChange {
                pid,
                flow,
                device_id,
                target,
                name,
            } = change;
            self.route_pending.insert((pid, flow));
            self.send_later(&ctx, move || {
                let result = crate::service::set_app_route(pid, flow.as_str(), device_id);
                UiMsg::RouteDone {
                    pid,
                    flow,
                    name,
                    target,
                    result,
                }
            });
        }
    }

    pub(super) fn view_settings(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let ctx = ui.ctx().clone();
        header(
            ui,
            &p,
            "Paramètres",
            "Apparence, dossier des profils, sauvegardes automatiques et mises à jour.",
        );
        if let Some(error) = self.settings_error.clone() {
            widgets::status_bar(ui, &error, Tone::Error, &p);
            ui.add_space(12.0);
        }
        let mut choose_folder = false;
        let mut save = false;
        let mut theme_changed = false;
        let frame = egui::Frame::new()
            .fill(p.card)
            .stroke(Stroke::new(1.0, p.card_border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(20, 2));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            setting_row(
                ui,
                &p,
                "Thème",
                "Système reprend le thème de Windows au démarrage ; Clair ou Sombre force l'apparence de l'application.",
                |ui| {
                    let mut chosen = self.settings.theme;
                    egui::ComboBox::from_id_salt("theme-preference")
                        .width(180.0)
                        .selected_text(
                            RichText::new(chosen.label())
                                .font(theme::regular(13.0))
                                .color(p.text),
                        )
                        .show_ui(ui, |ui| {
                            for option in [
                                ThemePreference::System,
                                ThemePreference::Light,
                                ThemePreference::Dark,
                            ] {
                                if ui
                                    .selectable_label(
                                        chosen == option,
                                        RichText::new(option.label())
                                            .font(theme::regular(13.0)),
                                    )
                                    .clicked()
                                {
                                    chosen = option;
                                    ui.close();
                                }
                            }
                        });
                    if chosen != self.settings.theme {
                        self.settings.theme = chosen;
                        theme_changed = true;
                    }
                },
            );
            row_divider(ui, &p);
            setting_row(
                ui,
                &p,
                "Dossier des profils",
                "Emplacement où sont enregistrés les profils audio.",
                |ui| {
                    // Disposition droite→gauche : le bouton est ajouté en
                    // premier (il se place à droite), puis le champ à sa gauche.
                    ui.add_enabled_ui(self.busy == 0, |ui| {
                        if widgets::button(ui, "Choisir…", ButtonKind::Ghost, &p).clicked() {
                            choose_folder = true;
                        }
                    });
                    let field_w = (ui.available_width() - 8.0).max(120.0);
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(field_w, 32.0), Sense::hover());
                    let painter = ui.painter();
                    painter.rect(
                        rect,
                        CornerRadius::same(6),
                        p.control,
                        Stroke::new(1.0, p.control_border),
                        StrokeKind::Inside,
                    );
                    let shown = widgets::truncate_to_width(
                        painter,
                        &self.settings.profiles_folder,
                        theme::regular(12.5),
                        field_w - 20.0,
                    );
                    painter.text(
                        Pos2::new(rect.left() + 10.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        shown,
                        theme::regular(12.5),
                        p.secondary,
                    );
                    let _ = response.on_hover_text(&self.settings.profiles_folder);
                },
            );
            row_divider(ui, &p);
            setting_row(
                ui,
                &p,
                "Sauvegarde avant restauration",
                "Crée un profil horodaté « Avant restauration … » dans le dossier de profils.",
                |ui| {
                    widgets::switch(ui, &mut self.settings.backup_before_restore, "Sauvegarde avant restauration", &p);
                },
            );
            row_divider(ui, &p);
            setting_row(
                ui,
                &p,
                "Sauvegarde au démarrage",
                "Exporte automatiquement la configuration à l'ouverture de l'application.",
                |ui| {
                    widgets::switch(ui, &mut self.settings.auto_save_on_start, "Sauvegarde au démarrage", &p);
                },
            );
            row_divider(ui, &p);
            setting_row(
                ui,
                &p,
                "Veille sur les périphériques",
                "Détecte un changement de périphérique par défaut et sauvegarde une version.",
                |ui| {
                    widgets::switch(ui, &mut self.settings.watch_devices, "Veille sur les périphériques", &p);
                },
            );
            row_divider(ui, &p);
            setting_row(
                ui,
                &p,
                "Versions à conserver",
                "Nombre maximal de sauvegardes horodatées gardées dans le dossier (0 = tout conserver).",
                |ui| {
                    ui.add(
                        egui::DragValue::new(&mut self.settings.keep_versions)
                            .range(0..=999)
                            .speed(0.25),
                    );
                },
            );
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_enabled_ui(self.busy == 0 && self.settings_error.is_none(), |ui| {
                if widgets::button(ui, "Enregistrer", ButtonKind::Primary, &p).clicked() {
                    save = true;
                }
            });
            if self.busy > 0 {
                ui.spinner();
            }
            if let Some((text, tone)) = &self.settings_status {
                ui.label(
                    RichText::new(text)
                        .font(theme::regular(13.0))
                        .color(tone.color(&p)),
                );
            }
        });
        ui.add_space(10.0);
        let mut check_update = false;
        let mut install_update = false;
        let update_frame = egui::Frame::new()
            .fill(p.card)
            .stroke(Stroke::new(1.0, p.card_border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(20, 2));
        update_frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            setting_row(
                ui,
                &p,
                "Mises à jour",
                "Vérifie les nouvelles versions publiées sur GitHub et propose de les installer.",
                |ui| {
                    let busy = self.update.checking;
                    let available = self.update.available.clone();
                    ui.add_enabled_ui(!busy, |ui| {
                        if let Some(info) = available {
                            if widgets::button(
                                ui,
                                &format!("Installer la version {}", info.version),
                                ButtonKind::Primary,
                                &p,
                            )
                            .clicked()
                            {
                                install_update = true;
                            }
                        }
                        if widgets::button(ui, "Vérifier", ButtonKind::Ghost, &p).clicked() {
                            check_update = true;
                        }
                    });
                    if busy {
                        ui.spinner();
                    }
                },
            );
        });
        ui.add_space(8.0);
        // Version et résultat de la dernière vérification sur la même ligne
        // quand ça tient (tout reste visible à la taille par défaut) ; un
        // long message d'erreur passe à la ligne au lieu d'être coupé.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.label(
                RichText::new(format!(
                    "Audio Config Manager · Version {}",
                    crate::updater::CURRENT_VERSION
                ))
                .font(theme::regular(12.5))
                .color(p.secondary),
            );
            if let Some((text, tone)) = &self.update.status {
                ui.add(
                    Label::new(
                        RichText::new(text)
                            .font(theme::regular(12.5))
                            .color(tone.color(&p)),
                    )
                    .wrap(),
                );
            }
        });
        if check_update {
            self.start_update_check(&ctx, true);
        }
        if install_update {
            self.start_update_install(&ctx);
        }
        if choose_folder {
            self.start_choose_folder(&ctx);
        }
        if save {
            self.start_save_settings(&ctx);
        }
        if theme_changed {
            // Application immédiate, puis sauvegarde de la préférence pour
            // qu'elle survive au redémarrage sans attendre « Enregistrer ».
            self.apply_theme_preference(&ctx);
            self.persist_theme(&ctx);
        }
    }

    /// Vérifie les mises à jour sur GitHub. `manual` = lancée par le bouton
    /// « Vérifier » (les erreurs et le résultat « à jour » sont affichés) ;
    /// au démarrage, la vérification est silencieuse en cas d'erreur.
    pub(super) fn start_update_check(&mut self, ctx: &egui::Context, manual: bool) {
        if self.update.checking {
            return;
        }
        self.update.checking = true;
        if manual {
            self.update.status =
                Some(("Vérification des mises à jour…".to_string(), Tone::Neutral));
        }
        self.send_later(ctx, move || UiMsg::UpdateChecked {
            manual,
            result: crate::updater::check_latest(),
        });
    }

    /// Télécharge et installe la mise à jour disponible, puis relance
    /// l'application (le processus courant se remplace lui-même).
    pub(super) fn start_update_install(&mut self, ctx: &egui::Context) {
        if self.update.checking {
            return;
        }
        let Some(info) = self.update.available.clone() else {
            return;
        };
        self.update.checking = true;
        self.update.status = Some((
            format!("Téléchargement de la version {}…", info.version),
            Tone::Neutral,
        ));
        self.send_later(ctx, move || match crate::updater::apply_update(&info) {
            Err(e) => UiMsg::UpdateFailed(e),
            Ok(never) => match never {},
        });
    }

    /// Enregistre le thème choisi dans `settings.json` (les autres réglages
    /// non enregistrés du formulaire ne sont pas touchés).
    pub(super) fn persist_theme(&mut self, ctx: &egui::Context) {
        let preference = self.settings.theme;
        self.send_later(ctx, move || {
            UiMsg::ThemeSaved(crate::service::set_theme(preference).map(|_| ()))
        });
    }

    // -----------------------------------------------------------------------
    // Actions (dialogues natifs + tâches en arrière-plan)
    // -----------------------------------------------------------------------

    pub(super) fn start_save(&mut self, ctx: &egui::Context) {
        if self.busy > 0 {
            return;
        }
        let default_name = crate::service::default_profile_name();
        let Some(path) = rfd::FileDialog::new()
            .set_title("Sauvegarder un profil audio")
            .set_file_name(&default_name)
            .add_filter("Profil audio JSON", &["json"])
            .save_file()
        else {
            self.set_status("Sauvegarde annulée.", Tone::Neutral);
            return;
        };
        self.busy += 1;
        self.set_status("Sauvegarde du profil en cours…", Tone::Neutral);
        self.send_later(ctx, move || {
            UiMsg::SaveDone(crate::service::save_profile_to(&path))
        });
    }

    pub(super) fn start_import(&mut self, ctx: &egui::Context) {
        if self.busy > 0 {
            return;
        }
        let Some(file) = rfd::FileDialog::new()
            .set_title("Importer un profil audio")
            .add_filter("Profil audio JSON", &["json"])
            .pick_file()
        else {
            return;
        };
        self.busy += 1;
        self.send_later(ctx, move || {
            UiMsg::ImportDone(crate::service::import_profile_from(&file))
        });
    }

    pub(super) fn start_restore(&mut self, path: &str, ctx: &egui::Context) {
        if self.busy > 0 {
            return;
        }
        let path = path.to_string();
        self.busy += 1;
        self.set_status("Restauration en cours…", Tone::Neutral);
        self.send_later(ctx, move || {
            UiMsg::RestoreDone(crate::service::restore_profile(&path))
        });
    }

    pub(super) fn start_delete(&mut self, path: &str, ctx: &egui::Context) {
        if self.busy > 0 {
            return;
        }
        let path = path.to_string();
        self.busy += 1;
        self.send_later(ctx, move || {
            UiMsg::DeleteDone(crate::service::delete_profile(&path))
        });
    }

    pub(super) fn start_choose_folder(&mut self, ctx: &egui::Context) {
        if self.busy > 0 {
            return;
        }
        let Some(folder) = rfd::FileDialog::new()
            .set_title("Choisir le dossier des profils")
            .pick_folder()
        else {
            return;
        };
        self.busy += 1;
        self.send_later(ctx, move || {
            UiMsg::FolderChosen(crate::service::set_profiles_folder(&folder))
        });
    }

    pub(super) fn start_save_settings(&mut self, ctx: &egui::Context) {
        if self.busy > 0 {
            return;
        }
        self.busy += 1;
        let new_settings = self.settings.to_settings();
        self.send_later(ctx, move || {
            UiMsg::SettingsSaved(crate::service::update_settings(new_settings))
        });
    }

    pub(super) fn start_open_folder(&mut self) {
        if let Err(e) = crate::service::open_profiles_folder() {
            self.push_toast(&e, Tone::Error);
        }
    }

    pub(super) fn open_preview(&mut self, profile: &ProfileEntry, ctx: &egui::Context) {
        let path = profile.path.clone();
        self.preview = Some(super::PreviewState {
            path: path.clone(),
            name: profile.name.clone(),
            result: None,
        });
        self.send_later(ctx, move || {
            let result = crate::service::preview_profile(&path);
            UiMsg::Preview { path, result }
        });
    }
}

//! Interface native egui : état de l'application, navigation, messages
//! venus des threads de travail, modales et toasts.

pub mod theme;
mod views;
mod widgets;

use crate::app_routing::DeviceOverview;
use crate::profiles::ProfileEntry;
use crate::service::{AppSessionsResult, PreviewResult, ProfilesFolder};
use crate::settings::{Settings, ThemePreference};
use eframe::egui::{self, Align2, Color32, CornerRadius, Margin, Order, Stroke};
use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use theme::Palette;
use widgets::Tone;

/// Vue active (entrée de la barre latérale).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum View {
    Overview,
    Profiles,
    Apps,
    Settings,
}

/// Flux audio d'une route par application.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum FlowKey {
    Output,
    Input,
}

impl FlowKey {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            FlowKey::Output => "output",
            FlowKey::Input => "input",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            FlowKey::Output => "Sortie",
            FlowKey::Input => "Entrée",
        }
    }
}

/// Formulaire des paramètres (copie éditable des réglages persistés).
pub(super) struct SettingsForm {
    pub(super) profiles_folder: String,
    pub(super) backup_before_restore: bool,
    pub(super) auto_save_on_start: bool,
    pub(super) watch_devices: bool,
    pub(super) keep_versions: u32,
    pub(super) theme: ThemePreference,
}

impl SettingsForm {
    pub(super) fn from_settings(settings: &Settings) -> Self {
        SettingsForm {
            profiles_folder: settings.profiles_folder.clone(),
            backup_before_restore: settings.backup_before_restore,
            auto_save_on_start: settings.auto_save_on_start,
            watch_devices: settings.watch_devices,
            keep_versions: settings.keep_versions,
            theme: settings.theme,
        }
    }

    pub(super) fn to_settings(&self) -> Settings {
        Settings {
            profiles_folder: self.profiles_folder.trim().to_string(),
            backup_before_restore: self.backup_before_restore,
            auto_save_on_start: self.auto_save_on_start,
            keep_versions: self.keep_versions,
            watch_devices: self.watch_devices,
            theme: self.theme,
        }
    }
}

/// État de la modale d'aperçu avant restauration.
pub(super) struct PreviewState {
    pub(super) path: String,
    pub(super) name: String,
    pub(super) result: Option<Result<PreviewResult, String>>,
}

/// État de la mise à jour automatique dans l'interface.
#[derive(Default)]
pub(super) struct UpdateState {
    /// Mise à jour disponible (dernière vérification réussie).
    pub(super) available: Option<crate::updater::UpdateInfo>,
    /// Vérification ou installation en cours.
    pub(super) checking: bool,
    pub(super) status: Option<(String, Tone)>,
}

/// Notification éphémère (coin supérieur droit).
pub(super) struct Toast {
    pub(super) text: String,
    pub(super) tone: Tone,
    pub(super) created: Instant,
}

/// Messages envoyés par les threads de travail à l'interface.
pub(super) enum UiMsg {
    Overview(Result<DeviceOverview, String>),
    Profiles(Result<ProfilesFolder, String>),
    Preview {
        path: String,
        result: Result<PreviewResult, String>,
    },
    SaveDone(Result<String, String>),
    RestoreDone(Result<String, String>),
    DeleteDone(Result<String, String>),
    ImportDone(Result<String, String>),
    AppSessions(Result<AppSessionsResult, String>),
    RouteDone {
        pid: u32,
        flow: FlowKey,
        name: String,
        target: String,
        result: Result<(), String>,
    },
    WatchBackup {
        backup: String,
    },
    FolderChosen(Result<Settings, String>),
    SettingsSaved(Result<Settings, String>),
    ThemeSaved(Result<(), String>),
    AutoBackupDone(Result<String, String>),
    UpdateChecked {
        manual: bool,
        result: Result<Option<crate::updater::UpdateInfo>, String>,
    },
    UpdateFailed(String),
}

/// État complet de l'application egui.
pub struct AudioConfigApp {
    pub(super) palette: Palette,
    /// Mode (clair/sombre) avec lequel Mica a été activé au démarrage, ou
    /// `None` si le fond Mica n'est pas disponible.
    mica_dark: Option<bool>,
    pub(super) icon: Option<egui::TextureHandle>,
    pub(super) view: View,
    tx: Sender<UiMsg>,
    rx: Receiver<UiMsg>,
    /// Nombre d'actions en cours (boutons désactivés tant qu'il est > 0).
    pub(super) busy: u32,
    pub(super) overview: Option<Result<DeviceOverview, String>>,
    overview_pending: bool,
    pub(super) profiles: Option<Result<ProfilesFolder, String>>,
    profiles_pending: bool,
    pub(super) preview: Option<PreviewState>,
    pub(super) confirm_delete: Option<ProfileEntry>,
    pub(super) apps: Option<Result<AppSessionsResult, String>>,
    apps_pending: bool,
    apps_loaded_at: Option<Instant>,
    pub(super) route_pending: HashSet<(u32, FlowKey)>,
    pub(super) settings: SettingsForm,
    pub(super) settings_error: Option<String>,
    pub(super) settings_status: Option<(String, Tone)>,
    pub(super) status: Option<(String, Tone)>,
    pub(super) toasts: Vec<Toast>,
    pub(super) update: UpdateState,
}

/// Icône de la fenêtre : PNG 128×128 embarqué dans l'exécutable.
pub fn app_icon() -> egui::IconData {
    match image::load_from_memory(include_bytes!("../../icons/128x128.png")) {
        Ok(image) => {
            let rgba = image.to_rgba8();
            let (width, height) = rgba.dimensions();
            egui::IconData {
                rgba: rgba.into_raw(),
                width,
                height,
            }
        }
        Err(_) => egui::IconData::default(),
    }
}

/// Décode l'icône PNG pour l'afficher dans la barre latérale.
fn load_icon_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let image = image::load_from_memory(include_bytes!("../../icons/128x128.png")).ok()?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let color_image = egui::ColorImage::from_rgba_unmultiplied(
        [width as usize, height as usize],
        rgba.as_raw(),
    );
    Some(ctx.load_texture("app-icon", color_image, egui::TextureOptions::LINEAR))
}

/// `#rrggbb` → couleur egui.
fn parse_hex_color(hex: &str) -> Option<Color32> {
    let hex = hex.trim().strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

/// Couleur d'accent : accent Windows, ou bleu Fluent par défaut.
fn accent_color(dark: bool) -> Color32 {
    crate::appearance::system_accent_color()
        .and_then(|hex| parse_hex_color(&hex))
        .unwrap_or(if dark {
            Color32::from_rgb(0x4c, 0xc2, 0xff)
        } else {
            Color32::from_rgb(0x00, 0x67, 0xc0)
        })
}

/// Cadre des modales (fond carte, coins arrondis, ombre portée).
fn modal_frame(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.card_border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(24, 22))
        .shadow(egui::epaint::Shadow {
            offset: [0, 12],
            blur: 32,
            spread: 0,
            color: Color32::from_black_alpha(70),
        })
}

impl AudioConfigApp {
    /// Démarre l'application : thème (thème Windows, accent, Mica), réglages,
    /// chargements initiaux, veille des périphériques, sauvegarde au démarrage.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        let (tx, rx) = mpsc::channel::<UiMsg>();
        let (settings, settings_error) = match crate::settings::load() {
            Ok(settings) => (settings, None),
            Err(e) => (Settings::default(), Some(e)),
        };
        // Thème : préférence enregistrée (`theme`), sinon thème Windows.
        // Mica n'est appliqué que dans le mode (clair/sombre) où il a été
        // activé au démarrage ; un thème forcé différent reste opaque.
        let dark = settings.theme.is_dark(crate::appearance::is_light_theme());
        let accent = accent_color(dark);
        let mica_applied =
            crate::appearance::transparency_allowed() && crate::appearance::apply_mica(cc, dark);
        let palette = Palette::build(dark, accent, mica_applied);
        theme::install_fonts(&ctx);
        theme::apply(&ctx, &palette);

        let mut app = AudioConfigApp {
            palette,
            mica_dark: mica_applied.then_some(dark),
            icon: load_icon_texture(&ctx),
            view: View::Overview,
            tx: tx.clone(),
            rx,
            busy: 0,
            overview: None,
            overview_pending: false,
            profiles: None,
            profiles_pending: false,
            preview: None,
            confirm_delete: None,
            apps: None,
            apps_pending: false,
            apps_loaded_at: None,
            route_pending: HashSet::new(),
            settings: SettingsForm::from_settings(&settings),
            settings_error,
            settings_status: None,
            status: None,
            toasts: Vec::new(),
            update: UpdateState::default(),
        };

        app.refresh_overview(&ctx);
        app.refresh_profiles(&ctx);

        // Veille des périphériques (IMMNotificationClient) : à chaque
        // changement réel des défauts, relit l'option et crée une sauvegarde
        // horodatée, puis prévient l'interface.
        let tx_watch = tx.clone();
        let ctx_watch = ctx.clone();
        if let Err(e) = crate::app_routing::spawn_default_device_watch(move |_defaults| {
            let Ok(current) = crate::settings::load() else {
                return;
            };
            if !current.watch_devices {
                return;
            }
            match crate::service::create_auto_backup(&current) {
                Ok(backup) => {
                    let _ = tx_watch.send(UiMsg::WatchBackup { backup });
                    ctx_watch.request_repaint();
                }
                Err(e) => {
                    crate::logging::warn(&format!("sauvegarde automatique impossible : {e}"));
                }
            }
        }) {
            crate::logging::warn(&format!("watchDevices indisponible : {e}"));
        }

        // Vérification silencieuse des mises à jour au démarrage.
        app.start_update_check(&ctx, false);

        // Sauvegarde automatique au démarrage (autoSaveOnStart).
        if app.settings_error.is_none() && settings.auto_save_on_start {
            let tx_start = tx.clone();
            let ctx_start = ctx;
            std::thread::spawn(move || {
                let result = crate::settings::load()
                    .and_then(|settings| crate::service::create_auto_backup(&settings));
                let _ = tx_start.send(UiMsg::AutoBackupDone(result));
                ctx_start.request_repaint();
            });
        }
        app
    }

    /// Lance une tâche en arrière-plan et renvoie son message à l'interface
    /// (avec réveil d'egui au passage).
    pub(super) fn send_later<F>(&self, ctx: &egui::Context, job: F)
    where
        F: FnOnce() -> UiMsg + Send + 'static,
    {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let message = job();
            let _ = tx.send(message);
            ctx.request_repaint();
        });
    }

    pub(super) fn refresh_overview(&mut self, ctx: &egui::Context) {
        if self.overview_pending {
            return;
        }
        self.overview_pending = true;
        self.send_later(ctx, || UiMsg::Overview(crate::service::overview()));
    }

    pub(super) fn refresh_profiles(&mut self, ctx: &egui::Context) {
        if self.profiles_pending {
            return;
        }
        self.profiles_pending = true;
        self.send_later(ctx, || UiMsg::Profiles(crate::service::profiles_folder()));
    }

    pub(super) fn refresh_apps(&mut self, ctx: &egui::Context) {
        if self.apps_pending {
            return;
        }
        self.apps_pending = true;
        self.send_later(ctx, || UiMsg::AppSessions(crate::service::app_sessions()));
    }

    pub(super) fn set_status(&mut self, text: &str, tone: Tone) {
        self.status = Some((text.to_string(), tone));
    }

    pub(super) fn push_toast(&mut self, text: &str, tone: Tone) {
        self.toasts.push(Toast {
            text: text.to_string(),
            tone,
            created: Instant::now(),
        });
    }

    /// Erreur utilisateur standard : toast + barre de statut, même message.
    pub(super) fn report_error(&mut self, error: String) {
        self.push_toast(&error, Tone::Error);
        self.set_status(&error, Tone::Error);
    }

    /// Réapplique le thème selon `settings.theme` (bascule clair/sombre
    /// immédiate depuis Paramètres). Mica n'est réutilisé que si le mode
    /// correspond à celui activé au démarrage.
    pub(super) fn apply_theme_preference(&mut self, ctx: &egui::Context) {
        let dark = self
            .settings
            .theme
            .is_dark(crate::appearance::is_light_theme());
        let accent = accent_color(dark);
        let backdrop = self.mica_dark == Some(dark);
        self.palette = Palette::build(dark, accent, backdrop);
        theme::apply(ctx, &self.palette);
        ctx.request_repaint();
    }

    /// Fin d'une action sur les profils (sauvegarde, restauration,
    /// suppression, import) : libère `busy`, affiche le message et rafraîchit
    /// les listes. `overview` = la vue d'ensemble et la barre de statut
    /// doivent aussi être mises à jour.
    fn finish_profile_action(
        &mut self,
        ctx: &egui::Context,
        result: Result<String, String>,
        overview: bool,
    ) {
        self.busy = self.busy.saturating_sub(1);
        match result {
            Ok(message) => {
                self.push_toast(&message, Tone::Success);
                if overview {
                    self.set_status(&message, Tone::Success);
                }
                self.refresh_profiles(ctx);
                if overview {
                    self.refresh_overview(ctx);
                }
            }
            Err(e) => self.report_error(e),
        }
    }

    /// Traite les messages des tâches en arrière-plan.
    fn drain_messages(&mut self, ctx: &egui::Context) {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                UiMsg::Overview(result) => {
                    self.overview_pending = false;
                    self.overview = Some(result);
                }
                UiMsg::Profiles(result) => {
                    self.profiles_pending = false;
                    self.profiles = Some(result);
                }
                UiMsg::Preview { path, result } => {
                    if let Some(preview) = &mut self.preview {
                        if preview.path == path {
                            preview.result = Some(result);
                        }
                    }
                }
                UiMsg::SaveDone(result) | UiMsg::RestoreDone(result) => {
                    self.finish_profile_action(ctx, result, true);
                }
                UiMsg::DeleteDone(result) => {
                    self.finish_profile_action(ctx, result, true);
                }
                UiMsg::ImportDone(result) => {
                    self.finish_profile_action(ctx, result, false);
                }
                UiMsg::AppSessions(result) => {
                    self.apps_pending = false;
                    self.apps_loaded_at = Some(Instant::now());
                    self.apps = Some(result);
                }
                UiMsg::RouteDone {
                    pid,
                    flow,
                    name,
                    target,
                    result,
                } => {
                    self.route_pending.remove(&(pid, flow));
                    match result {
                        Ok(()) => {
                            self.push_toast(&format!("{name} → {target}"), Tone::Success);
                        }
                        Err(e) => self.push_toast(&e, Tone::Error),
                    }
                    // Relecture immédiate : la liste affiche la nouvelle route
                    // (ou l'ancienne si l'écriture a échoué).
                    self.apps_loaded_at = None;
                    self.refresh_apps(ctx);
                }
                UiMsg::WatchBackup { backup } => {
                    let file = backup
                        .rsplit(['\\', '/'])
                        .next()
                        .unwrap_or(&backup)
                        .to_string();
                    self.push_toast(
                        &format!("Périphériques modifiés — sauvegarde créée : {file}"),
                        Tone::Info,
                    );
                    self.refresh_overview(ctx);
                    self.refresh_profiles(ctx);
                }
                UiMsg::FolderChosen(result) => {
                    self.busy = self.busy.saturating_sub(1);
                    match result {
                        Ok(settings) => {
                            self.settings = SettingsForm::from_settings(&settings);
                            self.settings_status = None;
                            self.push_toast("Dossier des profils modifié", Tone::Success);
                            self.refresh_profiles(ctx);
                            self.refresh_overview(ctx);
                        }
                        Err(e) => self.push_toast(&e, Tone::Error),
                    }
                }
                UiMsg::SettingsSaved(result) => {
                    self.busy = self.busy.saturating_sub(1);
                    match result {
                        Ok(settings) => {
                            self.settings = SettingsForm::from_settings(&settings);
                            self.settings_error = None;
                            self.settings_status =
                                Some(("Paramètres enregistrés.".to_string(), Tone::Success));
                            self.push_toast("Paramètres enregistrés", Tone::Success);
                            if self.palette.dark
                                != self
                                    .settings
                                    .theme
                                    .is_dark(crate::appearance::is_light_theme())
                            {
                                self.apply_theme_preference(ctx);
                            }
                            self.refresh_overview(ctx);
                        }
                        Err(e) => {
                            self.settings_status = Some((e.clone(), Tone::Error));
                            self.push_toast(&e, Tone::Error);
                        }
                    }
                }
                UiMsg::ThemeSaved(result) => {
                    if let Err(e) = result {
                        self.report_error(e);
                    }
                }
                UiMsg::AutoBackupDone(result) => match result {
                    Ok(_) => {
                        self.refresh_profiles(ctx);
                        self.refresh_overview(ctx);
                    }
                    Err(e) => {
                        crate::logging::warn(&format!("sauvegarde au démarrage impossible : {e}"));
                    }
                },
                UiMsg::UpdateChecked { manual, result } => {
                    self.handle_update_checked(manual, result);
                }
                // `apply_update` ne revient qu'en cas d'échec (succès =
                // relance de l'application et fin du processus courant).
                UiMsg::UpdateFailed(error) => self.update_failed(error),
            }
        }
    }

    /// Résultat d'une vérification de mise à jour : met à jour le statut de
    /// la vue Paramètres et prévient l'utilisateur (toast).
    fn handle_update_checked(
        &mut self,
        manual: bool,
        result: Result<Option<crate::updater::UpdateInfo>, String>,
    ) {
        self.update.checking = false;
        match result {
            Ok(Some(info)) => {
                self.update.status = Some((
                    format!("Version {} disponible.", info.version),
                    Tone::Info,
                ));
                let toast = format!("Mise à jour {} disponible (Paramètres)", info.version);
                self.update.available = Some(info);
                self.push_toast(&toast, Tone::Info);
            }
            Ok(None) => {
                self.update.available = None;
                if manual {
                    self.update.status = Some((
                        format!(
                            "Vous utilisez la dernière version ({}).",
                            crate::updater::CURRENT_VERSION
                        ),
                        Tone::Success,
                    ));
                    self.push_toast("Application à jour", Tone::Success);
                }
            }
            Err(e) => {
                if manual {
                    self.update_failed(e);
                } else {
                    crate::logging::warn(&format!(
                        "vérification des mises à jour impossible : {e}"
                    ));
                }
            }
        }
    }

    /// Échec d'une vérification ou d'une installation : statut + toast.
    fn update_failed(&mut self, error: String) {
        self.update.checking = false;
        self.update.status = Some((error.clone(), Tone::Error));
        self.push_toast(&error, Tone::Error);
    }

    /// Change de vue et recharge ses données.
    pub(super) fn switch_view(&mut self, view: View, ctx: &egui::Context) {
        self.view = view;
        match view {
            View::Overview => self.refresh_overview(ctx),
            View::Profiles => self.refresh_profiles(ctx),
            View::Apps => {
                self.apps_loaded_at = None;
                self.refresh_apps(ctx);
            }
            View::Settings => {
                if let Ok(settings) = crate::settings::load() {
                    self.settings = SettingsForm::from_settings(&settings);
                    self.settings_error = None;
                }
                self.settings_status = None;
            }
        }
    }

    /// Barre latérale : marque, navigation, badge d'état.
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        let frame = egui::Frame::new()
            .fill(p.sidebar)
            .inner_margin(Margin::symmetric(14, 18));
        egui::Panel::left("sidebar")
            .exact_size(232.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(frame)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    if let Some(icon) = &self.icon {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
                        ui.painter().image(
                            icon.id(),
                            rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    ui.label(
                        egui::RichText::new("Audio Config Manager")
                            .font(theme::semibold(13.5))
                            .color(p.text),
                    );
                });
                ui.add_space(20.0);
                let items = [
                    (View::Overview, widgets::Icon::Home, "Vue d'ensemble"),
                    (View::Profiles, widgets::Icon::Folder, "Profils"),
                    (View::Apps, widgets::Icon::List, "Applications"),
                    (View::Settings, widgets::Icon::Gear, "Paramètres"),
                ];
                for (view, icon, label) in items {
                    let selected = self.view == view;
                    if widgets::nav_item(ui, icon, label, selected, &p).clicked() && !selected {
                        let ctx = ui.ctx().clone();
                        self.switch_view(view, &ctx);
                    }
                    ui.add_space(2.0);
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.add_space(6.0);
                    let (text, color) = match &self.overview {
                        None => ("● Vérification…".to_string(), p.secondary),
                        Some(Ok(_)) => ("● Prêt".to_string(), p.green),
                        Some(Err(_)) => ("● Indisponible".to_string(), p.red),
                    };
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(text)
                                .font(theme::regular(12.5))
                                .color(color),
                        );
                    });
                });
            });
    }

    /// Toasts empilés en haut à droite, avec fondu de sortie.
    fn show_toasts(&mut self, ctx: &egui::Context) {
        self.toasts
            .retain(|toast| toast.created.elapsed() < Duration::from_secs(5));
        if self.toasts.is_empty() {
            return;
        }
        let p = self.palette;
        egui::Area::new(egui::Id::unique("toasts"))
            .anchor(Align2::RIGHT_TOP, [-20.0, 18.0])
            .order(Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_max_width(360.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                for toast in &self.toasts {
                    let age = toast.created.elapsed().as_secs_f32();
                    let fade = if age > 4.2 {
                        ((5.0 - age) / 0.8).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let fg = toast.tone.color(&p);
                    let frame = egui::Frame::new()
                        .fill(p.card)
                        .stroke(Stroke::new(1.0, theme::with_alpha(fg, 0.65)))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 10))
                        .shadow(egui::epaint::Shadow {
                            offset: [0, 4],
                            blur: 14,
                            spread: 0,
                            color: Color32::from_black_alpha(50),
                        });
                    frame.show(ui, |ui| {
                        ui.set_max_width(330.0);
                        ui.horizontal(|ui| {
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(10.0, 18.0),
                                egui::Sense::hover(),
                            );
                            ui.painter().circle_filled(
                                rect.center(),
                                4.0,
                                theme::with_alpha(fg, fade),
                            );
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&toast.text)
                                        .font(theme::regular(13.0))
                                        .color(theme::with_alpha(p.text, fade)),
                                )
                                .wrap(),
                            );
                        });
                    });
                }
            });
    }

    /// Modales : aperçu avant restauration, confirmation de suppression.
    fn show_modals(&mut self, ctx: &egui::Context) {
        let p = self.palette;

        // Confirmation de suppression.
        let mut delete_path: Option<String> = None;
        let mut cancel_delete = false;
        if let Some(profile) = &self.confirm_delete {
            let modal = egui::Modal::new(egui::Id::unique("confirm-modal"))
                .backdrop_color(Color32::from_black_alpha(130))
                .frame(modal_frame(&p));
            let response = modal.show(ctx, |ui| {
                ui.set_width(400.0);
                ui.label(
                    egui::RichText::new("Supprimer ce profil ?")
                        .font(theme::semibold(19.0))
                        .color(p.text),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(&profile.name)
                        .font(theme::regular(13.5))
                        .color(p.secondary),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(
                        "Cette action est définitive et ne peut pas être annulée.",
                    )
                    .font(theme::regular(13.0))
                    .color(p.secondary),
                );
                ui.add_space(18.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, "Supprimer", widgets::ButtonKind::Danger, &p).clicked()
                    {
                        delete_path = Some(profile.path.clone());
                    }
                    if widgets::button(ui, "Annuler", widgets::ButtonKind::Ghost, &p).clicked() {
                        cancel_delete = true;
                    }
                });
            });
            if response.should_close() {
                cancel_delete = true;
            }
        }
        if cancel_delete || delete_path.is_some() {
            self.confirm_delete = None;
        }
        if let Some(path) = delete_path {
            self.start_delete(&path, ctx);
        }

        // Aperçu avant restauration.
        let mut restore_path: Option<String> = None;
        let mut close_preview = false;
        if let Some(preview) = &self.preview {
            let modal = egui::Modal::new(egui::Id::unique("preview-modal"))
                .backdrop_color(Color32::from_black_alpha(130))
                .frame(modal_frame(&p));
            let response = modal.show(ctx, |ui| {
                ui.set_width(560.0);
                ui.label(
                    egui::RichText::new("Restaurer ce profil ?")
                        .font(theme::semibold(19.0))
                        .color(p.text),
                );
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(&preview.name)
                        .font(theme::regular(13.5))
                        .color(p.secondary),
                );
                ui.add_space(12.0);
                egui::ScrollArea::vertical()
                    .max_height(400.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| match &preview.result {
                        None => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    egui::RichText::new("Lecture du profil…")
                                        .font(theme::regular(13.0))
                                        .color(p.secondary),
                                );
                            });
                        }
                        Some(Ok(result)) => views::preview_content(ui, &p, result),
                        Some(Err(e)) => {
                            ui.label(
                                egui::RichText::new(e)
                                    .font(theme::regular(13.0))
                                    .color(p.red),
                            );
                        }
                    });
                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new(
                        "La restauration applique les périphériques par défaut et les volumes enregistrés.",
                    )
                    .font(theme::regular(12.5))
                    .color(p.secondary),
                );
                ui.add_space(16.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ready = preview.result.is_some();
                    ui.add_enabled_ui(ready, |ui| {
                        if widgets::button(
                            ui,
                            "Restaurer ce profil",
                            widgets::ButtonKind::Primary,
                            &p,
                        )
                        .clicked()
                        {
                            restore_path = Some(preview.path.clone());
                        }
                    });
                    if widgets::button(ui, "Annuler", widgets::ButtonKind::Ghost, &p).clicked() {
                        close_preview = true;
                    }
                });
            });
            if response.should_close() {
                close_preview = true;
            }
        }
        if close_preview || restore_path.is_some() {
            self.preview = None;
        }
        if let Some(path) = restore_path {
            self.start_restore(&path, ctx);
        }
    }
}

impl eframe::App for AudioConfigApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.palette.backdrop {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            self.palette.bg.to_normalized_gamma_f32()
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_messages(&ctx);

        // Auto-refresh de la vue « Applications » toutes les 15 s (jamais
        // pendant qu'une liste déroulante est ouverte ou qu'une route
        // s'écrit).
        if self.view == View::Apps
            && !self.apps_pending
            && self.route_pending.is_empty()
            && !ctx.any_popup_open()
        {
            let due = self
                .apps_loaded_at
                .map(|at| at.elapsed() >= Duration::from_secs(15))
                .unwrap_or(true);
            if due {
                self.refresh_apps(&ctx);
            }
        }
        if self.view == View::Apps
            || self.busy > 0
            || self.update.checking
            || !self.toasts.is_empty()
            || matches!(self.preview, Some(PreviewState { result: None, .. }))
        {
            ctx.request_repaint_after(Duration::from_millis(150));
        }

        self.sidebar(ui);

        // Barreau de statut global, en bas de la zone de contenu.
        if let Some((text, tone)) = self.status.clone() {
            let p = self.palette;
            egui::Panel::bottom("status-bar")
                .resizable(false)
                .show_separator_line(false)
                .frame(
                    egui::Frame::new()
                        .fill(p.bg)
                        .inner_margin(Margin::symmetric(30, 14)),
                )
                .show(ui, |ui| {
                    widgets::status_bar(ui, &text, tone, &p);
                });
        }

        let p = self.palette;
        let central = egui::Frame::new()
            .fill(p.bg)
            .inner_margin(Margin::symmetric(30, 24));
        egui::CentralPanel::default()
            .frame(central)
            .show(ui, |ui| match self.view {
                View::Overview => self.view_overview(ui),
                View::Profiles => self.view_profiles(ui),
                View::Apps => self.view_apps(ui),
                View::Settings => {
                    // Défilement de secours si la fenêtre est plus basse que le
                    // contenu (la taille par défaut affiche tout sans défiler).
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.view_settings(ui));
                }
            });

        self.show_toasts(&ctx);
        self.show_modals(&ctx);
    }
}

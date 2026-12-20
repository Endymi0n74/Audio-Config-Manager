//! Point d'entrée — application audio 100 % Rust : interface native egui et
//! moteur audio Windows en FFI/COM direct (aucun PowerShell, aucun WebView).
//! Windows uniquement, comme l'application elle-même.

// Lié en tant qu'application GUI (subsystem Windows) même en debug : aucune
// fenêtre de terminal ne s'ouvre à côté de l'interface. Les avertissements
// sont conservés dans `%APPDATA%\Audio Config Manager\debug.log` (voir
// src/logging.rs).
#![windows_subsystem = "windows"]

mod app_routing;
mod appearance;
mod audio_config;
mod logging;
mod profiles;
mod route_cli;
mod service;
mod settings;
mod ui;
mod updater;

use eframe::egui;

fn main() {
    // Invocation en ligne de commande : `Audio Config Manager.exe route …`
    // exécute la CLI de débogage (sans démarrer l'interface). L'exe étant
    // lié en subsystem GUI, une console est rattachée avant toute sortie
    // (voir route_cli.rs).
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("route") {
        route_cli::attach_console();
        std::process::exit(route_cli::run(&args[1..]));
    }

    // Supprime l'ancien exécutable resté après une mise à jour.
    updater::cleanup_old_exe();

    // Lancée par une mise à jour : la nouvelle instance doit confirmer son
    // démarrage (une fois l'interface créée) via un jeton dans %TEMP%.
    let confirm_token: Option<std::path::PathBuf> =
        if args.first().map(String::as_str) == Some(updater::CONFIRM_ARG) {
            args.get(1).map(std::path::PathBuf::from)
        } else {
            None
        };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Audio Config Manager")
            .with_inner_size([1120.0, 840.0])
            .with_min_inner_size([1000.0, 720.0])
            .with_app_id("com.endymi0n74.audioconfigmanager")
            .with_transparent(appearance::transparency_allowed())
            .with_icon(ui::app_icon()),
        ..Default::default()
    };
    if let Err(error) = eframe::run_native(
        "Audio Config Manager",
        options,
        Box::new(move |cc| {
            let app = ui::AudioConfigApp::new(cc);
            if let Some(token) = confirm_token {
                updater::write_confirmation(&token);
            }
            Ok(Box::new(app))
        }),
    ) {
        logging::warn(&format!("lancement de l'interface impossible : {error}"));
        // Code de sortie non nul : la mise à jour automatique détecte ainsi
        // une nouvelle version qui ne démarre pas et revient à l'ancienne.
        std::process::exit(1);
    }
}

/// Test anti-régression : le binaire doit rester lié en mode GUI
/// (subsystem PE = 2), faute de quoi une fenêtre de terminal s'ouvrirait
/// au lancement. On lit l'en-tête PE du binaire courant (`cargo test`
/// recompile la crate avec les mêmes attributs, donc le binaire de test
/// hérite de `#![windows_subsystem = "windows"]`).
#[cfg(all(test, windows))]
mod subsystem_test {
    use std::path::Path;

    /// Lit la valeur `Subsystem` de l'en-tête PE d'un exécutable Windows
    /// (2 = GUI, 3 = Console) en suivant la signature `PE\0\0`.
    fn pe_subsystem(exe: &Path) -> u16 {
        let bytes = std::fs::read(exe).expect("lecture de l'exécutable impossible");
        assert!(bytes.len() > 0x40, "fichier trop court pour un exécutable PE");
        let pe_off =
            u32::from_le_bytes([bytes[0x3c], bytes[0x3d], bytes[0x3e], bytes[0x3f]]) as usize;
        assert_eq!(&bytes[pe_off..pe_off + 4], b"PE\0\0", "signature PE absente");
        u16::from_le_bytes([bytes[pe_off + 0x5c], bytes[pe_off + 0x5d]])
    }

    #[test]
    fn main_binary_is_linked_as_gui_subsystem() {
        let exe = std::env::current_exe().expect("chemin du binaire courant introuvable");
        assert_eq!(
            pe_subsystem(&exe),
            2,
            "{} doit être lié en GUI (subsystem 2), pas en console (3) — vérifier \
             l'attribut #![windows_subsystem = \"windows\"] dans main.rs",
            exe.display()
        );
    }
}

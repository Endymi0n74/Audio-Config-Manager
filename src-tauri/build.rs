//! Ressources Windows de l'exécutable : icône et informations de version
//! (remplace l'embarquement d'icône de l'ancien tauri-build).

fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("icons/icon.ico");
        resource.set("FileDescription", "Audio Config Manager");
        resource.set("ProductName", "Audio Config Manager");
        resource.set("FileVersion", env!("CARGO_PKG_VERSION"));
        resource.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        resource.set("LegalCopyright", "Endymi0n74");
        if let Err(error) = resource.compile() {
            // Sans rc.exe (outil Windows SDK absent), l'exe reste valide :
            // l'icône est un supplément, pas une condition de build.
            println!("cargo:warning=ressources Windows non compilées : {error}");
        }
    }
}

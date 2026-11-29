// Every command the page can call is listed here so the remote capability in
// `capabilities/facebook.json` can allow them one by one.
const COMMANDS: &[&str] = &[
    "settings_open",
    "settings_event",
    "back_pressed",
    "back_page_result",
    "theme_color",
    "save_media",
    "copy_image",
];

fn main() {
    println!("cargo:rerun-if-changed=scripts");
    println!("cargo:rerun-if-changed=js");
    println!("cargo:rerun-if-changed=i18n");
    println!("cargo:rerun-if-changed=ui");
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}

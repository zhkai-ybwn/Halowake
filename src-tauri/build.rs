fn main() {
    println!("cargo:rerun-if-changed=permissions/windows.json");
    let manifest = tauri_build::AppManifest::new()
        .permissions_path_pattern("permissions/windows.json");
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("window ACL and Tauri build configuration");
}

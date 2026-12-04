fn main() {
    // The client's own commands are declared, so that none is allowed to a view by default:
    // only a capability names a view for them (client.md 4, check 2).
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&["service_state", "service_start"]))).expect("the client's build");
}

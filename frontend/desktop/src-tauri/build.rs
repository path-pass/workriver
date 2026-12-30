fn main() {
    // The terminal's libraries are bundled from src/vendor/ (`pnpm install && pnpm run vendor`):
    // without them the terminal's document would load and draw nothing.
    for f in ["xterm.mjs", "xterm.css", "addon-fit.mjs", "addon-webgl.mjs"] {
        let p = std::path::Path::new("../src/vendor").join(f);
        println!("cargo:rerun-if-changed={}", p.display());
        assert!(p.is_file(), "{} is missing: run `pnpm install && pnpm run vendor` in frontend/desktop", p.display());
    }
    // The client's own commands are declared, so that none is allowed to a view by default:
    // only a capability names a view for them (client.md 4, check 2).
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&["service_state", "service_start", "pty_open", "pty_read", "pty_write", "pty_resize", "pty_close", "pane_set"]))).expect("the client's build");
}

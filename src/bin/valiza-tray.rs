//! Tray launcher without a console window (Windows only; build with `--features tray`).
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(all(windows, feature = "tray"))]
fn main() {
    let root = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let paths = valiza::catalog::Paths::new(root);
    if let Err(e) = valiza::tray::run(paths.clone()) {
        let _ = std::fs::create_dir_all(paths.data());
        let _ = std::fs::write(paths.data().join("tray-error.log"), format!("{e:#}"));
    }
}

#[cfg(not(all(windows, feature = "tray")))]
fn main() {
    eprintln!("valiza-tray: doar Windows, build cu `cargo build --release --features tray`");
}

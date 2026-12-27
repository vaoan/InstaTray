//! `instatray-window [--port N] [--show]`: the interface, connected to the back (default port 48623);
//! `instatray-window --preview DIR`: pictures of the window without showing it.
//! `--settings` / `--actions ID` also open Ajustes / the Acciones of a row (to check them by hand).

// a window program on Windows: no console of its own
#![cfg_attr(windows, windows_subsystem = "windows")]

use instatray_window::{front, preview};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    if let Some(dir) = value("--preview") {
        if let Err(e) = preview::run(std::path::Path::new(&dir)) {
            eprintln!("preview: {e}");
            std::process::exit(1);
        }
        return;
    }
    let port = value("--port").and_then(|p| p.parse().ok()).unwrap_or(instatray_shared::channel::PORT);
    let also = if args.iter().any(|a| a == "--settings") {
        front::Also::Settings
    } else if let Some(id) = value("--actions").and_then(|v| v.parse().ok()) {
        front::Also::Actions(id)
    } else {
        front::Also::Nothing
    };
    std::process::exit(front::run(port, args.iter().any(|a| a == "--show"), also));
}

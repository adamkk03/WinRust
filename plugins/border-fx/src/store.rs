//! Reads and writes the BorderFX settings file in WinRust's own data directory, so the base WinRust finds it later.

use crate::settings::Settings;
use std::path::PathBuf;

const FILE: &str = "border-fx.txt";

pub fn path() -> Option<PathBuf> {
    winrust_common::style::data_file(FILE)
}

/// The saved settings, or the defaults if the file is missing or unreadable.
pub fn load() -> Settings {
    path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Settings::parse(&t)).unwrap_or_default()
}

/// Writes the settings. Best-effort: a read-only data dir (in the sandbox) just fails quietly.
pub fn save(s: &Settings) {
    if let Some(p) = path() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, s.to_text());
    }
}

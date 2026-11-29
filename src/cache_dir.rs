//! Location of the bundled build's cache directory.
//!
//! `build.rs` includes this file as a module, so the build script and the
//! library cannot disagree about where tessdata is.

use std::env;
use std::path::{Path, PathBuf};

/// Environment variable that sets the cache directory explicitly.
pub(crate) const CACHE_DIR_VAR: &str = "TESSERACT_RS_CACHE_DIR";

/// The per-user cache directory, or `None` when the environment gives
/// nothing to derive it from.
pub(crate) fn user_cache_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        let home = env_path("HOME")
            .or_else(|| env_path("USER").map(|user| Path::new("/Users").join(user)))?;
        Some(
            home.join("Library")
                .join("Application Support")
                .join("tesseract-rs"),
        )
    } else if cfg!(any(target_os = "linux", target_os = "freebsd")) {
        let home = env_path("HOME")
            .or_else(|| env_path("USER").map(|user| Path::new("/home").join(user)))?;
        Some(home.join(".tesseract-rs"))
    } else if cfg!(target_os = "windows") {
        let roaming = env_path("APPDATA").or_else(|| {
            env_path("USERPROFILE").map(|profile| profile.join("AppData").join("Roaming"))
        })?;
        Some(roaming.join("tesseract-rs"))
    } else {
        None
    }
}

/// An environment variable as a path. Empty counts as unset.
pub(crate) fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

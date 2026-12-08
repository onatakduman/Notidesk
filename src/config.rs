//! Build-time constants.

/// Application id: D-Bus name, desktop file, icon and Flatpak id.
pub const APP_ID: &str = "io.github.onatakduman.Notidesk";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_URL: &str = "https://github.com/onatakduman/Notidesk";

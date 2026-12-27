//! The app's own services: its settings and data folder, profiles, backups, what the game reports,
//! global hotkeys, and saving truekeys.ini safely.

pub mod backups;
pub mod data;
#[cfg(not(windows))]
pub mod desktop;
pub mod engine;
pub mod files;
pub mod game;
pub mod hotkeys;
pub mod pending;
pub mod profiles;
pub mod share;

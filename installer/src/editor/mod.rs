//! The bindings editor's logic: truekeys.ini as an editable document, what each key does in each
//! player state, the edits, presets, the keyboard layout and the safe hot-swap plan. No UI here.
//!
//! Ported from ClearW0lf's truekeys editor (GPL-3.0-or-later, used here under GPL-3.0) and updated
//! for the current default truekeys.ini.

pub mod actions;
pub mod doc;
pub mod keys;
pub mod layout;
pub mod labels;
pub mod model;
pub mod ops;
pub mod presets;
pub mod swap;
pub mod vehicle;

/// The default truekeys.ini this build ships (config/truekeys.ini).
pub fn default_ini() -> &'static str {
    crate::payload::INI
}

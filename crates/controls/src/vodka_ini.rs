//! The installer and plug-in must understand each other's VODKA restore comments.
//! Keep everything outside our own line byte-for-byte, including BOM and line endings.

extern crate alloc;
use self::alloc::string::String;

pub const MAX_BINDINGS: usize = 1 << 20;

/// A launcher may create an empty custom profile or use keys from another VODKA
/// version. Reject obvious mismatches without keeping a second list of supported keys.
pub fn flat_profile(text: &str) -> bool {
    text.trim_start_matches('\u{feff}').lines().all(|line| {
        let code = line.split('#').next().unwrap_or("").trim();
        code.is_empty() || code.split_once('=').is_some_and(|(name, value)| {
            let key = name.trim();
            !key.is_empty() && !key.starts_with('[') && (!key.eq_ignore_ascii_case("Enabled") || flag(value).is_some())
        })
    })
}

pub(super) const MARKER: &str = "Enabled = 0  # truekeys; before: ";
pub(super) const UNSET: &str = "not set";
const EMPTY: &str = "empty file";

/// VODKA's on / off words (its parse_flag).
pub fn flag(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

fn enabled(line: &str) -> Option<&str> {
    let (key, value) = line.split('#').next()?.split_once('=')?;
    key.trim().eq_ignore_ascii_case("Enabled").then_some(value.trim())
}

/// The last Enabled wins. Return its byte offset and value, excluding any comment.
fn last_enabled(text: &str) -> Option<(usize, &str)> {
    let mut offset = text.len();
    for line in text.trim_start_matches('\u{feff}').split_inclusive('\n').rev() {
        offset -= line.len();
        if let Some(v) = enabled(line) {
            return Some((offset, v));
        }
    }
    None
}

pub fn mode_on(text: &str) -> bool {
    last_enabled(text).is_none_or(|(_, value)| flag(value) != Some(false))
}

/// An empty file can take priority over a launcher fallback. Mark it so restoring
/// the only line leaves an empty file instead of removing it.
pub fn switch_off_file(text: Option<&str>) -> Option<String> {
    match text {
        Some("") => Some(alloc::format!("{MARKER}{EMPTY}\n")),
        other => switch_off(other.unwrap_or("")),
    }
}

pub fn switch_off(text: &str) -> Option<String> {
    if !mode_on(text) {
        return None;
    }
    let mut out = String::from(text);
    if let Some((offset, _)) = last_enabled(text) {
        out.insert_str(offset, MARKER);
    } else {
        let bom = text.len() - text.trim_start_matches('\u{feff}').len();
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        out.insert_str(bom, &alloc::format!("{MARKER}{UNSET}{eol}"));
    }
    Some(out)
}

pub fn switch_back(text: &str) -> Option<String> {
    if !text.contains(MARKER) {
        return None;
    }
    let body = text.trim_start_matches('\u{feff}');
    let mut out = String::from(&text[..text.len() - body.len()]);
    let mut changed = false;
    for line in body.split_inclusive('\n') {
        match line.strip_prefix(MARKER) {
            Some(s) if matches!(s.trim(), UNSET | EMPTY) => {}
            Some(s) if enabled(s).and_then(flag).is_some() => out.push_str(s),
            // Americas Launcher saves just the prior flag, not the assignment.
            Some(s) if flag(s).is_some() => {
                out.push_str("Enabled = ");
                out.push_str(s);
            }
            _ => {
                out.push_str(line);
                continue;
            }
        }
        changed = true;
    }
    changed.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(text: &str) {
        let off = switch_off(text).unwrap();
        assert_eq!(switch_off(&off), None);
        assert_eq!(switch_back(&off).as_deref(), Some(text));
    }
    #[test]
    fn restore_launcher_values_and_ignore_other_comments() {
        for v in ["1", "0", "yes", "OFF", "true", "no"] {
            let marked = format!("\u{FEFF}Enabled = 0  # truekeys; before: {v}\r\nMoveUp = W\r\n");
            assert_eq!(switch_back(&marked), Some(format!("\u{FEFF}Enabled = {v}\r\nMoveUp = W\r\n")));
        }
        let empty = "Enabled = 0  # truekeys; before: empty file\r\n";
        assert_eq!(switch_back(empty).as_deref(), Some(""));
        let marked = "Enabled = 0  # truekeys; before: not set\r\nMoveUp = Z";
        assert_eq!(switch_back(marked).as_deref(), Some("MoveUp = Z"));
        for untouched in [
            "MoveUp = W  # truekeys; before: not set\n",
            "# formerly Enabled = 0  # truekeys; before: 1\n",
            "Enabled = 1  # truekeys; before: 0\n",
            "Enabled = 0  # truekeys; before: Broken = note\n",
            "Enabled = 0  # truekeys; before: Enabled = bad\n",
            "Enabled = 0  # truekeys; before: Enabled =   # no value\n",
        ] {
            assert_eq!(switch_back(untouched), None, "{untouched:?}");
        }
    }

    #[test]
    fn empty_and_missing_profiles_have_distinct_restore_markers() {
        let empty = switch_off_file(Some("")).unwrap();
        let created = switch_off_file(None).unwrap();
        assert_eq!(empty, "Enabled = 0  # truekeys; before: empty file\n");
        assert_eq!(created, "Enabled = 0  # truekeys; before: not set\n");
        for changed in [empty, created] {
            assert_eq!(switch_off_file(Some(&changed)), None);
            assert_eq!(switch_back(&changed).as_deref(), Some(""));
        }
    }

    #[test]
    fn preserve_mixed_endings_and_final_byte() {
        round("\u{FEFF}Enabled = 1  # user  \r\nMoveUp = W\nMoveDown = S");
        round("MoveUp = Z\r\n  ENABLED = on\t");
        round("\u{FEFF}MoveUp = Z\r\nMoveDown = S");
        round("  \r\n\n");
    }
}

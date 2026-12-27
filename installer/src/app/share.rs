//! Sharing presets. A shared preset is a plain truekeys.ini with two header lines (its name and the
//! truekeys version that made it), so it also works dropped straight into a game folder. Importing
//! one brings it up to this version's defaults the way an update does (`ini::upgrade`): the
//! sharer's own changes stay, defaults that changed since their version come in.

use crate::i18n::tr;
use crate::editor::doc::Doc;
use crate::editor::model::{self, Model, WarnKind};
use crate::{ini, payload};

const NAME_TAG: &str = "# truekeys preset:";
const MADE_TAG: &str = "# made with truekeys ";

/// This app's version, written into exported presets.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A preset's text for sharing: the header, then the bindings (an old header is replaced).
pub fn export_text(name: &str, text: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim();
    format!(
        "{NAME_TAG} {}\n{MADE_TAG}{VERSION}. Import it on the truekeys app's Bindings tab (Preset > Import a preset).\n{}",
        if name.is_empty() { tr("Untitled") } else { name },
        strip_header(text).1
    )
}

/// (name, version) from the header, and the text without it.
fn strip_header(text: &str) -> ((Option<String>, Option<String>), &str) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (mut name, mut made) = (None, None);
    let mut rest = text;
    while let Some(line) = rest.lines().next() {
        let t = line.trim_end();
        if let Some(n) = t.strip_prefix(NAME_TAG) {
            name = Some(n.trim().to_string()).filter(|n| !n.is_empty());
        } else if let Some(v) = t.strip_prefix(MADE_TAG) {
            made = v.split_whitespace().next().map(|v| v.trim_end_matches('.').to_string()).filter(|v| !v.is_empty());
        } else {
            break;
        }
        rest = rest[line.len()..].strip_prefix("\r\n").or_else(|| rest[line.len()..].strip_prefix('\n')).unwrap_or("");
    }
    ((name, made), rest)
}

/// A preset file read for importing, before anything is kept.
#[derive(Clone, Debug)]
pub struct Incoming {
    pub name: String,
    /// The truekeys version that made it (from the header), when it says.
    pub made_with: Option<String>,
    /// Its bindings brought up to this version's defaults (no header).
    pub text: String,
    /// The earlier default it started from, when it wasn't this version's.
    pub from: Option<String>,
    /// What it changes from the default, per section: the keys.
    pub changes: Vec<(String, Vec<String>)>,
    /// Lines truekeys would skip in it.
    pub problems: Vec<String>,
}

impl Incoming {
    pub fn changed_keys(&self) -> usize {
        self.changes.iter().map(|(_, k)| k.len()).sum()
    }
}

/// Reads a shared preset (`stem`: its file name without the extension, used when the header has
/// no name).
pub fn read(stem: &str, raw: &str) -> Result<Incoming, String> {
    let ((name, made_with), body) = strip_header(raw);
    let doc = Doc::parse(body);
    let m = Model::build(&doc);
    if m.native.is_empty() && m.sections.iter().all(|s| s.binds.is_empty()) {
        return Err(tr("This isn't a truekeys.ini: it has no key bindings.").into());
    }
    let (text, from, changes) = match ini::upgrade(body, payload::INI, payload::PREVIOUS_INIS) {
        // An earlier default that binds the same as this one (only its comments differ) counts as
        // this version's.
        ini::Outcome::Upgraded { text, from, kept } => {
            let older = payload::PREVIOUS_INIS.iter().find(|(n, _)| *n == from).is_some_and(|(_, t)| !ini::same_bindings_text(t, payload::INI));
            (text, older.then_some(from), kept)
        }
        // Already this version's defaults: what it changes is what differs from them.
        ini::Outcome::Current => (body.to_string(), None, ini::merge(body, payload::INI, payload::INI).1),
    };
    let problems = model::warnings(&Model::build(&Doc::parse(&text))).into_iter().filter(|w| w.kind == WarnKind::Syntax).map(|w| w.text).collect();
    let stem = stem.trim_end_matches(".truekeys").trim();
    let name = name.unwrap_or_else(|| if stem.is_empty() || stem.eq_ignore_ascii_case("truekeys") { tr("Shared preset").into() } else { stem.to_string() });
    Ok(Incoming { name, made_with, text, from, changes, problems })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_preset_round_trips() {
        let mine = payload::INI.replace("aim_sensitivity = 0.7", "aim_sensitivity = 0.9").replace("\nG = INTERACT_LOCKON_POS INTERACT_POS\n", "\nG = INTERACT_LOCKON_POS\n");
        let shared = export_text("Southpaw\n", &mine);
        assert!(shared.starts_with("# truekeys preset: Southpaw\n# made with truekeys "));
        // exporting again keeps one header
        assert_eq!(export_text("Southpaw", &shared), shared);
        let got = read("whatever", &shared).unwrap();
        assert_eq!(got.name, "Southpaw");
        assert_eq!(got.made_with.as_deref(), Some(VERSION));
        assert_eq!(got.from, None);
        assert_eq!(got.text, mine, "this version's file comes back as it was");
        assert!(got.changes.iter().any(|(s, k)| s == "foot" && k.iter().any(|k| k == "G")), "{:?}", got.changes);
        assert!(got.changes.iter().any(|(s, k)| s == "mouse" && k.iter().any(|k| k == "aim_sensitivity")), "{:?}", got.changes);
        assert!(got.problems.is_empty(), "{:?}", got.problems);
        // A misspelt action is reported.
        let typo = read("x", &mine.replace("\nC = LOOK_BEHIND\n", "\nC = LOOK_BEHIND LOOK_BEHND\n")).unwrap();
        assert!(typo.problems.iter().any(|p| p.contains("unknown action LOOK_BEHND")), "{:?}", typo.problems);
    }

    #[test]
    fn an_older_preset_gets_this_versions_defaults() {
        // The first default ever shipped, with one change of the sharer's, no header.
        let (_, first) = payload::PREVIOUS_INIS[0];
        let theirs = first.replacen("tap_ms = ", "tap_ms = 1", 1);
        let got = read("Old keys", &theirs).unwrap();
        assert_eq!(got.name, "Old keys");
        assert_eq!(got.made_with, None);
        assert!(got.from.is_some());
        assert!(got.text.contains("[melee : -]"), "the new default's sections come in");
        assert!(got.changes.iter().any(|(s, k)| s == "options" && k.iter().any(|k| k == "tap_ms")), "{:?}", got.changes);
    }

    #[test]
    fn not_a_bindings_file() {
        assert!(read("notes", "hello\nworld\n").is_err());
        assert_eq!(read("truekeys", payload::INI).unwrap().name, "Shared preset");
        assert_eq!(read("Driving.truekeys", payload::INI).unwrap().changed_keys(), 0);
    }
}

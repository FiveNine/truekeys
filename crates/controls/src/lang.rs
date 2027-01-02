//! The language of what truekeys itself shows in the game: the key page and its questions, the notes
//! and the pressure meter. `language` under [options] picks it; English unless the file says so.
//!
//! The code has the English texts, and a language is a table from those to its own ([`fr`]). A text
//! a table does not have stays English. Names in truekeys.ini and the actions in the log are never
//! translated. To add a language: its table, and a [`Language`] (config.rs).

use alloc::borrow::Cow;
use alloc::string::String;

pub use crate::config::Language;

mod fr;

impl Language {
    pub const COUNT: usize = 2;

    fn table(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::English => &[],
            Self::French => fr::TEXTS,
        }
    }

    fn find(self, en: &str) -> Option<&'static str> {
        self.table().iter().find(|t| t.0 == en).map(|t| t.1)
    }

    /// `en` in this language.
    pub fn text(self, en: &str) -> Cow<'_, str> {
        if self == Self::English {
            return Cow::Borrowed(en);
        }
        if let Some(t) = self.find(en) {
            return Cow::Borrowed(t);
        }
        if let (Some(n), Some(t)) = (en.strip_prefix("Numpad "), self.find("Numpad {0}")) {
            return Cow::Owned(put(t, &[n]));
        }
        // "On Foot: Movement": everything on one tab.
        if let Some((Some(tab), Some(group))) = en.split_once(": ").map(|(t, g)| (self.find(t), self.find(g))) {
            return Cow::Owned(alloc::format!("{tab}: {group}"));
        }
        // "Combat 2": what didn't fit on a tab.
        if let Some((tab, n)) = en.rsplit_once(' ').filter(|(_, n)| n.bytes().all(|b| b.is_ascii_digit())) {
            if let Some(tab) = self.find(tab) {
                return Cow::Owned(alloc::format!("{tab} {n}"));
            }
        }
        Cow::Borrowed(en)
    }
}

#[cfg(not(test))]
mod current {
    use super::Language;
    use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

    static FRENCH: AtomicBool = AtomicBool::new(false);

    /// The file was read.
    pub fn set(language: Language) {
        FRENCH.store(language == Language::French, Relaxed);
    }
    pub fn current() -> Language {
        if FRENCH.load(Relaxed) { Language::French } else { Language::English }
    }
}
#[cfg(not(test))]
pub use current::{current, set};

// Tests run side by side: each has a language of its own.
#[cfg(test)]
std::thread_local!(static CURRENT: core::cell::Cell<Language> = const { core::cell::Cell::new(Language::English) });
#[cfg(test)]
pub fn current() -> Language {
    CURRENT.get()
}
#[cfg(test)]
pub fn with<T>(language: Language, f: impl FnOnce() -> T) -> T {
    let was = CURRENT.replace(language);
    let out = f();
    CURRENT.set(was);
    out
}

/// `en` in the player's language.
pub fn text(en: &str) -> Cow<'_, str> {
    current().text(en)
}

/// `en` in the player's language, with `args` for its `{0}`, `{1}`, ...
pub fn fill(en: &str, args: &[&str]) -> String {
    put(&text(en), args)
}

/// One pass: what an argument has in it is never looked at.
fn put(words: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = words;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let arg = after.split_once('}').and_then(|(n, after)| Some((args.get(n.parse::<usize>().ok()?)?, after)));
        match arg {
            Some((arg, after)) => {
                out.push_str(arg);
                rest = after;
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymenu;
    use crate::rebind::table::{section_name, ROWS, TABS};
    use alloc::collections::BTreeSet;
    use alloc::string::ToString;
    use alloc::vec::Vec;

    const TRANSLATED: [Language; Language::COUNT - 1] = [Language::French];

    #[test]
    fn names() {
        assert_eq!(Language::named("FR"), Some(Language::French));
        assert_eq!(Language::named("en"), Some(Language::default()));
        assert_eq!(Language::named("xx"), None);
    }

    #[test]
    fn every_text_of_the_page_is_there() {
        let mut all: BTreeSet<&str> = TABS.iter().copied().chain(["Mouse", keymenu::NAME]).chain(keymenu::CHOICES).collect();
        for r in ROWS {
            all.extend([r.group, r.name, r.help]);
        }
        for s in keymenu::SETTINGS {
            all.extend([s.group, s.label, s.help]);
        }
        all.extend(["wheel", "radio", "talk", "menu", "map", "foot"].map(section_name));
        all.remove("");
        for l in TRANSLATED {
            let missing: Vec<_> = all.iter().filter(|t| l.find(t).is_none()).collect();
            assert!(missing.is_empty(), "{l:?}: {missing:#?}");
        }
    }

    /// A text that was changed in the code has to change in the tables too.
    #[test]
    fn no_text_is_left_over_or_twice() {
        let code = [
            include_str!("keymenu/mod.rs"), include_str!("rebind/mod.rs"), include_str!("rebind/table.rs"), include_str!("key_codes.rs"),
            include_str!("meter.rs"), include_str!("toast.rs"), include_str!("vodka.rs"), include_str!("lib.rs"), include_str!("lang.rs"),
        ].concat();
        for l in TRANSLATED {
            let mut seen = BTreeSet::new();
            for (en, words) in l.table() {
                assert!(seen.insert(en), "twice: {en}");
                assert!(code.contains(&alloc::format!("\"{}\"", en.replace('"', "\\\""))), "nowhere: {en}");
                assert!(!words.is_empty() && !words.contains('\0'), "{en}");
                for n in ["{0}", "{1}", "{2}", "{3}"] {
                    assert_eq!(en.contains(n), words.contains(n), "{en}");
                }
            }
        }
    }

    /// Two functions under one title must not read the same.
    #[test]
    fn names_stay_apart() {
        for l in TRANSLATED {
            for (i, a) in ROWS.iter().enumerate() {
                for b in ROWS[..i].iter().filter(|b| (a.tab, a.group) == (b.tab, b.group) && a.name != b.name) {
                    assert_ne!(l.text(a.name), l.text(b.name), "{l:?}");
                }
            }
        }
    }

    #[test]
    fn texts_put_together() {
        let fr = |en| Language::French.text(en).to_string();
        assert_eq!(fr("Vehicles 2"), "Véhicules 2");
        assert_eq!(fr("On Foot: Movement"), "À pied: Déplacement");
        assert_eq!(fr("Numpad 7"), "Pavé num. 7");
        assert_eq!(fr("Numpad +"), "Pavé num. +");
        for same in ["F8", "Z", "É", ";", "not one of ours"] {
            assert_eq!(fr(same), same);
        }
        assert_eq!(Language::English.text("Vehicles 2"), "Vehicles 2");
    }

    #[test]
    fn arguments() {
        assert_eq!(put("{1} a {0} {1}", &["{1}", "b"]), "b a {1} b");
        assert_eq!(put("{9} {x} {", &["a"]), "{9} {x} {");
        assert_eq!(fill("{0} and {1}", &["a", "b"]), "a and b");
        assert_eq!(with(Language::French, || fill("{0} and {1}", &["a", "b"])), "a et b");
        assert_eq!(current(), Language::English);
    }
}

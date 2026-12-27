//! Installer/editor display language only. Game files, canonical action names and physical keys
//! are never localized. On first use or an unknown tag retain the original English UI.
#[macro_use]
mod zh_cn;
#[macro_use]
mod pt_br;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    SimplifiedChinese,
    BrazilianPortuguese,
}
impl Language {
    pub fn from_tag(tag: &str) -> Self {
        if tag.eq_ignore_ascii_case("zh-CN") {
            Self::SimplifiedChinese
        } else if tag.eq_ignore_ascii_case("pt-BR") {
            Self::BrazilianPortuguese
        } else {
            Self::English
        }
    }
    pub fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::SimplifiedChinese => "zh-CN",
            Self::BrazilianPortuguese => "pt-BR",
        }
    }
}

thread_local! {
    static DISPLAY: std::cell::Cell<Language> = const { std::cell::Cell::new(Language::English) };
}

pub fn set(language: Language) { DISPLAY.with(|current| current.set(language)); }
pub fn current() -> Language { DISPLAY.with(|current| current.get()) }
pub fn is_zh() -> bool { current() == Language::SimplifiedChinese }
pub fn tr(en: &str) -> &str {
    match current() {
        Language::English => en,
        Language::SimplifiedChinese => zh_cn::text(en),
        Language::BrazilianPortuguese => pt_br::text(en),
    }
}

/// Pick a compile-time format literal; replacements cannot reorder or corrupt the source data.
/// Pass named arguments explicitly so their names remain available in both templates.
macro_rules! tr_format {
    ($en:tt $(, $($arg:tt)*)?) => {
        match $crate::i18n::current() {
            $crate::i18n::Language::English => format!($en $(, $($arg)*)?),
            $crate::i18n::Language::SimplifiedChinese => format!(zh_format!($en) $(, $($arg)*)?),
            $crate::i18n::Language::BrazilianPortuguese => format!(pt_format!($en) $(, $($arg)*)?),
        }
    };
}

#[cfg(test)]
mod portuguese_tests {
    use super::*;
    use crate::app::engine::Outcome;

    #[test]
    fn portuguese_reports_an_unsafe_edit_and_deferred_save() {
        set(Language::BrazilianPortuguese);
        let blocked = tr("No unused function key is available for a safe swap; neither binding was changed.");
        assert!(blocked.contains("tecla de função") && blocked.contains("mantidas"), "{blocked}");
        let reason = "Access denied <99>";
        let failed = tr_format!("couldn't read truekeys.ini first ({e}); nothing was written", e = reason);
        assert!(failed.contains("truekeys.ini") && failed.contains(reason) && failed.contains("Nenhum dado foi gravado"));
        for n in [1, 2] {
            let outcome = Outcome { label: "Meu perfil".into(), staged: Some(String::new()), native_added: vec!["Enter|FRONTEND_ACCEPT".into(); n], ..Outcome::default() };
            let (saved, ok) = outcome.describe();
            assert!(ok && saved.contains("Meu perfil") && saved.contains("fechar o jogo"), "{saved}");
            assert!(saved.ends_with(if n == 1 { "1 mudança de tecla nativa." } else { "2 mudanças de tecla nativa." }), "{saved}");
        }
        set(Language::English);
        assert_eq!(tr("Language"), "Language");
        assert_eq!(tr_format!("unknown action {name}", name = "JUMP"), "unknown action JUMP");
    }
}

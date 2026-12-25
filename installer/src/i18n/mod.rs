//! Installer/editor display language only. Game files, canonical action names and physical keys
//! are never localized. On first use or an unknown tag retain the original English UI.
#[macro_use]
mod zh_cn;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    SimplifiedChinese,
}
impl Language {
    pub fn from_tag(tag: &str) -> Self {
        if tag.eq_ignore_ascii_case("zh-CN") { Self::SimplifiedChinese } else { Self::English }
    }
    pub fn tag(self) -> &'static str {
        match self { Self::English => "en", Self::SimplifiedChinese => "zh-CN" }
    }
}

thread_local! {
    static DISPLAY: std::cell::Cell<Language> = const { std::cell::Cell::new(Language::English) };
}

pub fn set(language: Language) { DISPLAY.with(|current| current.set(language)); }
pub fn current() -> Language { DISPLAY.with(|current| current.get()) }
pub fn is_zh() -> bool { current() == Language::SimplifiedChinese }
pub fn tr(en: &str) -> &str { if is_zh() { zh_cn::text(en) } else { en } }

/// Pick a compile-time format literal; replacements cannot reorder or corrupt the source data.
/// Pass named arguments explicitly so their names remain available in both templates.
macro_rules! tr_format {
    ($en:tt $(, $($arg:tt)*)?) => {
        if $crate::i18n::is_zh() { format!(zh_format!($en) $(, $($arg)*)?) }
        else { format!($en $(, $($arg)*)?) }
    };
}

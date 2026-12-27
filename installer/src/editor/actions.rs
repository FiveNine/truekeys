//! Every game action the app can offer: the game's action table (data/actions.tsv: index, hash,
//! INPUT_ name, blank when unknown) and installer/src/editor/actions.tsv, which
//! tools/action_catalogue.py builds from it. A label is the game's name in plain words, nothing
//! added; a description is there only when truekeys itself uses the action (its default
//! truekeys.ini or its research), and `control` says whether the game has a control for it.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use super::labels::{prettify_raw, Category};

#[derive(Clone, Debug)]
pub struct ActionInfo {
    /// Index in the game's action table.
    pub index: u16,
    /// As truekeys.ini writes it: the INPUT_ name without INPUT_, or ID_<HEX> for unnamed ones.
    pub name: String,
    pub label: String,
    pub cat: Category,
    /// Where it works ("foot", "vehicle", "menu", "minigame", ..., or "any").
    pub context: String,
    /// What it does (empty when nothing is known).
    pub purpose: String,
    /// The game's table has a name for it.
    pub named: bool,
    /// Whether the console control set has a control for it (from a static export of the game).
    pub control: GameControl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameControl {
    /// A control with a controller button.
    Mapped,
    /// A control with no default button (truekeys can still give it a key).
    Unmapped,
    /// No control in this build: a key bound to it does nothing.
    None,
    Unknown,
}

impl ActionInfo {
    fn zh(&self) -> Option<(&'static str, &'static str)> {
        type Labels = BTreeMap<&'static str, (&'static str, &'static str)>;
        static ZH: OnceLock<Labels> = OnceLock::new();
        ZH.get_or_init(|| include_str!("actions-zh-CN.tsv").lines().skip(1).filter_map(|line| {
            let mut f = line.split('\t'); f.next()?;
            Some((f.next()?, (f.next()?, f.next().unwrap_or(""))))
        }).collect()).get(self.name.as_str()).copied()
    }
    pub fn display_label(&self) -> &str {
        if crate::i18n::is_zh() { self.zh().map_or(&self.label, |t| t.0) } else { crate::i18n::tr(&self.label) }
    }
    pub fn display_purpose(&self) -> &str {
        if crate::i18n::is_zh() { self.zh().map_or(&self.purpose, |t| t.1) } else { crate::i18n::tr(&self.purpose) }
    }
    pub fn display_context(&self) -> &str {
        if !crate::i18n::is_zh() { return crate::i18n::tr(&self.context); }
        match self.context.as_str() {
            "any" => "通用", "wheel" => "轮盘", "vehicle" => "载具", "air" => "飞行器",
            "submarine" => "潜艇", "bicycle" => "自行车", "boat" => "船只", "car" => "汽车",
            "foot" => "步行", "parachute" => "降落伞", "minigame" => "小游戏", "phone" => "手机",
            "menu" => "菜单", "replay" => "回放", "map" => "地图", "script" => "脚本活动", other => other,
        }
    }
}

static TABLE: &str = include_str!("../../../data/actions.tsv");
static LABELS: &str = include_str!("actions.tsv");

fn category(s: &str) -> Category {
    match s {
        "move" => Category::Move,
        "combat" => Category::Combat,
        "vehicle" => Category::Vehicle,
        "camera" => Category::Camera,
        "menu" => Category::Menu,
        "action" | "minigame" => Category::Action,
        _ => Category::Other,
    }
}

/// Every action: the named ones, then the unnamed ones that have a label.
pub fn all() -> &'static [ActionInfo] {
    static ALL: OnceLock<Vec<ActionInfo>> = OnceLock::new();
    ALL.get_or_init(|| {
        // index	name	label	category	context	purpose	source	control
        // By table index: a row written as ID_<hex> still belongs to the action once it has a name.
        let mut labels: BTreeMap<u16, (String, Category, String, String, GameControl)> = BTreeMap::new();
        for line in LABELS.lines().skip(1) {
            let f: Vec<&str> = line.split('\t').collect();
            let Some(index) = f.first().and_then(|i| u16::from_str_radix(i.trim_start_matches("0x"), 16).ok()) else { continue };
            if f.len() >= 6 && !f[1].is_empty() {
                let control = match f.get(7).map(|s| s.trim()) {
                    Some("mapped") => GameControl::Mapped,
                    Some("unmapped") => GameControl::Unmapped,
                    Some("none") => GameControl::None,
                    _ => GameControl::Unknown,
                };
                labels.insert(index, (f[2].to_string(), category(f[3]), f[4].to_string(), f[5].to_string(), control));
            }
        }
        let mut out = Vec::new();
        for line in TABLE.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            let Some(index) = f.first().and_then(|i| u16::from_str_radix(i.trim_start_matches("0x"), 16).ok()) else { continue };
            let named = f.get(2).is_some_and(|n| !n.trim().is_empty());
            let name = if named { f[2].trim().trim_start_matches("INPUT_").to_string() } else { format!("ID_{index:X}") };
            let known = labels.get(&index).cloned();
            if !named && known.is_none() {
                continue;
            }
            let (label, cat, context, purpose, control) = known.unwrap_or_else(|| (prettify_raw(&name), Category::Other, "any".into(), String::new(), GameControl::Unknown));
            out.push(ActionInfo { index, name, label, cat, context, purpose, named, control });
        }
        out
    })
}

/// An action by the name truekeys.ini uses (with or without INPUT_, any case). `ID_<hex>` finds the
/// action at that index, by its name when it has one now.
pub fn find(name: &str) -> Option<&'static ActionInfo> {
    static BY_NAME: OnceLock<BTreeMap<String, usize>> = OnceLock::new();
    static BY_INDEX: OnceLock<BTreeMap<u16, usize>> = OnceLock::new();
    let map = BY_NAME.get_or_init(|| all().iter().enumerate().map(|(i, a)| (a.name.to_ascii_uppercase(), i)).collect());
    let name = name.trim().to_ascii_uppercase();
    let key = name.strip_prefix("INPUT_").unwrap_or(&name);
    if let Some(&i) = map.get(key) {
        return Some(&all()[i]);
    }
    let index = key.strip_prefix("ID_").and_then(|h| u16::from_str_radix(h, 16).ok())?;
    let by_index = BY_INDEX.get_or_init(|| all().iter().enumerate().map(|(i, a)| (a.index, i)).collect());
    by_index.get(&index).map(|&i| &all()[i])
}

/// The readable label of an action word (`ATTACK`, `ID_2A6`), when the catalogue knows it.
pub fn label_of(name: &str) -> Option<&'static str> {
    find(name).map(ActionInfo::display_label)
}

/// Actions matching `query` (label, name or purpose; every word must match), the ones that work
/// in one of `contexts` first.
pub fn search(query: &str, contexts: &[&str]) -> Vec<&'static ActionInfo> {
    // Accept the same names as find(), including INPUT_X and the numerical
    // alias of an action that now has a name. Keep partial label searches.
    let words: Vec<_> = query.split_whitespace().map(|word| {
        (word.to_lowercase(), find(word).map(|a| a.index))
    }).collect();
    let mut hits: Vec<(u8, &ActionInfo)> = all()
        .iter()
        .filter(|a| {
            let (zh, purpose) = a.zh().unwrap_or(("", ""));
            let hay = format!("{} {} {} {} {zh} {purpose}", a.label, a.name, a.purpose, a.context).to_ascii_lowercase();
            let translated = (crate::i18n::current() == crate::i18n::Language::BrazilianPortuguese)
                .then(|| format!("{} {} {}", a.display_label(), a.display_purpose(), a.display_context()).to_lowercase());
            words.iter().all(|(w, index)| *index == Some(a.index) || hay.contains(w.as_str())
                || translated.as_ref().is_some_and(|t| t.contains(w.as_str())))
        })
        .map(|a| {
            let here = contexts.iter().any(|c| a.context.split([',', ' ', '/']).any(|x| x == *c)) || a.context == "any";
            (if here { 0 } else { 1 } + if a.named { 0 } else { 2 } + if a.control == GameControl::None { 4 } else { 0 }, a)
        })
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.display_label().cmp(b.1.display_label())));
    hits.into_iter().map(|(_, a)| a).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bilingual_catalogue_keeps_identity_and_supports_both_search_languages() {
        use crate::i18n::{self, Language};
        let mut seen = std::collections::BTreeSet::new();
        for line in include_str!("actions-zh-CN.tsv").lines().skip(1) {
            let cols: Vec<_> = line.split('\t').collect();
            assert!((3..=4).contains(&cols.len()), "{line}");
            let purpose = cols.get(3).copied().unwrap_or("");
            let index = u16::from_str_radix(cols[0].trim_start_matches("0x"), 16).unwrap();
            let a = find(cols[1]).unwrap();
            assert!(seen.insert(a.index));
            assert_eq!(a.index, index);
            assert!(!cols[2].is_empty());
            assert_eq!(purpose.is_empty(), a.purpose.is_empty());
            assert_eq!(a.zh(), Some((cols[2], purpose)));
        }
        assert_eq!(seen.len(), all().len());
        let jump = find("JUMP").unwrap();
        for (lang, text) in [(Language::SimplifiedChinese, "跳跃"), (Language::English, "Jump")] {
            i18n::set(lang);
            assert_eq!(jump.display_label(), text);
            for query in ["跳跃", "Jump", "JUMP"] {
                assert!(search(query, &["foot"]).iter().any(|a| a.name == "JUMP"));
            }
            assert_eq!(jump.name, "JUMP");
        }
    }

    #[test]
    fn picker_accepts_names_with_input_prefix_and_index_aliases() {
        use crate::i18n::{self, Language};
        let jump = find("JUMP").unwrap();
        let id = format!("ID_{:03X}", jump.index);
        for lang in [Language::English, Language::SimplifiedChinese] {
            i18n::set(lang);
            for query in ["INPUT_JUMP", "input_jump", &id] {
                assert!(search(query, &["foot"]).iter().any(|a| a.index == jump.index), "{query}");
                assert_eq!(find(query).unwrap().name, jump.name);
            }
            assert!(search("input_jump 跳跃", &["foot"]).iter().any(|a| a.index == jump.index));
            assert!(search("ID_FFFF", &["foot"]).is_empty());
        }
        i18n::set(Language::English);
    }

    #[test]
    fn portuguese_is_opt_in_and_preserves_ids_and_english_fallback() {
        use crate::i18n::{self, Language};
        i18n::set(Language::BrazilianPortuguese);
        assert_eq!(i18n::tr("Bindings"), "Controles");
        assert_eq!(i18n::tr("Unknown item"), "Unknown item");
        let jump = find("JUMP").unwrap();
        assert_eq!(jump.display_label(), "Pular");
        assert_eq!(jump.display_context(), "geral");
        let camera = find("CINEMATIC_CAM").unwrap();
        assert!(search("CÂMERA cinematográfica", &["foot"]).iter().any(|a| a.index == camera.index));
        assert!(search("GUINAR aeronave", &["air"]).iter().any(|a| a.name == "VEH_FLY_YAW_LEFT"));
        assert_eq!(jump.display_purpose(), "Pula ou escala.");
        for query in ["Pular", "Jump", "跳跃", "INPUT_JUMP"] {
            assert!(search(query, &["foot"]).iter().any(|a| a.name == "JUMP"));
        }
        assert!(search("VEÍCULO PRÓXIMO", &["foot"]).iter().any(|a| a.name == "ENTER"));
        i18n::set(Language::English);
        assert_eq!(jump.display_label(), "Jump");
        assert_eq!(i18n::tr("Bindings"), "Bindings");
    }

    #[test]
    fn the_table_loads_and_finds_names() {
        assert!(all().len() >= 784);
        assert_eq!(find("INPUT_JUMP").unwrap().name, "JUMP");
        assert_eq!(find("jump").unwrap().index, find("JUMP").unwrap().index);
        assert!(find("NOT_AN_ACTION").is_none());
        assert_eq!(find("ID_132").unwrap().name, "VEH_ARTICULATED_ARM_MOVE_UD");
        // A label is the name in plain words: no invented names.
        assert_eq!(find("PICKUP").unwrap().label, "Pickup");
        let secondary = find("ID_06C").unwrap();
        assert_eq!(secondary.label, "Weapon secondary action");
        assert_eq!(secondary.zh().unwrap().0, "武器次要动作");
        assert_eq!(find("VEH_SUB_ASCEND").unwrap().label, "Submarine ascend");
        assert_eq!(find("VEH_CAR_ACCELERATE").unwrap().label, "Car accelerate");
        assert_eq!(find("LOOK_UP_ONLY").unwrap().label, "Look up");
        assert_eq!(find("ID_34B").unwrap().label, "Unnamed 34B");
        for a in all().iter().filter(|a| a.named) {
            let plain: String = a.label.to_ascii_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
            let last = a.name.split('_').skip(1).filter(|w| *w != "ONLY" && w.len() > 2).last().unwrap_or("").to_ascii_lowercase();
            assert!(last.is_empty() || plain.contains(&last) || matches!(last.as_str(), "alternate" | "prev" | "rup" | "rdown" | "rleft" | "rright" | "cam" | "dpad" | "poi" | "cyclemarkerleft" | "cyclemarkerright" | "toggletime"), "{} -> {}", a.name, a.label);
        }
        // Descriptions only where truekeys uses the action; no default keys in them.
        assert!(all().iter().all(|a| !a.purpose.contains("LShift") && !a.purpose.contains("native F")), "a description names a default key");
        assert_eq!(find("SELECT_WEAPON_SHOTGUN").unwrap().control, GameControl::None);
        assert_eq!(find("JUMP").unwrap().control, GameControl::Mapped);
        let s = search("accelerate", &["vehicle"]);
        assert!(s.iter().any(|a| a.name == "VEH_ACCELERATE"), "{:?}", s.iter().map(|a| &a.name).collect::<Vec<_>>());
    }
}

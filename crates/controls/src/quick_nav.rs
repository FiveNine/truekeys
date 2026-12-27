//! The nearby location selector opened by holding the radar key.
use crate::config::{Config, Target, WeaponOp, What, WHEEL_DOWN, WHEEL_UP};

// POI_CYCLE_NEXT, POI_CYCLE_PREV, NEXT_CAMERA, PING_SP, REGULAR_RADAR
const CARD: [usize; 5] = [0x356, 0x357, 0x001, 0x03f, 0x086];
// Before the first card: both POI actions, NEXT_CAMERA and MAINTAIN_RADAR_MODE.
const LIST: [usize; 4] = [0x356, 0x357, 0x001, 0x083];
// SHOW_SWITCH_CHARACTER, ATTACK, AIM, PHONE, INTERACT_LOCKON
const PLAY: [usize; 5] = [0x02a, 0x033, 0x034, 0x038, 0x210];

pub fn watches(id: usize) -> bool {
    CARD.contains(&id) || LIST.contains(&id) || PLAY.contains(&id)
}

/// Tracking starts before next_frame. Its first sample is available at
/// the next step (age zero). Ignore reads left by an earlier radar hold.
pub fn lookback(frames: &mut u8, held: bool) -> Option<u32> {
    if !held {
        *frames = 0;
        return None;
    }
    let age = frames.checked_sub(1);
    *frames = frames.saturating_add(1);
    age.map(u32::from)
}

pub fn held(cfg: &Config, keys: &[u16], aliases: &[u16]) -> bool {
    if keys.is_empty() && aliases.is_empty() {
        return false;
    }
    cfg.keybind.iter().find(|(name, _)| name == "SELECT_RADAR_MODE")
        .is_some_and(|(_, c)| keys.contains(c) || aliases.contains(c))
}

/// The list reads both location controls before a location is selected.
/// Its card adds the ping and radar controls. Opening and closing can poll
/// all five actions at once, along with normal gameplay controls.
pub fn active(read: impl Fn(usize, u32) -> bool) -> bool {
    CARD.into_iter().all(|id| read(id, 5)) && !PLAY.into_iter().any(|id| read(id, 5))
}

pub fn list(read: impl Fn(usize, u32) -> bool) -> bool {
    LIST.into_iter().all(|id| read(id, 5)) && !PLAY.into_iter().any(|id| read(id, 5))
}

const LOCATION: [&str; 2] = ["POI_CYCLE_PREV", "POI_CYCLE_NEXT"];

pub fn standard_wheel(cfg: &Config, chain: &[usize]) -> bool {
    LOCATION.iter().all(|a| cfg.keybind.iter().any(|(n, _)| n == a)) && weapon_wheel(cfg, chain)
}

fn weapon_wheel(cfg: &Config, chain: &[usize]) -> bool {
    [(WHEEL_UP, WeaponOp::Prev), (WHEEL_DOWN, WeaponOp::Next)].into_iter().all(|(code, op)| {
        matches!(cfg.lookup(chain, code), Some([Target {
            what: What::Weapon(actual), short: false, hold: false, toggle: false, tap: false, ..
        }]) if *actual == op)
    })
}

/// A deliberate move from the native buttons to the wheel, never an extra binding.
/// Accept only a dedicated pair of ordinary location actions. No other keys in this
/// optional section may replace gameplay controls when a card appears.
pub fn moved_to_wheel(cfg: &Config, chain: &[usize]) -> bool {
    let Some(layer) = cfg.sections.iter().find(|s| s.name == "quick_nav") else { return false };
    if layer.binds.len() != 2 || !weapon_wheel(cfg, chain)
        || cfg.keybind.iter().any(|(name, _)| LOCATION.contains(&name.trim_end_matches(['-', '+'])))
    {
        return false;
    }
    let action = |wheel| {
        let (_, targets) = layer.binds.iter().find(|(key, _)| *key == wheel)?;
        match targets.as_slice() {
            [Target { what: What::Action(_, Some(id), 1.0), tap: false, short: false, hold: false, toggle: false, .. }] => Some(*id),
            _ => None,
        }
    };
    matches!((action(WHEEL_UP), action(WHEEL_DOWN)), (Some(0x357), Some(0x356)) | (Some(0x356), Some(0x357)))
        && !cfg.sections.iter().filter(|s| s.name != "quick_nav").any(|s| s.binds.iter().any(|(_, targets)| {
            targets.iter().any(|t| matches!(t.what, What::Action(_, Some(0x356 | 0x357), _)))
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::key_code;

    #[test]
    fn a_new_radar_hold_needs_fresh_location_reads() {
        let mut frames = 0;
        assert_eq!(lookback(&mut frames, true), None);
        assert_eq!(lookback(&mut frames, true), Some(0));
        assert_eq!(lookback(&mut frames, true), Some(1));
        assert_eq!(lookback(&mut frames, false), None);
        assert_eq!(lookback(&mut frames, true), None);
        assert_eq!(lookback(&mut frames, true), Some(0));
    }

    #[test]
    fn the_open_list_can_select_its_first_card_without_a_ping() {
        assert!(list(|id, age| age == 5 && watches(id) && LIST.contains(&id)));
        assert!(!active(|id, _| LIST.contains(&id)));
        for missing in LIST {
            assert!(!list(|id, _| id != missing && LIST.contains(&id)));
        }
        for gameplay in PLAY {
            assert!(!list(|id, _| id == gameplay || LIST.contains(&id)));
        }
    }

    #[test]
    fn wait_for_the_location_card_and_reject_bulk_reads() {
        assert!(active(|id, _| CARD.contains(&id)));
        for missing in CARD {
            assert!(!active(|id, _| id != missing && CARD.contains(&id)));
        }
        for action in PLAY {
            assert!(!active(|id, _| id == action || CARD.contains(&id)));
        }
        assert!(!active(|id, _| watches(id)));
    }

    #[test]
    fn follow_the_radar_key_and_keep_wheel_edits() {
        let text = include_str!("../../../config/truekeys.ini");
        let cfg = Config::parse(&text.replace("Z = SELECT_RADAR_MODE", "U = SELECT_RADAR_MODE")).0;
        assert!(held(&cfg, &[key_code("U").unwrap()], &[]));
        assert!(held(&cfg, &[], &[key_code("U").unwrap()]));
        assert!(!held(&cfg, &[key_code("Z").unwrap()], &[]));
        assert!(standard_wheel(&cfg, &cfg.chain("foot", false)));
        assert!(!standard_wheel(&cfg, &cfg.chain("foot", true)));
        for action in ["POI_CYCLE_NEXT", "POI_CYCLE_PREV"] {
            let cfg = Config::parse(&text.replace(action, "")).0;
            assert!(!standard_wheel(&cfg, &cfg.chain("foot", false)));
        }
        for replacement in ["", "key:J", "weapon:prev", "weapon:next key:J"] {
            let edit = text.replace("WheelDown = weapon:next", &alloc::format!("WheelDown = {replacement}"));
            let cfg = Config::parse(&edit).0;
            assert!(!standard_wheel(&cfg, &cfg.chain("foot", false)));
        }
    }

    #[test]
    fn only_an_explicit_move_can_replace_weapon_notches() {
        let text = include_str!("../../../config/truekeys.ini");
        let pair = "\n[quick_nav : -]\nWheelUp = POI_CYCLE_PREV\nWheelDown = POI_CYCLE_NEXT\n";
        let moved = text.replacen(" POI_CYCLE_NEXT", "", 1).replacen(" POI_CYCLE_PREV", "", 1);
        let routes = |body: &str| {
            let mut cfg = Config::parse(body).0;
            cfg.resolve(|n| match n {
                "POI_CYCLE_PREV" => Some(0x357),
                "POI_CYCLE_NEXT" => Some(0x356),
                _ => None,
            });
            moved_to_wheel(&cfg, &cfg.chain("foot", false))
        };
        assert!(routes(&alloc::format!("{moved}{pair}")));
        assert!(!routes(&alloc::format!("{text}{pair}")));
        for extra in ["F6 = ATTACK", "[native]\nF7 = ID_356", "[native]\nF7 = ID_356-", "[foot]\nF8 = POI_CYCLE_PREV"] {
            assert!(!routes(&alloc::format!("{moved}{pair}{extra}")), "{extra}");
        }
        for target in ["", "POI_CYCLE_PREV", "tap:POI_CYCLE_NEXT", "POI_CYCLE_NEXT key:J"] {
            let incomplete = pair.replace("POI_CYCLE_NEXT", target);
            assert!(!routes(&alloc::format!("{moved}{incomplete}")), "{target}");
        }
    }
}

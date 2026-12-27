//! Readable names: categories, and the "one control = every action that belongs to it" table.
//!
//! A control claims raw action words (as written in [native]); every word it claims moves with it.
//! Words no control claims form a control per line ("the rest of this line"), so nothing is ever
//! hidden or lost.
//!
//! Ported from ClearW0lf's truekeys editor (GPL-3.0-or-later, used here under GPL-3.0), updated for
//! the current default truekeys.ini.

/// What a binding is for; it picks the keycap's colour.
use crate::i18n::tr;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Move,
    Action,
    Combat,
    Vehicle,
    Camera,
    Menu,
    Other,
}

impl Category {
    pub const ALL: [Category; 7] = [Category::Move, Category::Action, Category::Combat, Category::Vehicle, Category::Camera, Category::Menu, Category::Other];

    pub fn name(self) -> &'static str {
        match self {
            Category::Move => tr("Movement"),
            Category::Action => tr("Actions"),
            Category::Combat => tr("Combat"),
            Category::Vehicle => tr("Vehicle"),
            Category::Camera => tr("Camera and HUD"),
            Category::Menu => tr("Menus and UI"),
            Category::Other => tr("Other"),
        }
    }

    /// The colour on the dark theme, as RGB.
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Category::Move => [0x5a, 0xa2, 0xf0],
            Category::Action => [0xf0, 0xa8, 0x40],
            Category::Combat => [0xf0, 0x6a, 0x62],
            Category::Vehicle => [0x4c, 0xc2, 0x87],
            Category::Camera => [0x3f, 0xc3, 0xd1],
            Category::Menu => [0xa5, 0x85, 0xf5],
            Category::Other => [0x7d, 0x9c, 0xff],
        }
    }
}

/// A named control: the [native] actions that make one function. Its name is the game's name of its
/// first action (see [`ControlDef::label`]), so the app never shows a name the game doesn't have.
#[derive(Debug)]
pub struct ControlDef {
    pub id: &'static str,
    pub cat: Category,
    pub words: &'static [&'static str],
    /// The state that must have a key for it (else a warning).
    pub required: Option<&'static str>,
}

const fn c(id: &'static str, cat: Category, words: &'static [&'static str], required: Option<&'static str>) -> ControlDef {
    ControlDef { id, cat, words, required }
}

impl ControlDef {
    /// The catalogue's label of its first action.
    pub fn label(&self) -> String {
        prettify(self.words[0])
    }

    /// Enter and exit share an editable control, but the active action decides the label.
    pub(super) fn label_for(&self, action: &str) -> String {
        if action == "VEH_EXIT" { prettify(action) } else { self.label() }
    }
}

use Category::*;

const FOOT_ATTACK: &[&str] = &[
    "ATTACK", "DRAW_WEAPON", "MELEE_ATTACK", "MELEE_ATTACK_HOLD_ON", "MELEE_ATTACK_LIGHT", "MELEE_ATTACK_HEAVY",
    "MELEE_ATTACK_COMBO", "MELEE_GRAPPLE_ATTACK", "MELEE_GRAPPLE_ATTACK_HOLD_ON", "MELEE_GRAPPLE_ATTACK_LIGHT",
    "MELEE_GRAPPLE_ATTACK_HEAVY",
];
const VEHICLE_ATTACK: &[&str] = &[
    "VEH_ATTACK", "VEH_CAR_ATTACK", "VEH_PASSENGER_ATTACK", "VEH_FLY_ATTACK", "VEH_PLANE_ATTACK",
    "VEH_BOAT_ATTACK", "VEH_ARTICULATED_ARM_ATTACHMENT",
];
const FOOT_AIM: &[&str] = &["AIM", "INTERACT_LOCKON", "MELEE_STRAFE"];
const VEHICLE_AIM: &[&str] = &["VEH_AIM", "VEH_CAR_AIM", "VEH_PASSENGER_AIM", "VEH_BOAT_AIM", "VEH_PLANE_AIM"];

pub static CONTROLS: &[ControlDef] = &[
    // on foot
    c("jump", Move, &["JUMP"], Some("foot")),
    c("crouch", Move, &["DUCK", "DIVE"], None),
    c("rest", Action, &["DYNAMIC_REST_SCENARIO"], None),
    // They share a default key, but each page can reset only its own sprint.
    c("sprint", Move, &["SPRINT"], None),
    c("pushbike_sprint", Move, &["VEH_PUSHBIKE_SPRINT_ALT"], None),
    c("enter_exit", Vehicle, &["ENTER", "QUICK_SWAP_WEAPON", "PARACHUTE_DETACH", "VEH_EXIT"], Some("foot")),
    c("interact", Action, &["CONTEXT", "CONTEXT_Y", "LOOT", "TALK", "INTERACT_LOCKON_Y", "DYNAMIC_SCENARIO"], Some("foot")),
    c("pickup", Action, &["PICKUP"], None),
    c("cover", Action, &["COVER"], None),
    c("reload", Combat, &["RELOAD", "MELEE_FIRE", "MELEE_FIRE_HOLD_ON", "MELEE_GRAPPLE", "MELEE_GRAPPLE_HOLD_ON", "MELEE_GRAPPLE_AUTO_GRAB"], None),
    c("grapple_release", Combat, &["MELEE_GRAPPLE_RELEASE"], None),
    c("wheel", Combat, &["OPEN_WHEEL_MENU", "ID_34B"], None),
    c("throw", Combat, &["QUICK_THROW", "QUICK_THROW_AIM"], None),
    c("detonate", Combat, &["DETONATE"], None),
    c("ping", Camera, &["PING"], None),
    c("phone", Menu, &["PHONE"], None),
    c("radar", Camera, &["SELECT_RADAR_MODE", "MAINTAIN_RADAR_MODE", "REVEAL_HUD"], None),
    c("look_behind", Camera, &["LOOK_BEHIND"], None),
    c("map", Menu, &["MAP"], Some("foot")),
    c("switch_character", Action, &["SWITCH_CHARACTER"], None),
    c("attack", Combat, FOOT_ATTACK, Some("foot")),
    c("vehicle_attack", Combat, VEHICLE_ATTACK, None),
    c("aim", Combat, FOOT_AIM, Some("foot")),
    c("vehicle_aim", Combat, VEHICLE_AIM, None),
    c("focus", Combat, &["SPECIAL_ABILITY"], None),
    c("aim_sight", Combat, &["ACCURATE_AIM"], None),
    c("camera_view", Camera, &["NEXT_CAMERA"], None),
    c("shoulder", Combat, &["SWITCH_SHOULDER"], None),
    c("zoom_in", Combat, &["SNIPER_ZOOM_IN_SECONDARY"], None),
    c("zoom_out", Combat, &["SNIPER_ZOOM_OUT_SECONDARY"], None),
    // vehicles
    c("horn", Vehicle, &["VEH_HORN"], None),
    c("headlights", Vehicle, &["VEH_HEADLIGHT_NEXT", "VEH_SHUFFLE", "VEH_PUSHBIKE_BELL"], None),
    c("veh_duck", Vehicle, &["VEH_DUCK"], None),
    c("handbrake", Vehicle, &["VEH_HANDBRAKE", "VEH_HANDBRAKE_ALT", "VEH_PUSHBIKE_JUMP"], None),
    c("boost", Vehicle, &["VEH_CAR_BOOST"], None),
    c("boat_accel", Vehicle, &["VEH_BOAT_ACCELERATE", "VEH_OAR_DRIVEN_BOAT_ACCELERATE"], None),
    c("throttle_up", Vehicle, &["VEH_FLY_THROTTLE_UP", "VEH_PLANE_THROTTLE_UP"], None),
    c("throttle_down", Vehicle, &["VEH_FLY_THROTTLE_DOWN", "VEH_PLANE_THROTTLE_DOWN"], None),
    c("brake", Vehicle, &["VEH_BRAKE", "VEH_CAR_BRAKE", "VEH_BOAT_BRAKE", "VEH_PUSHBIKE_FRONT_BRAKE"], None),
    c("rear_brake", Vehicle, &["VEH_PUSHBIKE_REAR_BRAKE"], None),
    c("yaw_left", Vehicle, &["VEH_FLY_YAW_LEFT", "VEH_PLANE_YAW_LEFT"], None),
    c("yaw_right", Vehicle, &["VEH_FLY_YAW_RIGHT", "VEH_PLANE_YAW_RIGHT"], None),
    c("vertical_flight", Vehicle, &["VEH_FLY_VERTICAL_FLIGHT_MODE"], None),
    c("target_left", Vehicle, &["VEH_FLY_SELECT_TARGET_LEFT"], None),
    c("target_right", Vehicle, &["VEH_FLY_SELECT_TARGET_RIGHT"], None),
    c("veh_melee", Vehicle, &["VEHICLE_MELEE", "VEH_RELOAD"], None),
    c("lock_on_veh", Vehicle, &["INTERACT_LOCKON_VEH"], None),
    // menus
    c("pause", Menu, &["FRONTEND_PAUSE"], Some("menu")),
    c("accept", Menu, &["FRONTEND_ACCEPT", "GAME_MENU_ACCEPT", "FRONTEND_RDOWN", "SKIP_CUTSCENE"], Some("menu")),
    c("back", Menu, &["FRONTEND_CANCEL", "GAME_MENU_CANCEL", "FRONTEND_RRIGHT"], Some("menu")),
    c("tab_left", Menu, &["FRONTEND_LB", "GAME_MENU_TAB_LEFT"], None),
    c("tab_right", Menu, &["FRONTEND_RB", "GAME_MENU_TAB_RIGHT"], None),
    c("menu_option", Menu, &["FRONTEND_X", "FRONTEND_RLEFT", "GAME_MENU_OPTION"], None),
    c("menu_delete", Menu, &["FRONTEND_DELETE"], None),
    c("menu_up", Menu, &["GAME_MENU_STICK_UP", "FRONTEND_NAV_UP"], None),
    c("menu_down", Menu, &["GAME_MENU_STICK_DOWN", "FRONTEND_NAV_DOWN"], None),
    c("menu_left", Menu, &["GAME_MENU_STICK_LEFT", "FRONTEND_NAV_LEFT", "SHOP_MENU_STICK_LEFT", "SHOP_MENU_LEFT"], None),
    c("menu_right", Menu, &["GAME_MENU_STICK_RIGHT", "FRONTEND_NAV_RIGHT", "SHOP_MENU_STICK_RIGHT", "SHOP_MENU_RIGHT"], None),
];

/// The control that claims an action word (upper case, no INPUT_).
pub fn control_of_word(word: &str) -> Option<&'static ControlDef> {
    CONTROLS.iter().find(|c| c.words.iter().any(|w| w.eq_ignore_ascii_case(word)))
}

pub fn control_by_id(id: &str) -> Option<&'static ControlDef> {
    CONTROLS.iter().find(|c| c.id == id)
}

/// The readable name and category of a `@GROUP` used in a section.
pub fn group_label(word: &str) -> Option<(&'static str, Category)> {
    Some(match word.to_ascii_uppercase().as_str() {
        "@LS_UP" => (tr("Move forward"), Move),
        "@LS_DOWN" => (tr("Move backward"), Move),
        "@LS_LEFT" => (tr("Move left"), Move),
        "@LS_RIGHT" => (tr("Move right"), Move),
        "@STEER_LEFT" => (tr("Steer left"), Vehicle),
        "@STEER_RIGHT" => (tr("Steer right"), Vehicle),
        "@PITCH_DOWN" => (tr("Aircraft pitch down"), Vehicle),
        "@PITCH_UP" => (tr("Aircraft pitch up"), Vehicle),
        "@ROLL_LEFT" => (tr("Aircraft roll left"), Vehicle),
        "@ROLL_RIGHT" => (tr("Aircraft roll right"), Vehicle),
        "@LEAN_FORWARD" => (tr("Lean forward"), Vehicle),
        "@LEAN_BACK" => (tr("Lean back"), Vehicle),
        "@ACCEPT" => (tr("Accept"), Menu),
        "@BACK" => (tr("Back"), Menu),
        _ => return None,
    })
}

/// "VEH_PUSHBIKE_FRONT_BRAKE" -> "Pushbike front brake".
pub fn prettify(word: &str) -> String {
    let bare = word.trim_start_matches("INPUT_");
    let bare = bare.split('*').next().unwrap_or(bare);
    if let Some(l) = super::actions::label_of(bare) {
        return l.to_string();
    }
    prettify_raw(word)
}

/// [`prettify`] from the name alone (no catalogue).
pub fn prettify_raw(word: &str) -> String {
    let w = word.strip_prefix("INPUT_").unwrap_or(word);
    let w = w.split('*').next().unwrap_or(w);
    let mut w = w;
    for p in ["VEH_", "FRONTEND_", "GAME_MENU_", "MAP_MENU_", "HUD_QUICK_SELECT_", "RADIAL_MENU_", "MINIGAME_"] {
        if let Some(r) = w.strip_prefix(p) {
            w = r;
            break;
        }
    }
    if let Some(hex) = w.strip_prefix("ID_").filter(|h| !h.is_empty() && h.bytes().all(|c| c.is_ascii_hexdigit())) {
        return tr_format!("Unnamed action {}", hex.to_ascii_uppercase());
    }
    let s = w.to_ascii_lowercase().replace('_', " ");
    let s = s.trim();
    let mut ch = s.chars();
    match ch.next() {
        Some(f) => f.to_uppercase().chain(ch).collect(),
        None => word.to_string(),
    }
}

/// A native line can mix actions from different pages. Keep each vehicle
/// attack and aim group together, including its boat and aircraft variants.
/// Enter and exit keep one label group but have separate page resets.
pub(super) fn native_class(action: &str, block: &'static str) -> &'static str {
    if FOOT_AIM.contains(&action) || FOOT_ATTACK.contains(&action) || matches!(action, "ENTER" | "QUICK_SWAP_WEAPON") {
        "foot"
    } else if VEHICLE_AIM.contains(&action) || VEHICLE_ATTACK.contains(&action) {
        "vehicle"
    } else {
        class_of_word(action).unwrap_or(block)
    }
}

/// Which kind of state an action belongs to, by its name. None: decided by the [native] block it
/// sits in. Kinds: boat, air, bicycle, vehicle, parachute, lockpick, wheel, menu.
pub fn class_of_word(word: &str) -> Option<&'static str> {
    let w = word.to_ascii_uppercase();
    let w = w.split('*').next().unwrap_or("");
    let any = |ps: &[&str]| ps.iter().any(|p| w.starts_with(p));
    if any(&["VEH_BOAT_", "VEH_OAR_"]) {
        Some("boat")
    } else if any(&["VEH_FLY_", "VEH_PLANE_"]) {
        Some("air")
    } else if any(&["VEH_PUSHBIKE_"]) {
        Some("bicycle")
    } else if any(&["VEH_", "VEHICLE_", "INTERACT_LOCKON_VEH"]) {
        Some("vehicle")
    } else if any(&["PARACHUTE_"]) {
        Some("parachute")
    } else if any(&["LOCKPICK_", "MINIGAME_", "SCRIPT_", "ROBBERY_", "RACE_"]) {
        Some("lockpick")
    } else if any(&["RADIAL_MENU", "HUD_QUICK_SELECT"]) {
        Some("wheel")
    } else if any(&[
        "FRONTEND_", "GAME_MENU_", "MAP_MENU_", "SHOP_", "FEED_", "PHONE_NOTIFICATION", "HUD_CARD", "HUD_STATS", "POI_", "DOCUMENT_", "PROMPT_",
    ]) {
        Some("menu")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_well() {
        // From the name alone, and through the action catalogue.
        assert_eq!(prettify_raw("VEH_PUSHBIKE_FRONT_BRAKE"), "Pushbike front brake");
        assert_eq!(prettify_raw("ID_2a6"), "Unnamed action 2A6");
        assert_eq!(prettify_raw("INPUT_MOVE_UD*-1"), "Move ud");
        assert_eq!(prettify("VEH_PUSHBIKE_FRONT_BRAKE"), "Pushbike front brake");
        assert_eq!(prettify("INPUT_MOVE_UD*-1"), "Move up / down");
        assert_eq!(prettify("ID_2A6"), "Unnamed 2A6");
        assert_eq!(class_of_word("VEH_FLY_YAW_LEFT"), Some("air"));
        assert_eq!(class_of_word("JUMP"), None);
        assert_eq!(control_of_word("dive").map(|c| c.id), Some("crouch"));
        // a word belongs to one control only
        for c in CONTROLS {
            for w in c.words {
                assert_eq!(control_of_word(w).map(|x| x.id), Some(c.id), "{w}");
            }
        }
    }
}

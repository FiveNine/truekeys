//! The key page's functions, in the order it shows them: what each is called, when it counts, and
//! which bindings of truekeys.ini make it up. No key is named here: a function's own key is the one
//! those bindings have in the stock file.

/// When a function counts. Two functions that share one of these can't be on one key, unless the
/// stock file has them on one key itself (the game tells those apart).
pub const FOOT: u16 = 1;
pub const AIM: u16 = 1 << 1;
pub const SWIM: u16 = 1 << 2;
pub const PARA: u16 = 1 << 3;
pub const CAR: u16 = 1 << 4;
pub const BIKE: u16 = 1 << 5;
pub const AIR: u16 = 1 << 6;
pub const WHEEL: u16 = 1 << 7;
pub const RADIO: u16 = 1 << 8;
pub const TALK: u16 = 1 << 9;
pub const MENU: u16 = 1 << 10;
pub const MAP: u16 = 1 << 11;
pub const MINI: u16 = 1 << 12;
const WALK: u16 = FOOT | AIM;
const VEH: u16 = CAR | BIKE;
const GAME: u16 = WALK | SWIM | PARA | VEH | AIR;
const DRIVE: u16 = VEH | WHEEL | RADIO | TALK;
const MENUS: u16 = MENU | MAP;

pub const TABS: [&str; 6] = ["On Foot", "Combat", "Vehicles", "Aircraft", "Menus", "Minigames"];

pub struct Row {
    pub tab: u8,
    /// The title above it (rows of one group follow each other).
    pub group: &'static str,
    pub name: &'static str,
    pub help: &'static str,
    pub when: u16,
    /// Its actions in [native].
    pub native: &'static str,
    /// Its lines in other sections, `section=mark`: the line that has the word `mark` (its `tap:`
    /// and the like left out). `!mark`: such a line, taken out when the function moves (another line
    /// hides it in the stock file). `^mark`: the line's first word. `>ACTION`: the line that presses ACTION's own key. `~`: the line
    /// that only stands in front of another section's (on the function's key, pressing that key).
    pub lines: &'static str,
    /// The [options] setting that names its key too.
    pub option: &'static str,
}

const fn row(tab: u8, group: &'static str, name: &'static str, when: u16, native: &'static str, lines: &'static str, help: &'static str) -> Row {
    Row { tab, group, name, help, when, native, lines, option: "" }
}
const fn with_option(mut r: Row, option: &'static str) -> Row {
    r.option = option;
    r
}

pub const ROWS: &[Row] = &[
    // --- On foot
    row(0, "Movement", "Move Forward", WALK | SWIM | PARA | WHEEL | MINI, "", "foot=@LS_UP aim=@LS_UP pool_ball=MINIGAME_POOL_REPOSITION_CUE_BALL_UD*-1", "Walk forward. Minigames that move something use it too."),
    row(0, "Movement", "Move Back", WALK | SWIM | PARA | WHEEL | MINI, "", "foot=@LS_DOWN aim=@LS_DOWN pool_ball=MINIGAME_POOL_REPOSITION_CUE_BALL_UD", "Walk back."),
    row(0, "Movement", "Move Left", WALK | SWIM | PARA | WHEEL | MINI, "", "foot=@LS_LEFT aim=@LS_LEFT pool_ball=MINIGAME_POOL_REPOSITION_CUE_BALL_LR*-1", "Walk left."),
    row(0, "Movement", "Move Right", WALK | SWIM | PARA | WHEEL | MINI, "", "foot=@LS_RIGHT aim=@LS_RIGHT pool_ball=MINIGAME_POOL_REPOSITION_CUE_BALL_LR", "Walk right."),
    row(0, "Movement", "Sprint", WALK | SWIM, "SPRINT", "", "Hold to jog, tap to run."),
    row(0, "Movement", "Jump / Climb", WALK, "JUMP COVER_TRANSITION", "", "Jump, climb and vault."),
    row(0, "Movement", "Crouch", WALK, "DUCK LADDER_SLIDE", "", "Crouch, and slide down ladders."),
    row(0, "Movement", "Take Cover", WALK, "COVER COVER_AIM", "", "Get behind cover and leave it."),
    row(0, "Movement", "Swim Up", SWIM, "DIVE_ASCEND", "", "Go back up under water."),
    row(0, "Movement", "Dive", SWIM, "DIVE", "", "Dive, and swim down under water."),
    row(0, "Movement", "Rest", WALK, "DYNAMIC_REST_SCENARIO", "", "Sit, lean or rest where the game offers it."),
    row(0, "Actions", "Interact / Pick Up", WALK | MINI, "", "foot=key:F22 common=!key:F22", "Use, talk, loot and pick up. Tap to loot or interact before picking up a weapon, hold to carry."),
    row(0, "Actions", "Enter Vehicle / Swap Weapon", WALK | SWIM, "ENTER QUICK_SWAP_WEAPON", "", "Get in a vehicle, or swap your weapon with one on the ground."),
    row(0, "Actions", "Positive Answer", WALK | VEH | TALK | MINI, "", "foot=INTERACT_LOCKON_POS common=INTERACT_LOCKON_POS vehicle=INTERACT_LOCKON_POS passenger=INTERACT_LOCKON_POS talk=~", "Greet people and say yes, on foot and in vehicles."),
    row(0, "Actions", "Negative Answer", WALK | VEH | TALK | MINI, "", "foot=INTERACT_LOCKON_NEG common=INTERACT_LOCKON_NEG vehicle=INTERACT_LOCKON_NEG", "Taunt people and say no, on foot and in vehicles."),
    row(0, "Actions", "Gestures / Conceal Weapon", WALK, "OPEN_EMOTE_WHEEL CONCEAL_WEAPON SURRENDER SPECIAL_ABILITY_ACTION WEAPON_SUB_ACTION INTERACT_LOCKON_TARGET_INFO INTERACT_LOCKON_STUDY_BINOCULARS INTERACT_MIDDLE_FINGER SPORTS_ALTERNATE_ATTACK PROMPT_PAGE_NEXT", "", "Gestures, hands up, and hiding the weapon you hold."),
    row(0, "Actions", "Use Item / Photo Mode", WALK, "OPEN_PHOTO_MODE SHOW_SWITCH_CHARACTER TAG_TARGET SWITCH_FIRING_MODE WEAPON_SPECIAL_TWO QUICK_USE_ITEM SPORTS_DETAIL_SIGHT_ALT_POS SCRIPT_PAD_RIGHT OPEN_POCKET_MENU ID_2D3 ACTIVITY_SHOW_SCOREBOARD", "", "Photo mode, the item in hand, and a weapon's firing mode."),
    row(0, "Actions", "Radio Near You / Swap Hands", WALK, "ITEM_HAND_SWAP CONTEXT_SECONDARY PLAYER_MENU QUICK_USE_ITEM_ALT SPORTS_DETAIL_SIGHT_ALT_NEG SCRIPT_PAD_LEFT ID_2D2 WEAPON_SPECIAL_THREE WEAPON_HOMING_NEW_TARGET SCOPED_DETONATE ON_FOOT_NEXT_RADIO ON_FOOT_RADIO_ON_OFF", "foot=layer:radio", "Hold next to a radio for its menu, and use the mouse wheel in it."),
    row(0, "General", "Phone", GAME, "PHONE", "", "Tap to take out the phone, hold for messages."),
    row(0, "General", "Map", GAME, "MAP MULTIPLAYER_INFO PLAYER_TASKLOG REGULAR_RADAR ID_2AF SCRIPT_SELECT MINIGAME_ARCADE_PAUSE RACE_RESPAWN VEHICLE_RESET", "", "Open the map."),
    row(0, "General", "Radar", GAME, "SELECT_RADAR_MODE MAINTAIN_RADAR_MODE REVEAL_HUD", "", "Tap to change the radar, hold for places nearby."),
    row(0, "General", "Ping", GAME, "PING", "", "Mark what you look at."),
    row(0, "General", "Camera View", GAME, "", "common=key:F20", "Change how far the camera is, on foot and in vehicles."),
    row(0, "General", "Look Behind", GAME, "LOOK_BEHIND AMBIENT_INSPECT PING_SP FOCUS_CAM FOCUS_CAM_HOLD CINEMATIC_CAM_HOLD CINEMATIC_CAM_CHANGE_SHOT STUNT_JUMP_CANCEL_CINEMATIC_CAMERA INTERACT_LOCKON_NEG_ALTERNATE CONSUMABLE_INFO_CARD", "", "Hold to look behind you."),
    row(0, "General", "Look Behind (2nd Key)", WALK, "", "foot=>LOOK_BEHIND", "A second key to look behind you on foot."),
    row(0, "General", "Switch Character", GAME, "SWITCH_CHARACTER", "", "Hold to switch between Jason and Lucia."),
    row(0, "General", "Pause (2nd Key)", GAME, "", "common=>FRONTEND_PAUSE", "A second key for the pause menu. Esc always opens it too."),
    // --- Combat
    row(1, "Weapons", "Attack / Shoot", WALK | SWIM, "ATTACK DRAW_WEAPON", "melee=key:F23", "Shoot, or punch and swing without a gun."),
    with_option(row(1, "Weapons", "Aim", WALK | SWIM, "AIM INTERACT_LOCKON MELEE_STRAFE", "", "Aim, and look at people to talk to them."), "aim_key"),
    row(1, "Weapons", "Reload", WALK, "RELOAD THROW_CANCEL", "", "Reload your weapon."),
    row(1, "Weapons", "Aim Down Sights", AIM, "", "aim=^key:F19", "While aiming: look through the weapon's sight."),
    row(1, "Weapons", "Switch Shoulder", AIM, "", "aim=key:F16", "While aiming: put the camera over the other shoulder."),
    row(1, "Weapons", "Zoom In", AIM, "", "aim=key:F17", "While aiming with a scope or binoculars."),
    row(1, "Weapons", "Zoom Out", AIM, "", "aim=key:F18", "While aiming with a scope or binoculars."),
    row(1, "Weapons", "Scope / Flashlight", WALK, "TOGGLE_WEAPON_SCOPE WEAPON_SPECIAL PHONE_RESPOND PHONE_CAMERA_TAP INTERACT_OPTION1 SPORTS_DETAIL_SIGHT SCRIPT_PAD_UP", "", "The weapon's flashlight or scope. Answers the phone too."),
    row(1, "Weapons", "Drop Weapon", WALK, "DROP_WEAPON CINEMATIC_CAM_EXIT INTERACT_OPTION2 SCRIPT_PAD_DOWN", "", "Drop the weapon you hold."),
    row(1, "Weapons", "Focus", GAME, "SPECIAL_ABILITY", "common=key:F14", "Slow time down with your character's focus."),
    row(1, "Choosing a Weapon", "Weapon Wheel", GAME | WHEEL, "OPEN_WHEEL_MENU ID_34B PREV_CAMERA TOGGLE_HOLSTER OPEN_VEHICLE_TRUNK_MENU PARACHUTE_TOGGLE_HOLSTER QUICK_EQUIP_ITEM VEH_TOGGLE_HOLSTER HUD_QUICK_SELECT_AUDIO_VOLUME_DECREASE", "common=key:F13", "Hold for the weapon wheel, tap to put your weapon away."),
    row(1, "Choosing a Weapon", "Holster Weapon", WALK, "", "foot=>OPEN_WHEEL_MENU", "Put your weapon away or take it out."),
    row(1, "Choosing a Weapon", "Previous Weapon", WALK, "", "foot=weapon:prev", "The mouse wheel or a key."),
    row(1, "Choosing a Weapon", "Next Weapon", WALK, "", "foot=weapon:next", "The mouse wheel or a key."),
    row(1, "Choosing a Weapon", "Unarmed", WALK, "", "foot=weapon:1", "Empty hands."),
    row(1, "Choosing a Weapon", "Melee Weapon", WALK, "", "foot=weapon:2", "Press again for the next one."),
    row(1, "Choosing a Weapon", "Handgun", WALK, "", "foot=weapon:3", "Press again for the next one."),
    row(1, "Choosing a Weapon", "Gadgets", WALK, "", "foot=weapon:4", "Binoculars, flashlight, fishing rod. Press again for the next one."),
    row(1, "Choosing a Weapon", "Long Gun", WALK, "", "foot=weapon:5", "Press again for the next one."),
    row(1, "Choosing a Weapon", "Throwables and Others", WALK, "", "foot=weapon:6", "Press again for the next one."),
    row(1, "Choosing a Weapon", "Weapon Slot 7", WALK, "", "foot=weapon:7", ""),
    row(1, "Choosing a Weapon", "Weapon Slot 8", WALK, "", "foot=weapon:8", ""),
    row(1, "Choosing a Weapon", "Weapon Slot 9", WALK, "", "foot=weapon:9", ""),
    row(1, "Fighting", "Grab / Hit With the Gun", WALK, "MELEE_FIRE MELEE_FIRE_HOLD_ON MELEE_GRAPPLE MELEE_GRAPPLE_HOLD_ON MELEE_GRAPPLE_AUTO_GRAB SHOVE", "foot=key:F23 foot=MELEE_ATTACK", "Grab someone, hit with the gun in your hand, kick a door in."),
    row(1, "Fighting", "Let Go", WALK, "MELEE_GRAPPLE_RELEASE", "", "Let go of the person you hold."),
    row(1, "Fighting", "Turn the Person You Hold", WALK, "MELEE_GRAPPLE_TURN", "", "While you hold someone."),
    row(1, "Fighting", "Block / Counter", WALK, "MELEE_BLOCK MELEE_COUNTER", "", "Dodge and hit back."),
    row(1, "Throwing", "Quick Throw", WALK, "QUICK_THROW QUICK_THROW_AIM", "", "Throw without taking the throwable out first."),
    row(1, "Throwing", "Detonate", WALK | VEH, "DETONATE", "", "Set off a sticky bomb."),
    row(1, "Throwing", "Throw Less Far", WALK, "THROWABLE_DECREASE_THROW_SPEED", "", "While aiming a throwable."),
    row(1, "Throwing", "Throw Over / Under", WALK, "THROWABLE_TOGGLE_OVER_UNDER THROWABLE_ACTION DROP_AMMO", "", "While aiming a throwable."),
    row(1, "In the Weapon Wheel", "Previous Item", WHEEL, "RADIAL_MENU_SLOT_NAV_PREV HUD_QUICK_SELECT_AUDIO_TRACK_REVERSE", "wheel=HUD_QUICK_SELECT_PREV_ITEM", "While the weapon wheel is open."),
    row(1, "In the Weapon Wheel", "Next Item", WHEEL, "RADIAL_MENU_SLOT_NAV_NEXT HUD_QUICK_SELECT_AUDIO_TRACK_SKIP", "wheel=HUD_QUICK_SELECT_NEXT_ITEM", "While the weapon wheel is open."),
    row(1, "In the Weapon Wheel", "Painkillers / Suppressor", WHEEL, "RADIAL_MENU_SHORTCUT_RLEFT HUD_QUICK_SELECT_STOW_TARGET", "wheel=HUD_QUICK_SELECT_QUICK_USE_PRIMARY", "While the weapon wheel is open."),
    row(1, "In the Weapon Wheel", "Adrenaline", WHEEL, "RADIAL_MENU_SHORTCUT_RUP HUD_QUICK_SELECT_AUDIO_VOLUME_CYCLE", "wheel=HUD_QUICK_SELECT_QUICK_USE_SECONDARY", "While the weapon wheel is open."),
    row(1, "In the Weapon Wheel", "Drop / Back", WHEEL, "RADIAL_MENU_SHORTCUT_RRIGHT HUD_QUICK_SELECT_QUICK_USE_RRIGHT HUD_QUICK_SELECT_EXIT_MODIFY_MODE HUD_QUICK_SELECT_DROP_TARGET HUD_QUICK_SELECT_DROP_TARGET_LOOT", "", "While the weapon wheel is open."),
    row(1, "In the Weapon Wheel", "Weapon Details", WHEEL, "HUD_QUICK_SELECT_TOGGLE_STATS", "", "While the weapon wheel is open."),
    row(1, "In the Weapon Wheel", "Play / Pause Music", WHEEL, "HUD_QUICK_SELECT_AUDIO_PLAY_PAUSE HUD_QUICK_SELECT_TOGGLE_STATS_ALT", "", "While the weapon wheel is open."),
    // --- Vehicles
    row(2, "Driving", "Accelerate", DRIVE, "VEH_BOAT_ACCELERATE VEH_OAR_DRIVEN_BOAT_ACCELERATE VEH_UNDOCK_FROM_ACCELERATE", "vehicle=VEH_ACCELERATE*level bicycle=VEH_PUSHBIKE_PEDAL", "Cars, motorbikes, boats, and pedalling."),
    row(2, "Driving", "Brake / Reverse", DRIVE, "VEH_BRAKE VEH_CAR_BRAKE VEH_BOAT_BRAKE VEH_PUSHBIKE_FRONT_BRAKE VEH_UNDOCK_FROM_REVERSE", "vehicle=LOCKPICK_LEFT_UD", "Cars, motorbikes, boats and bicycles."),
    row(2, "Driving", "Steer Left", DRIVE, "", "vehicle=@STEER_LEFT boat=VEH_BOAT_TURN_LR*-1", ""),
    row(2, "Driving", "Steer Right", DRIVE, "", "vehicle=@STEER_RIGHT boat=VEH_BOAT_TURN_LR", ""),
    row(2, "Driving", "Handbrake", VEH, "VEH_HANDBRAKE VEH_HANDBRAKE_ALT", "", ""),
    row(2, "Driving", "Boost", VEH, "VEH_CAR_BOOST", "", "In vehicles that have one."),
    row(2, "Driving", "Vehicle Jump / Drop", VEH | AIR, "VEH_JUMP VEH_TRAVERSAL VEH_DROP_PROJECTILE VEH_HELI_STRAFE VEH_OAR_DRIVEN_BOAT_SPRINT VEH_WHEELCHAIR_ACCELERATE", "", "Hop, climb out to another seat, drop what the vehicle carries."),
    row(2, "Driving", "Lean Forward / Arm Up", CAR, "", "vehicle=pad:LS_UP car=VEH_ARTICULATED_ARM_MOVE_UD*-1", "Motorbikes and bicycles, and the claw truck's arm."),
    row(2, "Driving", "Lean Back / Arm Down", CAR, "", "vehicle=pad:LS_DOWN car=VEH_ARTICULATED_ARM_MOVE_UD", "Motorbikes and bicycles, and the claw truck's arm."),
    row(2, "In a Vehicle", "Exit Vehicle", VEH | AIR, "VEH_EXIT VEH_RAPPEL VEH_PUBLIC_TRANSPORT_PRY_OPEN_ON_DOOR", "", "Get out. Hold to leave the engine off."),
    row(2, "In a Vehicle", "Horn", VEH | AIR, "VEH_HORN VEH_QUICK_ABILITY_TAP VEH_QUICK_ABILITY_HOLD VEH_QUICK_ABILITY_HOLD_DELAYED VEH_QUICK_ABILITY_HOLD_TRIGGER", "", "The horn, sirens and a vehicle's special ability."),
    row(2, "In a Vehicle", "Headlights / Change Seat", VEH | AIR, "VEH_HEADLIGHT_NEXT VEH_SHUFFLE", "", "Tap for the headlights, hold to change seat."),
    row(2, "In a Vehicle", "Duck", VEH, "VEH_DUCK", "", "Keep your head down."),
    row(2, "In a Vehicle", "Autopilot / Detach / Stop", VEH | AIR, "VEH_AUTODRIVE_TOGGLE VEH_DETACH VEH_SLIM_JIM_ABORT VEH_ABORT VEH_PUBLIC_TRANSPORT_EMERGENCY_STOP_ON_DOOR VEH_BOAT_STRAFE_RIGHT", "", "Let the car drive, unhook a trailer, stop a train or bus."),
    row(2, "In a Vehicle", "Roof / Hook / Right Signal", VEH | AIR, "VEH_ROOF VEH_GRAPPLING_HOOK VEH_TOGGLE_HOOK_ATTACH VEH_TRAIN_DECOUPLE VEH_INDICATOR_RIGHT VEH_HEADLIGHT", "", "Open the roof, use the hook, signal right."),
    row(2, "In a Vehicle", "Driving Assist / Left Signal", VEH | AIR, "VEH_TOGGLE_EXTERIOR VEH_DRIVE_ASSIST VEH_RADIO_ON_OFF VEH_INDICATOR_LEFT", "", "Doors and other parts, driving assist, signal left."),
    row(2, "In a Vehicle", "Talk to People", CAR | BIKE, "INTERACT_LOCKON_VEH", "vehicle=layer:talk common=!key:F22", "Hold, then left click to be nice or right click to be rude."),
    row(2, "Weapons", "Shoot", VEH | AIR, "VEH_ATTACK VEH_CAR_ATTACK VEH_PASSENGER_ATTACK VEH_FLY_ATTACK VEH_PLANE_ATTACK VEH_BOAT_ATTACK VEH_ARTICULATED_ARM_ATTACHMENT", "", "From any vehicle."),
    row(2, "Weapons", "Aim", VEH | AIR, "VEH_AIM VEH_CAR_AIM VEH_PASSENGER_AIM VEH_BOAT_AIM VEH_PLANE_AIM", "", "From any vehicle."),
    row(2, "Weapons", "Reload / Hit / Break Window", VEH, "VEHICLE_MELEE VEH_RELOAD VEHICLE_CALLOUT VEH_TRANSITION VEH_SMASH_WINDOW VEH_DOCK VEH_UNDOCK VEH_BOAT_STRAFE VEH_BOAT_STRAFE_LEFT VEH_COUNTER_JACKING VEH_WHEELCHAIR_HANDBRAKE VEH_ARTICULATED_ARM_STICK", "", "Reload, hit someone next to you, break the window, dock a boat."),
    row(2, "Weapons", "Previous Weapon", VEH, "", "vehicle=VEH_SELECT_PREV_WEAPON", "The mouse wheel or a key."),
    row(2, "Weapons", "Next Weapon", VEH, "", "vehicle=VEH_SELECT_NEXT_WEAPON", "The mouse wheel or a key."),
    row(2, "Radio", "Radio Menu", VEH | AIR | RADIO, "", "vehicle=layer:radio", "Opens and closes it. The mouse wheel changes station."),
    row(2, "Radio", "Previous Station", VEH | AIR, "", "vehicle=HUD_QUICK_SELECT_AUDIO_SELECTION_PREV", "Without opening the menu."),
    row(2, "Radio", "Next Station", VEH | AIR, "", "vehicle=HUD_QUICK_SELECT_AUDIO_SELECTION_NEXT", "Without opening the menu."),
    row(2, "Bicycle", "Sprint", BIKE, "VEH_PUSHBIKE_SPRINT_ALT", "", "Pedal faster."),
    row(2, "Bicycle", "Hop", BIKE, "VEH_PUSHBIKE_JUMP", "", ""),
    row(2, "Bicycle", "Rear Brake", BIKE, "VEH_PUSHBIKE_REAR_BRAKE", "bicycle=VEH_PUSHBIKE_REAR_BRAKE", ""),
    row(2, "Bicycle", "Bell", BIKE, "VEH_PUSHBIKE_BELL", "", ""),
    // --- Aircraft
    row(3, "Flying", "Throttle Up", AIR | WHEEL | RADIO, "VEH_FLY_THROTTLE_UP VEH_PLANE_THROTTLE_UP", "", "Climb in a helicopter, go faster in a plane."),
    row(3, "Flying", "Throttle Down", AIR | WHEEL | RADIO, "VEH_FLY_THROTTLE_DOWN VEH_PLANE_THROTTLE_DOWN", "", "Come down in a helicopter, slow down in a plane."),
    row(3, "Flying", "Turn Left", AIR | WHEEL | RADIO, "VEH_FLY_YAW_LEFT VEH_PLANE_YAW_LEFT", "", "The rudder."),
    row(3, "Flying", "Turn Right", AIR | WHEEL | RADIO, "VEH_FLY_YAW_RIGHT VEH_PLANE_YAW_RIGHT", "", "The rudder."),
    row(3, "Flying", "Nose Down", AIR, "", "heli=@PITCH_DOWN plane=@PITCH_DOWN", "A helicopter goes forward."),
    row(3, "Flying", "Nose Up", AIR, "", "heli=@PITCH_UP plane=@PITCH_UP", "A helicopter goes back."),
    row(3, "Flying", "Roll Left", AIR, "", "heli=@ROLL_LEFT plane=@ROLL_LEFT", ""),
    row(3, "Flying", "Roll Right", AIR, "", "heli=@ROLL_RIGHT plane=@ROLL_RIGHT", ""),
    row(3, "Flying", "Vertical Flight / Interact", AIR, "VEH_FLY_VERTICAL_FLIGHT_MODE", "heli=key:F22 plane=key:F22", "In aircraft that can take off straight up."),
    row(3, "Weapons", "Previous Weapon", AIR, "", "heli=VEH_FLY_SELECT_PREV_WEAPON plane=VEH_FLY_SELECT_PREV_WEAPON", "The mouse wheel or a key."),
    row(3, "Weapons", "Next Weapon", AIR, "", "heli=VEH_FLY_SELECT_NEXT_WEAPON plane=VEH_FLY_SELECT_NEXT_WEAPON", "The mouse wheel or a key."),
    row(3, "Weapons", "Previous Target", AIR, "VEH_FLY_SELECT_TARGET_LEFT", "", ""),
    row(3, "Weapons", "Next Target", AIR, "VEH_FLY_SELECT_TARGET_RIGHT", "", ""),
    row(3, "Parachute", "Open Parachute", WALK | PARA, "PARACHUTE_DEPLOY PARACHUTE_SMOKE", "", "While falling. Smoke once it is open."),
    row(3, "Parachute", "Cut Parachute", PARA, "PARACHUTE_DETACH", "", ""),
    row(3, "Parachute", "Brake Left", PARA, "PARACHUTE_BRAKE_LEFT PARACHUTE_ATTACK", "", "The right brake is on Interact."),
    // --- Menus
    row(4, "Moving in Menus", "Up", MENUS, "GAME_MENU_STICK_UP FRONTEND_NAV_UP", "", "The arrow keys and the mouse always work too."),
    row(4, "Moving in Menus", "Down", MENUS, "GAME_MENU_STICK_DOWN FRONTEND_NAV_DOWN", "", "The arrow keys and the mouse always work too."),
    row(4, "Moving in Menus", "Left", MENUS, "GAME_MENU_STICK_LEFT FRONTEND_NAV_LEFT SHOP_MENU_STICK_LEFT SHOP_MENU_LEFT", "", "The arrow keys and the mouse always work too."),
    row(4, "Moving in Menus", "Right", MENUS, "GAME_MENU_STICK_RIGHT FRONTEND_NAV_RIGHT SHOP_MENU_STICK_RIGHT SHOP_MENU_RIGHT", "", "The arrow keys and the mouse always work too."),
    row(4, "Moving in Menus", "Previous Tab", MENUS, "", "menu=key:F13", ""),
    row(4, "Moving in Menus", "Next Tab", MENUS, "FRONTEND_RB GAME_MENU_TAB_RIGHT FRONTEND_SOCIAL_CLUB_SECONDARY GAME_MENU_TAB_RIGHT_ALT", "", ""),
    row(4, "Moving in Menus", "Previous Page / Zoom Out", MENUS, "FRONTEND_LT GAME_MENU_TAB_LEFT_SECONDARY", "", ""),
    row(4, "Moving in Menus", "Next Page / Zoom In", MENUS, "FRONTEND_RT GAME_MENU_TAB_RIGHT_SECONDARY SHOP_CHANGE_CURRENCY", "", ""),
    row(4, "Choosing", "Accept", MENUS, "FRONTEND_ACCEPT GAME_MENU_ACCEPT FRONTEND_RDOWN SKIP_CUTSCENE SKIP_SEQUENCE MAP_MENU_ACCEPT FEED_MESSAGE_ACCEPT PHONE_NOTIFICATION_ACCEPT", "", "Enter and left click always work too."),
    row(4, "Choosing", "Back", MENUS, "FRONTEND_CANCEL GAME_MENU_CANCEL FRONTEND_RRIGHT MAP_MENU_CANCEL SHOP_BOUNTY FEED_MESSAGE_BACK PHONE_NOTIFICATION_REJECT", "", "Esc, Backspace and right click always work too."),
    row(4, "Choosing", "Option 1", MENUS, "FRONTEND_X FRONTEND_RLEFT GAME_MENU_OPTION FRONTEND_PHOTO_MODE MAP_MENU_OPTION SHOP_SPECIAL FEED_MESSAGE_X POI_CARD_SWAP", "", "A menu's other choice. On the map: add a marker."),
    row(4, "Choosing", "Option 2", MENUS, "FRONTEND_RUP FRONTEND_Y GAME_MENU_EXTRA_OPTION MAP_MENU_EXTRA_OPTION MAP_POI POI_CARD_CONTEXTUAL SHOP_BUY FEED_MESSAGE_Y", "", "A menu's third choice."),
    row(4, "Choosing", "Option 2 (2nd Key)", MENUS, "", "menu=>GAME_MENU_EXTRA_OPTION", "A second key for option 2."),
    row(4, "Choosing", "Delete", MENUS, "FRONTEND_DELETE", "", ""),
    row(4, "Choosing", "More Options", MENUS, "FRONTEND_SOCIAL_CLUB FRONTEND_SELECT GAME_MENU_SELECT MAP_MENU_SELECT FEED_INTERACT", "", "The map's legend, and extra screens of some menus."),
    row(4, "Choosing", "Center the Map", MENUS, "FRONTEND_LS GAME_MENU_LS MAP_MENU_LS", "", "On the map: back to where you are."),
    row(4, "Choosing", "Change Map View", MENUS, "FRONTEND_RS GAME_MENU_RS MAP_MENU_RS HUD_STATS_PAGE_NEXT", "", "On the map: from above or tilted."),
    row(4, "On the Map, With the Mouse", "Add a Marker", MAP, "", "map=>FRONTEND_X", "A mouse button of its own on the map."),
    row(4, "On the Map, With the Mouse", "Previous Tab", MAP, "", "map=key:F13", "A mouse button of its own on the map."),
    row(4, "On the Map, With the Mouse", "Next Tab", MAP, "", "map=>FRONTEND_RB", "A mouse button of its own on the map."),
    // --- Minigames
    row(5, "Minigames and Prompts", "Main Action", MINI, "CONTEXT_A EMOTE_COMM DROP PICKUP_CARRIABLE PICKUP_CARRIABLE2 REVIVE LOOT3 CATCH CATCH_HOLD MINIGAME_FISHING_KEEP_FISH MINIGAME_FISHING_MANUAL_REEL_OUT_MODIFER ID_2A6 ID_2A9 ID_2AA ID_2B0 ID_2B3 SCRIPT_RDOWN MINIGAME_ARCADE_BEAT_EM_UP_DEFEND MINIGAME_BARBECUE_FLIP MINIGAME_POOL_SET_CUE_BALL_POSITION MINIGAME_ACTION BUDDY_WEAPON_HANDOVER MINIGAME_ARCADE_SURVIVOR_PICKUP CONTEXT_ACTION_ALT", "", "The main button of minigames and of what the game asks for on screen."),
    row(5, "Minigames and Prompts", "Second Action", MINI, "CONTEXT_X STUNT_JUMP_RETRY STUNT_JUMP_AUTO_START EMOTE_GREET MINIGAME_RETRY MINIGAME_FISHING_MANUAL_REEL_IN MINIGAME_FISHING_CHANGE_LURE ID_2A7 ID_2AB ID_2B7 SCRIPT_RLEFT DANCE_TOGGLE_INTIMATE DANCE_FLOURISH DANCE_MOVE_C MINIGAME_BARBECUE_PRESS", "", "Try again, reel in, and other second buttons."),
    row(5, "Minigames and Prompts", "Cancel / Quit", MINI, "PING_REMOVE_OBJECTIVE CONTEXT_B CONTEXT_ACTION QUIT INTERACT_LOCKON_A INTERACT_LOCKON_TRACK_ANIMAL EMOTE_TAUNT INTERACT_HIT_CARRIABLE MINIGAME_QUIT MINIGAME_FISHING_RESET_CAST MINIGAME_FISHING_RELEASE_FISH SCRIPT_RRIGHT DANCE_MOVE_E MINIGAME_BARBECUE_SERVE ROBBERY_INSPECT_EXIT", "", "Leave a minigame, let a fish go."),
    row(5, "Minigames and Prompts", "Left Hand", MINI, "VIEWFINDER_ENTER CONTEXT_LT EMOTE_ACTION MINIGAME_FISHING_LEAN_LEFT ID_2AC ID_2B2 SCRIPT_LT SCRIPTED_FLY_ZUP DANCE_STRAFE MINIGAME_PUZZLE_LT MINIGAME_LEFT_ACTION MINIGAME_ARCADE_HUNTER_RELOAD MINIGAME_ARCADE_TWINSHOOTER_POWER AMBIENT_INFO_INSPECT", "", "The left trigger's job: the gym, the safe, fishing."),
    row(5, "Minigames and Prompts", "Right Hand", MINI, "VIEWFINDER_TAKE_PHOTO INSPECT_ZOOM ITEM_INSPECT_ZOOM TOGGLE_HAND_HOLD CONTEXT_RT MINIGAME_FISHING_HOOK MINIGAME_FISHING_LEAN_RIGHT ID_2B1 SCRIPT_RT SCRIPTED_FLY_ZDOWN DANCE DANCE_MOVE_B MINIGAME_PUZZLE_RT MINIGAME_USE_WRENCH MINIGAME_RIGHT_ACTION MINIGAME_ARCADE_HUNTER_SHOOT MINIGAME_POOL_SET_POWER AMBIENT_INFO_INSPECT_ZOOM", "", "The right trigger's job: the gym, the safe, fishing, photos."),
    row(5, "Minigames and Prompts", "Left Side Button", MINI, "EMOTE_GROUP_LINK SCRIPT_LB DANCE_MOVE_D MINIGAME_PUZZLE_LB MINIGAME_ARCADE_BEAT_EM_UP_PICKUP MINIGAME_ARCADE_BEAT_EM_UP_DROP MINIGAME_ARCADE_HUNTER_WEAPON_PREV MINIGAME_ARCADE_TWINSHOOTER_WEAPON_NEXT INTERACT_LOCKON_STUDY_BINOCULARS_ALT POI_CYCLE_PREV", "", "Arcade games, puzzles and dancing."),
    row(5, "Minigames and Prompts", "Right Side Button", MINI, "ID_2B4 ID_2B5 SCRIPT_RB ID_2D1 MINIGAME_PUZZLE_RB MINIGAME_ARCADE_HUNTER_WEAPON_NEXT MINIGAME_ARCADE_TWINSHOOTER_RELOAD POI_CYCLE_NEXT", "", "Arcade games and puzzles."),
    row(5, "Minigames and Prompts", "Dance / Lockpick 1", MINI, "LOCKPICK_L3 SCRIPT_LS DANCE_LOCK_STATE DANCE_MOVE_A MINIGAME_ARCADE_SURVIVOR_SPRINT", "", "The left stick's press: lockpicking, dancing, arcade games."),
    row(5, "Minigames and Prompts", "Plunger / Lockpick 2", MINI, "LOCKPICK_R3 SCRIPT_RS MINIGAME_USE_PLUNGER MINIGAME_ARCADE_SURVIVOR_MEDKIT", "", "The right stick's press: lockpicking, the car wash, the medkit of an arcade game."),
    with_option(row(5, "truekeys", "Pressure Meter", GAME | WHEEL | MINI, "", "", "How hard the triggers press, for minigames that ask for it. Tap it, then move the mouse up or down."), "pressure_key"),
    with_option(row(5, "truekeys", "Free the Mouse Cursor", GAME | WHEEL | RADIO | TALK | MENUS | MINI, "", "", "For windows other mods open over the game: the cursor comes out and the game gets no keys. Press it again to play on."), "overlay_key"),
];

/// Native actions with a key of their own that no row moves, and when they count: the arrow keys in
/// menus and the wheel, the wheel's clicks, and Esc.
pub const FIXED: &[(u16, &str)] = &[
    (MENUS, "FRONTEND_LEFT FRONTEND_LEADERBOARD FRONTEND_MAP_NAV_LEFT GAME_MENU_LEFT GAME_MENU_DECREASE_AMOUNT GAME_MENU_DECREASE_SLIDER DOCUMENT_PAGE_NEXT MAP_MENU_LEFT GAME_MENU_LEFT_ALT FRONTEND_RIGHT FRONTEND_MAP_NAV_RIGHT GAME_MENU_RIGHT GAME_MENU_INCREASE_AMOUNT GAME_MENU_INCREASE_SLIDER DOCUMENT_PAGE_PREV MAP_MENU_RIGHT SHOP_SELL GAME_MENU_RIGHT_ALT HUD_CARD_NEXT FRONTEND_DOWN FRONTEND_MAP_NAV_DOWN GAME_MENU_DOWN GAME_MENU_DOWN_ALT FRONTEND_UP FRONTEND_MAP_NAV_UP GAME_MENU_UP GAME_MENU_UP_ALT"),
    (WHEEL, "RADIAL_MENU_SHORTCUT_RDOWN HUD_QUICK_SELECT_ENTER_MODIFY_MODE HUD_QUICK_SELECT_CHANGE_AMMO HUD_QUICK_SELECT_AUDIO_VOLUME_INCREASE HUD_QUICK_SELECT_TOGGLE_FLASHLIGHT HUD_QUICK_SELECT_AUDIO_UP HUD_QUICK_SELECT_TRAY_LEFT HUD_QUICK_SELECT_TRAY_RIGHT HUD_QUICK_SELECT_AUDIO_DOWN"),
    (0, "FRONTEND_PAUSE CINEMATIC_CAM FEED_MESSAGE_START"),
];

/// When a section's lines count.
pub fn section_when(section: &str) -> u16 {
    match section {
        "common" => GAME,
        "foot" => WALK | SWIM | PARA,
        "aim" => AIM,
        "melee" => FOOT,
        "wheel" => WHEEL,
        "vehicle" => VEH | AIR,
        "car" | "motorbike" | "boat" | "passenger" => CAR,
        "bicycle" => BIKE,
        "heli" | "plane" => AIR,
        "radio" | "radio_tabs" | "radio_episodes" => RADIO,
        "talk" => TALK,
        "menu" => MENUS,
        "map" => MAP,
        "pool_ball" | "pool_cue" | "minigame" => MINI,
        _ => 0,
    }
}

/// What a line no row owns is called when a key is taken by it.
pub fn section_name(section: &str) -> &'static str {
    match section {
        "wheel" => "the open weapon wheel",
        "radio" | "radio_tabs" | "radio_episodes" => "the radio menu",
        "talk" => "talking to people",
        "menu" => "the menus",
        "map" => "the map",
        _ => "another line of truekeys.ini",
    }
}

/// A function's line that hides behind another section's own line on the same key (the talk key in
/// an aircraft, the lean keys, the radio on a bicycle): wherever the function goes, that section
/// needs a line there.
pub const HIDDEN_IN: &[(&str, &str, &[&str])] = &[
    ("vehicle", "layer:talk", &["heli", "plane"]),
    ("vehicle", "pad:LS_UP", &["heli", "plane"]),
    ("vehicle", "pad:LS_DOWN", &["heli", "plane"]),
    ("vehicle", "layer:radio", &["bicycle"]),
    ("vehicle", "@STEER_LEFT", &["heli", "plane", "passenger"]),
    ("vehicle", "@STEER_RIGHT", &["heli", "plane", "passenger"]),
    ("foot", "@LS_UP", &["pool_cue"]),
    ("foot", "@LS_DOWN", &["pool_cue"]),
    ("foot", "@LS_LEFT", &["pool_cue"]),
    ("foot", "@LS_RIGHT", &["pool_cue"]),
];

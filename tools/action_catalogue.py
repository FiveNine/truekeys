#!/usr/bin/env python3
"""Rebuilds installer/src/editor/actions.tsv, the app's action catalogue.

Every label is the game's own action name (data/actions.tsv, hash-verified) in plain words, with
nothing added: abbreviations spelled out, the INPUT_ / VEH_ / FRONTEND_ ... prefix turned into the
context. A description is kept only when truekeys itself uses the action (source `ini`: the default
truekeys.ini; `repo`: the code or the research notes). Unnamed actions are listed only when truekeys uses them.

The `control` column says whether the console control set has a control for the action (from a
static export of the game: `none` = no control, so binding it does nothing; `unmapped` = a control
with no default button; `mapped`). Pass the export's HTML to refresh it; otherwise the column is
kept from the current catalogue.

    python3 tools/action_catalogue.py [memory-matrix.html]
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TABLE = ROOT / "data" / "actions.tsv"
OUT = ROOT / "installer" / "src" / "editor" / "actions.tsv"

# Word spellings. Only expansions of the name's own words.
WORDS = {
    "UD": "up / down", "LR": "left / right", "PREV": "previous", "ALT": "(alt)", "ALTERNATE": "(alt)",
    "CAM": "camera", "VEH": "vehicle", "SUB": "submarine", "MP": "multiplayer", "HUD": "HUD", "LB": "LB",
    "RB": "RB", "LT": "LT", "RT": "RT", "LS": "left stick", "RS": "right stick", "RUP": "(Y)", "RDOWN": "(A)",
    "RLEFT": "(X)", "RRIGHT": "(B)", "DPAD": "D-pad", "PAD": "pad", "NAV": "navigate", "ID": "ID", "UI": "UI",
    "PC": "PC", "POI": "point of interest", "TOGGLETIME": "toggle time", "CYCLEMARKERLEFT": "cycle marker left",
    "CYCLEMARKERRIGHT": "cycle marker right", "SNIPERZOOM": "sniper zoom", "LOCKON": "lock-on", "NEG": "negative",
    "POS": "positive", "X": "X", "Y": "Y", "TV": "TV", "FPS": "FPS", "ARCADE": "arcade",
}
# Prefix -> (context, words to keep in the label).
PREFIXES = [
    ("VEH_BOAT_", "boat", "boat "), ("VEH_OAR_DRIVEN_BOAT_", "boat", "rowing boat "), ("VEH_FLY_", "air", "fly "),
    ("VEH_PLANE_", "air", "plane "), ("VEH_HELI_", "air", "heli "), ("VEH_SUB_", "submarine", "submarine "),
    ("VEH_PUSHBIKE_", "bicycle", "pushbike "), ("VEH_PASSENGER_", "vehicle", "passenger "), ("VEH_CAR_", "car", "car "),
    ("VEH_", "vehicle", "vehicle "), ("VEHICLE_", "vehicle", "vehicle "), ("FRONTEND_", "menu", "menu "), ("GAME_MENU_", "menu", "game menu "),
    ("MAP_MENU_", "map", "map menu "), ("SHOP_", "menu", "shop "), ("HUD_QUICK_SELECT_", "wheel", "wheel "),
    ("RADIAL_MENU_", "wheel", "wheel "), ("QUICK_SELECT_", "wheel", "wheel "), ("MINIGAME_", "minigame", "minigame "),
    ("LOCKPICK_", "minigame", "lockpick "), ("PARACHUTE_", "parachute", "parachute "), ("CELLPHONE_", "phone", "phone "),
    ("CURSOR_", "menu", "cursor "), ("REPLAY_", "replay", "replay "), ("SCRIPT_", "script", "script "),
    ("MELEE_", "foot", "melee "), ("DOCUMENT_", "menu", "document "), ("FEED_", "menu", "feed "),
]


def words(rest):
    out = []
    parts = rest.split("_")
    for i, w in enumerate(parts):
        if w == "ONLY":  # the half of an axis: "LOOK_UP_ONLY" is "look up"
            continue
        if w in WORDS:
            out.append(WORDS[w])
        elif re.fullmatch(r"[LR][123]|[A-Z]", w):  # pad buttons (L3, R1) and single letters
            out.append(w)
        else:
            out.append(re.sub(r"(?<=[A-Z])(\d+)$", r" \1", w).lower())  # CARRIABLE2 -> carriable 2
    s = " ".join(out).replace("  ", " ").strip()
    return s[:1].upper() + s[1:]


def mech(name):
    if name == "WEAPON_SUB_ACTION":
        return "Weapon secondary action", "any"
    for p, ctx, keep in PREFIXES:
        if name.startswith(p):
            return words(keep.replace(" ", "_").upper() + name[len(p):]), ctx
    return words(name), "any"


def category(name, ctx):
    n = name
    if ctx in ("menu", "map", "wheel", "phone", "replay"):
        return "menu"
    if ctx in ("minigame", "script"):
        return "minigame"
    if ctx in ("boat", "air", "submarine", "bicycle", "car", "vehicle"):
        return "vehicle"
    if any(n.startswith(p) for p in ("MOVE", "SPRINT", "JUMP", "DUCK", "DIVE", "CLIMB", "COVER")):
        return "move"
    if any(p in n for p in ("ATTACK", "AIM", "WEAPON", "RELOAD", "THROW", "MELEE", "FIRE", "SNIPER", "DETONATE")):
        return "combat"
    if any(p in n for p in ("CAMERA", "CAM_", "LOOK", "RADAR", "HUD", "PING", "ZOOM")):
        return "camera"
    return "action"


KEYS = re.compile(r";\s*(?:[^;]*\b(?:native F\d+|Num\d|wheel (?:up|down)|left click|right click|middle click|"
                  r"Space|Enter|Esc|Backspace|Tab|Shift|Ctrl|Alt|LShift|LCtrl|CapsLock|Delete|Period|Comma|[A-Z]\b|[A-Z] / [A-Z])\b[^;]*)$")


# Default keys inside a sentence (the regex takes only a trailing clause).
FIXUPS = {
    "; Q (the game reads it; no visible effect seen yet)": " (the game reads it; no visible effect seen yet)",
    "; H, and right click in [talk];": ";",
    "; A / D through @LS_*;": ";",
    "; W / S through @LS_*;": ";",
}


def clean_purpose(p):
    """A verified description without the default key it sits on (the app shows the real key)."""
    p = p.strip()
    for a, b in FIXUPS.items():
        p = p.replace(a, b)
    for _ in range(3):
        q = KEYS.sub("", p).strip()
        if q == p:
            break
        p = q
    if p and not p.endswith("."):
        p += "."
    return p


def main():
    old = {}
    for line in OUT.read_text().splitlines()[1:]:
        f = line.split("\t")
        if f and f[0]:
            old[int(f[0], 16)] = f
    status = {}
    if len(sys.argv) > 1:
        s = Path(sys.argv[1]).read_text()
        a = s.rfind('"tables"')
        st = s.rfind("{", 0, s.rfind('"meta"', 0, a))
        d, _ = json.JSONDecoder().raw_decode(s[st:])
        for idx, ctl, _h, _n, vt in d["actions"]["rows"]:
            status[idx] = "none" if ctl is None else ("unmapped" if vt == "EMPTY" else "mapped")
    rows = ["index\tname\tlabel\tcategory\tcontext\tpurpose\tsource\tcontrol"]
    for line in TABLE.read_text().splitlines():
        f = line.split("\t")
        idx = int(f[0], 16)
        name = f[2].strip().removeprefix("INPUT_") if len(f) > 2 else ""
        o = old.get(idx)
        src = o[6].strip() if o and len(o) > 6 else ""
        verified = src in ("ini", "repo")
        ctl = status.get(idx) or (o[7] if o and len(o) > 7 else "")
        if name:
            label, ctx = mech(name)
            cat = category(name, ctx)
        elif o and verified:
            # Unnamed, but truekeys uses it: its known use goes in the description.
            label, ctx, cat = f"Unnamed {idx:X}", o[4], o[3]
        else:
            continue
        purpose = clean_purpose(o[5]) if (o and verified) else ""
        rows.append("\t".join([f"0x{idx:03x}", name or f"ID_{idx:X}", label, cat, ctx, purpose, src if verified else "", ctl]))
    # "LOOK_UP_ONLY" reads "Look up", unless that is another action's label too.
    labels = [r.split("\t")[2] for r in rows[1:]]
    for i, r in enumerate(rows[1:], 1):
        f = r.split("\t")
        if f[1].endswith("_ONLY") and labels.count(f[2]) > 1:
            f[2] += " only"
            rows[i] = "\t".join(f)
    OUT.write_text("\n".join(rows) + "\n")
    print(f"{len(rows) - 1} actions written to {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()

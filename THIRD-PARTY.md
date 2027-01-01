# Third-party content

## Kenney "Input Prompts" 1.5a: CC0 1.0

By Kenney (www.kenney.nl), public domain (Creative Commons Zero). License text:
`assets/kenney/License.txt`.

- `assets/kenney/`: controller button pictures (Xbox Series set) and the mouse scroll picture,
  used as they are.
- `assets/keycaps/`: the keyboard and mouse keycaps are Kenney's "Keyboard & Mouse" pictures with
  their see-through labels filled dark and their content scaled up 20%.

## The bindings editor: ClearW0lf's truekeys editor, GPL-3.0-or-later

The app's Bindings tab (`installer/src/editor/`) is ported from ClearW0lf's truekeys keybind
editor, a JavaScript editor for `truekeys.ini` released under the GNU GPL version 3 or later and
used here under version 3: its lossless ini handling, the per-state model of what each key does, its
edits, presets and checks, the keyboard layout data, and the way saves while the game runs hold
`[native]` changes back. Thanks to ClearW0lf.

## DejaVu Sans Bold: Bitstream Vera / DejaVu license

The trigger pressure meter's letters (`crates/controls/src/meter_font.rs`, made by
`tools/build_meter_movie.py`) are DejaVu Sans Bold outlines, flattened to polygons. DejaVu fonts
are free to use, change and pass on under the Bitstream Vera Fonts license (with the DejaVu
changes in the public domain); the font file itself is not included. Arev / Bitstream Vera
copyright (c) 2003 Bitstream, Inc.; DejaVu changes are in the public domain.

## Our own drawings

The numpad keycaps (`Num0`–`Num9`, `NumAdd`, `NumSub`, `NumMul`, `NumDiv`, `NumDecimal`) and the
stick pictures in `assets/keycaps/sticks/` (built from the keycaps above) are part of this
project (GPL v3.0). The numpad labels are set in Noto Sans (SIL Open Font License 1.1); the font itself
is not included.

## Phone pointer and scrolling

The phone UI work in `crates/controls/src/phone_surface.rs`,
`phone_layout.rs` and `phone_groups.rs` adapts observations and portions of the widget layout,
selection and drawing logic from [JF PC Native Controls by jfmmm](https://git.gtahub.st/jfmmm/jf-pc-native-controls),
v1.6.0, commit `1824b3ae1c2df5e485fe5dcaf537b3fb462b8972`,
`crates/larp-hle/src/mouselook/phone.rs`. That code is licensed under the
GNU General Public License version 3 or later and is used here under version
3 (see `LICENSE`). Modified by Mousse on 2026-12-31. This implementation uses
the TrueKeys host's checked event sites, a bounded request and acknowledgement
between jobs, and native navigation and selection actions. It does not load
the JF module or its input backend.

The native phone wheel in phone_roll.rs and phone_scroll.rs also adapts
jfmmm's scroll-range, viewport movement, decay and long-list recycling
logic from that same source (GPL-3.0-or-later). Mousse uses the existing
TrueKeys phone update, validates each page owner and cancels inertia on
contact. Selection of list items is reserved for clicks and keys. The wheel
runs in the phone update and leaves the game's animation fields untouched.

The names used to identify the money controls in phone_amount.rs are
from [AcaroMan's BuckMe work](https://git.gtahub.st/jfmmm/jf-pc-native-controls/pulls/148)
in JF's release/1.7.0 (5bea1f048adbf71b75eb354d613526657160fdcf).
They let the scroller leave amount entry alone.

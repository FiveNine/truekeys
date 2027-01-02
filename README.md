<p align="center">
  <img src="docs/img/truekeys-banner.svg" alt="truekeys" width="560">
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/banner-dark.gif">
    <img alt="The keyboard and mouse layout changing with the player's state: on foot, aiming, weapon wheel, car, radio menu, aircraft, parachute, menus" src="docs/img/banner-light.gif" width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://fivenine.github.io/truekeys/"><img src="docs/img/open-map.svg" alt="Open the interactive control map" height="56"></a>
</p>

Native keyboard & mouse controls for one console build of a game that PC hosts can run.

**Installer language:** The installer and bindings editor default to English. In **Settings →
Language**, choose **简体中文** or **Português (BR, parcial)**. Brazilian Portuguese covers the main
controls and a first set of action descriptions. Untranslated text stays in English.
The language setting leaves action IDs, physical keys, exported presets and host settings unchanged.
Search for actions by their displayed labels, English or Chinese text, or action IDs.
Chinese text uses a locally installed CJK font. No fonts are bundled with the Windows app.

## Install

1. Download from [Releases](https://github.com/FiveNine/truekeys/releases):
   - **Windows:** `truekeys-<version>-windows.zip`. **Extract all of it** to a folder (right-click →
     *Extract All…*): `truekeys.exe` needs `truekeys.dll` next to it, and running it from inside the
     zip doesn't bring that along.
   - **Linux:** `truekeys` (one file; make it executable first: right-click → Properties →
     *Allow executing*, or `chmod +x truekeys`).
2. Run `truekeys`. On the **Install** tab press **Browse…** and pick the game folder (the one with the
   game's `.exe`). It checks that the game is the [supported build](#supported-build).
3. Press **Install**.
4. Start the game with your host the way you always do. truekeys is on for the whole session; to play
   without it, uninstall it (or start the game without it).

To update, run a newer `truekeys` and press **Update**: your `truekeys.ini` gets the new default
bindings and keeps every line you changed, added or removed (the old file stays as
`truekeys.ini.before-<n>`). **Uninstall** puts the game's files back as they were and removes
every file truekeys made: the icon library, `truekeys.ini` and its backups, and the logs. Copy
`truekeys.ini` somewhere else first if you want to keep your bindings.

What it does in the game folder:

- `amd_fidelityfx_loader_xbox.dll`: the game's FidelityFX loader is kept as
  `amd_fidelityfx_loader_xbox_original.dll` and truekeys takes its place. Hosts load the DLLs a
  game ships beside its exe, so truekeys starts with the game; every call to the loader goes on to
  the original, so the game's upscaler works as before.
- `input_icons_truekeys.gfx`: the keycap icons for button prompts.
- `truekeys.ini`: your bindings (new, or upgraded as above).

Without a window: `truekeys --install <game folder>` (also `--uninstall`, `--status`).

### Changing your keys

**In the game:** open the pause menu and pick **Key Bindings**, the last row. Each function has a
row with its key on the right. Click it (or press Accept) and press the new key or mouse button; Esc
cancels. When another function has that key, the game asks whether to swap the two. The Mouse tab
has the sensitivities. The game's own buttons for restoring one setting or all of them work there
too (all: every key, or on the Mouse tab every mouse setting). Changes are written to `truekeys.ini`
and count at once, `[native]` keys included, and the prompts on screen follow. If a change would add
or remove a `[native]` action (a file edited by hand can be missing some), the page saves nothing and
asks you to make it in the app with the game closed. Restoring all keys or mouse settings saves the
old file as `truekeys.ini.before-restore` first, then `truekeys.ini.before-<n>` on later resets.
The page can read older encodings. Save the file as UTF-8 before editing it in the game.

The page, its questions, the notes and the pressure meter are in English. For French, add
`language = fr` under `[options]` in `truekeys.ini` (`en` or no line: English).

**In the app:** the **Bindings** tab edits `truekeys.ini` for you. Pick a player state on the left
(on foot, a vehicle, the menus); each key on the keyboard and mouse shows what it does there. Click
a key to see all of it in the panel below, press **Change key** and then the new key, or drag one
key onto another to swap them. **Save** writes the file (it backs up the old one first). While the
game runs, saved changes go live within a second; changes to `[native]` keys wait until the game
has closed and are written then, since changing those mid-game can crash it.

**Presets** are sets of bindings to switch between: the Preset menu on the Bindings tab, or a
global hotkey such as `Alt+F2`, also while you play. Switching puts that preset in the game's
`truekeys.ini`; Save also updates the preset in use. The **Settings** tab manages your presets
and has backups, mouse and timing options, and the switch for the run log. The app keeps its own
files (settings, presets, backups) in a `truekeys-data` folder beside the program and nowhere else:
move or copy the two together. On Linux, the global hotkeys need X11 or XWayland (games under Wine
use XWayland).

### PengVIn

[PengVIn](https://github.com/lobomfz/PengVIn) runs the game on Linux without Wine. The Linux
installer sets truekeys up for it when you tick **I use PengVIn** (without a window:
`--install <game folder> --pengvin`). It is off unless you pick it, and an update keeps your choice;
untick it (`--no-pengvin`) to take it out again. That adds two things, and **Uninstall** takes both
back:

- `vcruntime140_1.dll` in the game folder: a second copy of truekeys, with the game's own file kept
  as `vcruntime140_1_original.dll`. PengVIn serves the FidelityFX loader itself while its FSR 4 is
  on and never loads the file; this one it always loads. On other hosts it only passes calls on.
- `keyboard_mouse = false` under `[input]` and `key_prompts = false` under `[dev.rico]` in
  `~/.config/PengVIn/config.toml`. PengVIn's own keyboard and mouse mode changes the same places in
  the game's code, so only one of the two can be on. If it is on, truekeys stays off and says so in
  `truekeys.log` (written in that case even with logging off). With another settings file
  (`--config`) or a profile that switches it on, set the two lines there yourself.

PengVIn sends no window messages, so truekeys reads the mouse from the display server (Wayland, or
X11). PengVIn keeps the pointer hidden and locked to the window, so menus and the map show no
arrow: the item under truekeys' own pointer lights up as you move. PengVIn's keys for letting go of
the mouse, F2 and the key left of 1, still work.

On a German QWERTZ keyboard, if pressing Y triggers the binding for Z and vice versa, turn on
**Swap Y and Z in PengVIn prompts** in **Settings** and click **Save** on **Bindings**
(`pengvin_swap_yz_prompts = on` under `[options]` in `truekeys.ini`). Keep binding actions to the
letters PengVIn reports. This changes only the in-game key labels for this preset on PengVIn.
For example, a radar bound to Z will show Y. The option is off by default.

### CNF

CNF (`cnf.exe`, build `cnf-ee424ca0e9`) answers the game's FidelityFX loader itself and never maps
`amd_fidelityfx_loader_xbox.dll`, so the stand-in in the game folder is never loaded. It does load
`avrt.dll` from its own `bin\` folder first. A build made for it takes that place: every `avrt`
call goes on to Windows' own, it waits until CNF has mapped the game, then starts truekeys at the
game's entry point.

Take `avrt.dll` from the release and copy it to `<CNF>\bin\avrt.dll`. To build it yourself:

```sh
cargo build --release -p truekeys-runtime --features cnf --target-dir target/cnf
```

Then copy `target\cnf\x86_64-pc-windows-msvc\release\truekeys_runtime.dll` to `<CNF>\bin\avrt.dll`.
It writes its own start log to `bin\truekeys-cnf.log` and stays off when `CNF_NO_TRUEKEYS=1` is
set; delete `bin\avrt.dll` to remove it. truekeys itself stays installed in the game folder as
usual.

### VODKA

[VODKA](https://github.com/skuza-oss/vodka) has a keyboard and mouse mode of its own (a pretend
controller from your keys, mouse look, its own key prompts). It changes the same places in the game
as truekeys, so the two fight. Tick **I use VODKA** in the installer (without a window:
`--install <game folder> --vodka`) to switch VODKA's mode off. It is off unless you pick it, and
an update keeps your choice; untick it (`--no-vodka`) to take it out again. That does two things,
and **Uninstall** reverts the changes in the game folder.

- `Enabled = 0` in `bindings.ini` in the game folder, which is where VODKA keeps its bindings. Only
  that one line changes, with a comment holding the line that was there.
- `vodka = on` in `truekeys.ini`. With it, truekeys checks the bindings file VODKA really uses each
  time the game starts (VODKA's launcher passes it to the game; with another launcher, the one beside
  VODKA's exe or in its data folder). For direct launches of vodka.exe or vodka-continued.exe,
  truekeys checks the folder above a bin directory first. It only edits an existing, recognized
  VODKA profile. For a minimal or relocated profile, set LARP_MNK_BINDINGS explicitly.
  If you picked another bindings file
  in VODKA's launcher, or switched VODKA's mode back on in its menu, truekeys switches it off there
  and shows a note in the game asking you to restart once.

**If truekeys changed a bindings file outside the game folder**, restore it before uninstalling.
Untick **I use VODKA** and reinstall (`--install <game folder> --no-vodka`). Once that succeeds
and the game's `truekeys.ini` says `vodka = off`, start the game once with the same launcher
and profile. The plug-in must load and find its restore comment in that same file. It skips this
check when the launcher sets `LARP_MNK=0` or uses Mousse keys or pad mode. Confirm that the
original setting is back in the external file, then close the game and uninstall.

Your keys stay in `truekeys.ini`. Don't point VODKA's bindings file setting at `truekeys.ini`: the
two files look alike but mean different things, and VODKA stops with an error such as
`bindings.ini line 95: invalid key: Unsupported key binding: PING`.

Without the option, `truekeys-run<N>.log` says when VODKA's mode is on.

### Antivirus warnings

The installer isn't code-signed yet, and a plug-in that stands in for a game DLL, patches the game's
code and reads the keyboard looks a lot like malware to automatic scanners, so a few engines may
flag it (generic names such as `W32.Malware.…` or `Wacatac…!ml`). On Windows the plug-in ships as
its own file (`truekeys.dll`, the one the installer puts in the game folder) rather than hidden
inside the installer, so each can be checked on its own. Each release lists every file's SHA-256 so
you can check yours on [VirusTotal](https://www.virustotal.com). Everything is built from the source
in this repository ([Build](#build)); you can build it yourself.

Some scan bots also run public YARA rules. Rules that match truekeys and why: `ProgramLanguage_Rust`
and `TTP_lang_rust` (it's written in Rust), `DontDoThatNoReally` (credit-card-number patterns that
match the digit table every Rust program uses to print numbers), `WaterBug_ComRat` (a count of one
common x64 instruction pattern, met by the installer's GUI library).

## What it is

Each key sends the game's **own control actions** for the player's current state (on foot, in
each kind of vehicle, in menus) instead of pretending to be a controller. The mouse turns the
camera inside the game's own camera update and works the menus, the map, the weapon wheel and the
lockpick minigames, and button prompts show keycaps instead of controller buttons.

Nothing from the game is included, and the game's exe isn't changed: the installer puts truekeys
next to **your own copy** of the game (`game.exe`, the supported build below), and your host runs
the game as it always has.

## Supported build

| File | SHA-256 |
|---|---|
| `game.exe` | `e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993` |

The runtime uses fixed code addresses of this build. The installer refuses any other.

## What you need

- Your own copy of the supported `game.exe`.
- A host that runs it on PC, loads the DLLs the game ships beside its exe (larp, larp-amd and
  whiplash do) and delivers raw mouse input (`WM_INPUT`) to the game's window; or
  [PengVIn](#pengvin).

Nothing about the host needs changing. truekeys ignores the controller input the host makes from
your keyboard and mouse, so keys only do what `truekeys.ini` says. A controller still works: use
it and it has the game until you touch the keyboard or mouse again (`host_pad = auto` in
`truekeys.ini`, see [Using it](#using-it)).

## Build

Requirements: [rustup](https://rustup.rs) (the toolchain and Windows target in
`rust-toolchain.toml` install themselves), Python 3 with Pillow, and for the Windows installer
from Linux [cargo-xwin](https://github.com/rust-cross/cargo-xwin).

```sh
cargo build --release -p truekeys-runtime --features asi --target-dir target/asi           # optional ASI, rename truekeys_runtime.dll to truekeys.asi
cargo build --release -p truekeys-runtime --features standin --target-dir target/standin   # the DLL the installer puts in
cargo build --release -p truekeys-runtime --features pengvin --target-dir target/pengvin   # the one for PengVIn (Linux installer)
cargo build --release -p truekeys-runtime --features cnf --target-dir target/cnf           # the CNF host's bin\avrt.dll
python3 tools/build_icon_library.py                                                        # out/input_icons_truekeys.gfx
cd installer
cargo build --release --target x86_64-unknown-linux-gnu                                    # the Linux installer
cargo xwin build --release --target x86_64-pc-windows-msvc                                 # the Windows installer
cd ..
python3 tools/package_release.py                                                           # out/release: the Windows zip, the Linux installer, SHA-256s
```

The installers carry the icon library and the ini, and the Linux one the DLL too (the Windows one
reads `truekeys.dll` from beside itself and checks its SHA-256), so build those first. Tests:
`cargo test --target x86_64-unknown-linux-gnu -p truekeys-host -p truekeys-controls -p truekeys-runtime`, in
`installer/` `cargo test --target x86_64-unknown-linux-gnu`, and
`python3 -m unittest discover -s patcher` (use your host triple). After a change to
`config/truekeys.ini` is committed, run `tools/previous_defaults.py` so updates recognise the old default.

<details>
<summary><b>The older way: a patched copy of the exe</b></summary>

&nbsp;

`patcher/truekeys_patch.py /path/to/game.exe` (after `cargo build --release`) links the runtime
into a copy, `game_truekeys.exe`, next to the original, with the icon library and `truekeys.ini`.
The copy's hash differs from the original's, so hosts that know builds by hash need to be told
it's a patched copy (for larp-amd: `patches/`). The installer needs none of that; it also removes
these copies on Uninstall.

</details>

## Using it

### Live bindings

Run the editor and runtime from the same build. Open **Bindings** for the game folder containing
`truekeys.ini`. **Follow game** selects the active layout, including vehicle types, aiming and the
map. Lockpicking follows the game even without a custom `[minigame]` section. Radio and
conversation controls appear over the current on-foot or vehicle bindings. Selecting a layout
or editing a key turns following off. Check **Follow game** to resume.
**Follow game** starts on. **Highlight keys** starts off. Enable it separately to show keyboard,
mouse and wheel input in teal. This includes unbound keys while the game has focus. **Live** indicates a recent update from the focused game.

During a long load, the game can stop sending input updates. After the first status report,
the Windows editor checks a separate session marker held by the runtime. The native Linux
editor checks the PengVIn process ID and start time through /proc. While that session
is still present, the editor shows **Game running** and **Waiting for game**, clears stale
highlights and keeps native key changes queued. Live updates resume automatically.
Older plugins and the Linux editor paired with a Windows runtime under Wine use the
15-second status timeout. For the loading check under Wine, use the Windows editor in
the same prefix.

| Host | Which build to use |
| --- | --- |
| LMB with a native ASI loader | Windows editor and matching `mods/truekeys.asi` |
| VODKA and other Windows DLL hosts | Windows editor and its matching `truekeys.dll`. Follow the VODKA setup above where applicable. |
| PengVIn | Linux editor with **I use PengVIn** selected when installing or updating |
| Wine or Proton | Linux editor with access to the same game folder and shared memory, or Windows editor in the same Wine prefix |
| Older patched copies | Rebuild the patched copy with this runtime and use the matching editor |

The plugin advertises a session identifier in `truekeys-status.txt`. No key data is added to
that file. Windows uses a named mapping. Linux uses a private temporary page in `/dev/shm` for
the same user. Wine needs its usual Z: mapping to access that directory from the Linux editor.
Containers or sandboxes with separate shared memory namespaces cannot use this connection.
Highlights clear when the game loses focus. Windows editors viewing the same game can choose
**Highlight keys** independently. A layout-only window gets no key highlights and cannot keep
another window’s request alive. The game tracks up to eight simultaneous highlight requests.
Closing a window releases its request. If it stops responding, the request expires after 750 ms.
The Windows and Linux pages also expire independently. On Linux, reopening the editor after
a crash reconnects to the running game automatically.
Other processes running as the same user are not isolated from this data.

If the controls are absent, check that the game is running, the selected folder is correct and
both programs are from this build. Normal manual editing still works with older runtimes.

### Controls and settings

- **Bindings:** `truekeys.ini` next to the game. Saved changes apply within a second while the
  game runs, except `[native]` lines: change those on the in-game page or with the game closed. The file documents its own
  format: besides plain actions a key can carry `tap:` / `tap(from-to):` (timed taps), `toggle:`
  (on until pressed again), `key:` (acts as another key), `layer:` (a section in front while it is
  held or toggled), `level:` (steps the trigger pressure) and `weapon:` (weapon slots).
- **Logs** next to the game, only with `log = on` in `[options]` (off by default; the app's
  Settings tab has the switch): `truekeys.log` (start-up, icon library, prompt keycaps, one file
  replaced each run), `truekeys-run<N>.log` (bindings read, states, key presses; the newest 10 are
  kept) and `truekeys-bindings-dump.tsv` (the game's own binding table). With logging off,
  `truekeys.log` only appears when truekeys can't start at all, saying why.
  `truekeys-status.txt` is always there: one small file saying whether truekeys read
  `truekeys.ini` with problems, replaced each time (the app checks it after a save).
- **Controller** (`host_pad = auto`, the default): press a button on a controller, or push a
  trigger or stick far, and the controller has the game: its buttons do what they do without
  truekeys, the camera behaves as the game has it, and new prompts show its buttons (a PlayStation
  controller's, when Windows shows one connected: with an Xbox pad plugged in as well, or the
  controller hidden behind a remapper, the pictures can be the other kind's). Any key, mouse
  button or wheel notch, or moving the mouse, gives the game back to the keyboard and mouse. The
  press that changes the device may not count yet, and it is one device at a time: a key and a
  controller button don't work together. Nothing is unhooked for this: the native keys' binding
  lists get their controller sources back in place, and the keys again afterwards.
  `host_pad = ignore` never lets a controller through; `keep` always lets the host's pad through
  (for hosts with a native keyboard mode), but leaves the native keys' actions off its buttons.
- **Mouse** (`[mouse]`): `camera = native` (the default) puts the mouse straight into the cameras'
  own look input, 1:1 with no stick and no lag; `direct`, `look` and `off` are the other ways.
  `sensitivity`, with `aim_sensitivity` (right mouse held) and `vehicle_sensitivity` on top,
  `vertical_sensitivity` and `invert_y`; scopes turn slower by their field of view (`zoom_scale`).
  In vehicles the camera stays where the mouse leaves it by default (`vehicle_auto_center = off`).
  Use `on` for the game's own swing back behind the vehicle. With `auto` the camera stays put while
  aiming or firing. The game can center it again once the mouse has been still and both aim and
  fire have been released for 1.5 s.
  While the weapon wheel is held (Tab) the mouse points at a slot (`wheel_sensitivity`).
- **Weapon slots:** 1-6 pick a weapon class (1 unarmed, 2 melee, 3 sidearms, 4 binoculars /
  flashlight / fishing rod, 5 long guns, 6 other firearms / throwables); pressing it again goes to
  that class's next item. The wheel goes through the weapons, gadgets left out; through a scope or
  binoculars it zooms instead.
- **Trigger pressure:** some things read how far a controller's trigger is pulled (gym reps, the
  safe drill, revving). **Tap Alt** to open the pressure meter, move the mouse up / down to set
  0-100%, and tap Alt again to close it; or hold Alt to adjust only while held. The level stays
  where you leave it. For gym reps: hold both mouse buttons to lift, tap Alt, move the mouse slowly
  down to lower the weight, then back up for the next rep without letting go of the buttons. At the
  safe drill, which wants a different pressure on each trigger, the meter opens by itself and splits in two:
  hold both mouse buttons, move the mouse up / down for the left gauge and sideways for the right
  one, as the pictures in the gauges show.
  (Anywhere else, moving the mouse sideways with both buttons held splits it too.) The key,
  the mouse travel and the affected actions are `pressure_key`, `pressure_counts` and
  `pressure_actions`; `pressure_note = off` hides the reminder shown on loading in.
  To move the meter to the upper left and make it smaller, add `pressure_meter_compact = on`
  under `[options]`. Leave it out or set it to `off` to keep the original centered meter.
- **Vehicles:** W accelerates at the trigger pressure, 100% unless changed: if a car crawls or
  won't move, raise the meter. For a rev prompt, set the level the engine should hold, then hold W. Q
  opens and closes the vehicle / radio menu, which the mouse works. Motorbike and bicycle lean still
  use the pad's left stick (`Num8` / `Num5`): the game leans only from the stick, a known gap.
- **Optional car acceleration:** set `car_throttle_enabled = on` in `[options]` for a
  gradual start. Hold the accelerator to go from 20% to 100% of the current pressure over
  four seconds. At 50% pressure that gives 10% to 50% throttle. Release for zero throttle.
  A quick second press can start partway up the ramp. The ramp settles back to its
  starting level while coasting or toward zero while braking.
  Set `car_throttle_start` and `car_throttle_end` in percent, and `car_throttle_time` and
  `car_throttle_decay` in seconds. An empty decay uses the ramp time. This applies to
  held `*level` car accelerator actions with `host_pad = auto` or `ignore`.
- **Unarmed:** hold **R** to grab someone and press **J** to let go. The v0.6.3 default used
  R for both. To change J, search for **Melee grapple release** in Bindings. Close the game
  before editing the key directly in `[native]`.
- With a firearm in hand, tap the reload key (R by default) to reload. Hold it
  past the configured `hold_ms` threshold for a melee strike. A visible action
  prompt keeps its own timing. This only affects a shared reload and melee key.
- **Aircraft** use W / S for throttle, A / D for the rudder and Num4 / Num6 for roll.
  In planes, set `[mouse] plane_steer = on` for mouse pitch and rudder. Adjust
  `plane_sensitivity` and `invert_y` as needed. Hold `[options] plane_look_key`
  (middle mouse by default) to look around, then release to steer again.
- **Minigames:** while a lockpick minigame is open (slim jim, hotwire) the mouse is the right
  stick and W A S D the left one; a `[minigame]` section goes in front for other keys. The snap gun
  has one stick, on the mouse: move it to find the direction the lock wants, left click pulls the
  trigger. Guiding the camera cable at the safe: W / S push and pull, the mouse sideways bends it
  (`wheel_sensitivity`). In the JoySystem arcade games: Bang for Buck (hunter), the mouse moves
  the crosshair (left click shoots, right click reloads, Q / Tab change weapon); with
  `arcade_aim_mode = position` (the default) the crosshair goes as far as the mouse went, catching
  up in about `arcade_aim_smoothing` ms. Street Trash 3 (survivor), Time Jackers (twinshooter) and
  Tenebrae Lux are twin-stick shooters: the mouse points the right stick, which stays where it was
  left, and holding `arcade_fire_key` (left click) shoots (Street Trash 3: Shift sprints, C uses
  the medkit, Space picks up). `arcade_aim_sensitivity` tunes the aim if it doesn't feel right
  (`vertical_sensitivity` scales its vertical axis).
- **Door and safe keypads** use your walking keys to select a digit and Space by default to
  press it. To change just one direction, set `keypad_up`, `keypad_down`, `keypad_left` or
  `keypad_right` in `[options]` to a keyboard key name. Set it to `auto` to follow walking
  again. Restart the game after changing these keys.
- **Phone.** Open the phone (N by default), point and left-click to pick an item.
  The wheel scrolls the page and leaves the selection alone. Stop a fast scroll by
  clicking the visible row. Use the arrow keys and your menu accept key to navigate
  with the keyboard. In a call, the mouse still controls the camera.
  The pointer needs a supported phone UI and mouse camera input. To turn it off,
  set `phone_touch = off` in `[mouse]` and restart. A positive
  `phone_navigation_sensitivity` keeps the existing motion-to-focus mode.
  `phone_scroll_strength` controls scrolling speed. Set it to 0 to use your
  `[menu]` wheel bindings directly. Custom wheel shortcuts keep their bindings.
- **Photo Studio:** pan with your walking keys. The I/J/K/L light controls and the
  secondary tab keys for zoom stay available. A binding or an empty entry in `[photo]` takes
  precedence over an inherited direction.
- **Nearby locations:** on foot, hold the radar key (Z by default) and use Q and Tab to
  cycle through locations. Scrolling over a selected card won't switch weapons with the
  default bindings.
  To use the wheel instead, close the game and edit `truekeys.ini`. In `[native]`, remove
  just `POI_CYCLE_NEXT` from Q and `POI_CYCLE_PREV` from Tab. Keep the other actions on
  both lines. Leave the on-foot weapon wheel bindings in place and add this section at
  the end of the file. The wheel selects the first location and cycles through the cards
  until you release the radar key.

  ```ini
  [quick_nav : -]
  WheelUp = POI_CYCLE_PREV
  WheelDown = POI_CYCLE_NEXT
  ```

- **Key Bindings in the pause menu:** what it shows is what `truekeys.ini` says, so the page, the app
  and a text editor can be used in turn. The defaults follow the keyboard: on AZERTY, restoring
  every key gives Z Q S D. If the row isn't there (another mod changed that list), the same page is
  a set of tabs at the end of the game's Settings.
- **Menus with the mouse:** the item under the mouse gets the focus, a click picks it (only over
  an item), and the wheel moves up and down. On the map, a click sets a waypoint, a drag moves the
  map, the middle button adds a marker and the side buttons switch tabs. The cursor stays in the
  game's window while the game is in front; Alt+Tab lets it go (`confine_cursor`).
- **Another mod's window over the game** (an editor, a mod menu): set `overlay_key` in `[options]`
  (no key by default) and press it. The mouse cursor comes out and moves freely, and no key or
  click reaches the game until you press it again.
- **Settings with the mouse:** click `<` or `>` on a row to change its value (hold to repeat),
  drag along a 1-10 bar to set it, and drag the scrollbar right of the list to scroll. These send
  the native Left / Right keys, so they work wherever the arrow keys do.
- **F11 / F8** (for finding things out): F11 writes `truekeys-dump-<n>.txt` (the game's controls by
  input context, the camera, the inventory), the menus' focus trees (`truekeys-menu-tree-<n>.txt`)
  and an `INPUT_` name scan (`truekeys-names-<n>.txt`); F8 starts and stops an input recording,
  `truekeys-timeline-<n>.txt`. Notes behind these: [docs/research](docs/research/native-input-notes.md).
- **Fishing:** Scroll down (toward you) to reel in and up to pay out. Each notch turns the
  reel input by 30° while luring and 90° after a successful hook. Left Alt can temporarily
  select the faster rate. Both reel prompts show the scroll-wheel icon. While a fish is on the
  line, A / D steer it (the "Control" prompt).

### Default controls

Every layout is also on the [interactive control map](https://fivenine.github.io/truekeys/). Click a state to open its layout:

<details>
<summary><b>On foot</b></summary>
<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/foot-dark.png">
  <img alt="On foot: keyboard and mouse bindings" src="docs/img/foot-light.png" width="100%">
</picture>
</p>
</details>

<details>
<summary><b>Aiming (right mouse held)</b></summary>
<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/aim-dark.png">
  <img alt="Aiming (right mouse held): keyboard and mouse bindings" src="docs/img/aim-light.png" width="100%">
</picture>
</p>
</details>

<details>
<summary><b>Weapon wheel (Tab held)</b></summary>
<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/wheel-dark.png">
  <img alt="Weapon wheel (Tab held): keyboard and mouse bindings" src="docs/img/wheel-light.png" width="100%">
</picture>
</p>
</details>

<details>
<summary><b>Car & motorbike</b></summary>

In a car equipped with nitrous, hold the throttle and press **B**
(`VEH_CAR_BOOST`) to boost. **G** (`VEH_HORN`) sounds the horn even under
throttle. Both follow your bindings. If boost is unbound or shares a key with
the horn in the car controls, the game keeps its shared control.
<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/car-dark.png">
  <img alt="Car & motorbike: keyboard and mouse bindings" src="docs/img/car-light.png" width="100%">
</picture>
</p>
</details>

<details>
<summary><b>Radio menu</b> (Q in a car)</summary>
<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/radio-dark.png">
  <img alt="Radio menu (Q in a car): keyboard and mouse bindings" src="docs/img/radio-light.png" width="100%">
</picture>
</p>
</details>

<details>
<summary><b>Bicycle</b></summary>
<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/bicycle-dark.png">
  <img alt="Bicycle: keyboard and mouse bindings" src="docs/img/bicycle-light.png" width="100%">
</picture>
</p>
</details>

<details>
<summary><b>Boat</b></summary>
<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/boat-dark.png">
  <img alt="Boat: keyboard and mouse bindings" src="docs/img/boat-light.png" width="100%">
</picture>
</p>
</details>

<details>
<summary><b>Helicopter & plane</b></summary>
<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/air-dark.png">
  <img alt="Helicopter & plane: keyboard and mouse bindings" src="docs/img/air-light.png" width="100%">
</picture>
</p>

**Flying without a numpad.** In **Bindings**, select **Plane** or **Helicopter**. Use the
on-screen keypad even if your keyboard has none. Check that I, K, J and L are free here
and that the four numbered keys below still show pitch and roll. If you have remapped
any of them, check your bindings first. Moving onto an occupied key swaps its other actions.

Click **Num8**, choose **Move to another key…** and press **I**. Repeat for **Num5 → K**,
**Num4 → J** and **Num6 → L**. Check the changes and save. Each move has its own Undo.
Repeat on the other aircraft page if you want both.

To edit `truekeys.ini` directly, find `[plane : vehicle]` for planes or
`[heli : vehicle]` for helicopters and replace only those four default lines.

```ini
Num8 =
I = @PITCH_DOWN
Num5 =
K = @PITCH_UP
Num4 =
J = @ROLL_LEFT
Num6 =
L = @ROLL_RIGHT
```

Leave the old keys with empty values. Otherwise the aircraft inherit the lean controls
on `Num8` and `Num5` from `[vehicle]`. This changes only pitch and roll. Target selection on
`Num7` and `Num9` is separate.

</details>

<details>
<summary><b>Parachute</b></summary>
<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/parachute-dark.png">
  <img alt="Parachute: keyboard and mouse bindings" src="docs/img/parachute-light.png" width="100%">
</picture>
</p>
</details>

<details>
<summary><b>Lockpicking minigames</b></summary>
<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/lockpick-dark.png">
  <img alt="Lockpicking minigames: keyboard and mouse bindings" src="docs/img/lockpick-light.png" width="100%">
</picture>
</p>
</details>

<details>
<summary><b>Menus & map</b></summary>
<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/menu-dark.png">
  <img alt="Menus & map: keyboard and mouse bindings" src="docs/img/menu-light.png" width="100%">
</picture>
</p>
</details>

## Troubleshooting

Click a problem to open it. When asking for help, switch the log on first (Settings tab, or
`log = on` in `truekeys.ini`), play until it happens, then include `truekeys.log`, the newest
`truekeys-run<N>.log` and your host's log from the start of the run.

<details>
<summary><b>Installed, but nothing changes in the game (no <code>truekeys-status.txt</code> next to it)</b></summary>

&nbsp;

**Cause.** truekeys isn't in place, or the game was started from another folder.

**Fix.** Run the installer on the folder the host starts the game from and check it says
*installed and up to date*. Verifying or updating the game's files puts the game's own
`amd_fidelityfx_loader_xbox.dll` back; install again afterwards.

</details>

<details>
<summary><b>I used the older patched exe (<code>game_truekeys.exe</code>) before</b></summary>

&nbsp;

Start the game's own exe again, and take out what the older way needed: `LARP_RETAIL_EXE`,
`LARP_CONTROLS=native` and the larp-amd patch aren't needed any more (keep `LARP_CONTROLS` on
anything but `pad`). The installer's **Uninstall** removes the old copy; if it finds one, truekeys
stays off inside it so the two never run at once.

</details>

<details>
<summary><b>Keys do two things at once (a key also presses a controller button)</b></summary>

&nbsp;

**Cause.** `host_pad = keep` in `truekeys.ini`, so the host's own keyboard-to-controller mapping
counts too.

**Fix.** Set `host_pad = auto` (the default): the host's pad input is dropped while you use the
keyboard and mouse, and a controller still works when you pick it up. `host_pad = ignore` drops it
always.

</details>

<details>
<summary><b>The controller does nothing, or only its sticks work</b></summary>

&nbsp;

**Cause.** `host_pad = ignore` or `keep` in `truekeys.ini` (an ini from before `auto`): `ignore`
drops the controller, and with `keep` the native keys still have its buttons' actions. Or the
input update hook isn't in (`truekeys-run<N>.log` then has a `DEVICE host_pad = auto needs ...`
line).

**Fix.** Set `host_pad = auto`. The log says `DEVICE controller in use` when a controller takes
over and `DEVICE keyboard and mouse in use` when the keys do.

</details>

<details>
<summary><b>The mouse doesn't turn the camera</b></summary>

&nbsp;

**Cause.** truekeys reads raw mouse input (`WM_INPUT`) from the game's window, and the host isn't
delivering it. `truekeys-run<N>.log` then says *no WM_INPUT has reached the mod's window hook*.

**Fix.** Use the host's keyboard & mouse mode (larp-amd: the default, or `LARP_CONTROLS=mnk`; not
`pad`), and click into the game window once so it captures the mouse.

</details>

<details>
<summary><b>PengVIn: nothing changes in the game, or the mouse does nothing</b></summary>

&nbsp;

**Cause.** Either truekeys isn't set up for PengVIn, PengVIn's own keyboard mode is still on, or
truekeys found no display connection to read the mouse from.

**Fix.** Run the installer with **I use PengVIn** ticked. If `truekeys.log` says *PengVIn's
own keyboard and mouse mode is on*, see [PengVIn](#pengvin) for the two settings. In
`truekeys-run<N>.log`, *MOUSE listening: …* says where the mouse comes from; *not listening* says
why it doesn't.

</details>

<details>
<summary><b>The car camera swings back behind the car, or the mouse turns too fast or slow</b></summary>

&nbsp;

**Cause.** The game can turn the camera back behind a vehicle when `vehicle_auto_center` is set
to `on` or `auto`. Mouse speed depends on the sensitivity settings.

**Fix.** In `[mouse]` in `truekeys.ini`, use `vehicle_auto_center = off` to keep the camera where
you leave it. Use `auto` to pause centering while aiming or firing and for 1.5 s after the last
mouse movement or release, whichever comes last. `sensitivity` sets the overall speed.
`aim_sensitivity`, `vehicle_sensitivity` and `vertical_sensitivity` multiply it. Saved changes
apply at once.

</details>

<details>
<summary><b>Prompts show controller buttons, or two kinds of keycaps</b></summary>

&nbsp;

**Cause.** The host replaces the prompts itself, or truekeys didn't find its icon library.

**Fix.** Switch the host's own prompt replacement off (larp-amd: `LARP_PROMPTS=xbox`), and check
that `input_icons_truekeys.gfx` is next to the game's exe. `truekeys.log` says
*library: … loaded* when it found it.

</details>

<details>
<summary><b>The installer says "No supported game exe in this folder"</b></summary>

&nbsp;

**Cause.** The folder has no exe, or your `game.exe` is a different version.

**Fix.** Pick the folder with the game's `.exe`. Only the build with the SHA-256 under
[Supported build](#supported-build) works.

</details>

<details>
<summary><b>A new control from an update does nothing (e.g. Q for the radio menu)</b></summary>

&nbsp;

**Cause.** Your `truekeys.ini` is from before the update, and the update didn't upgrade it (older
patchers kept an existing file as it was).

**Fix.** Run the installer and press **Update** (or **Reinstall**): it upgrades your file and keeps
your own changes, and says which. Without the installer:

```sh
python3 patcher/ini_upgrade.py /path/to/game/truekeys.ini
```

It prints which of your changes it kept; `--dry-run` only shows that. The old file stays next to it
as `truekeys.ini.before-<n>`.

</details>

## How it works

- **App** (`installer/`, egui; `truekeys.exe` / `truekeys`). Install tab: finds the game exe by SHA-256, keeps the game's FidelityFX
  loader under another name and puts the runtime in its place (built with `--features standin`: a
  DLL whose entry starts truekeys and whose five exports jump to the original's), writes the icon
  library, writes or upgrades `truekeys.ini`. On Windows it reads the runtime from `truekeys.dll`
  beside itself (checked by SHA-256), hashes with the system's SHA-256 (CNG) and draws its window
  with the system's fonts, so it carries no other program, hash code or font data of its own; the
  Linux app is one file with everything inside. Bindings tab (`installer/src/editor/`, the editor
  logic, and `installer/src/ui/`): keeps `truekeys.ini` as its lines, so edits change only the lines
  they touch and comments, order and line endings stay; shows what each key does per player state
  (sections, their parents and `[native]`); checks the file the way the runtime's parser does.
  Saving (`installer/src/app/engine.rs`) backs up, writes atomically, holds `[native]` changes back
  while the game runs and reads `truekeys-status.txt` to see the file taken, putting the old one
  back if truekeys reports problem lines.
- **Stand-in start-up** (`crates/runtime/src/standin.rs`): the host maps the game's DLLs and calls
  their entry before the game's own; truekeys' entry checks the image is the supported build
  (header time stamp and size) and starts the plug-in there, before any game code runs.
- **Runtime** (`crates/runtime`, a freestanding DLL): finds the Windows functions
  it needs through the game's import table and the loaded system modules, serves the icon
  library to every UI movie that asks for the game's own, swaps controller icons in prompts for
  the keycaps of the keys bound to them, and starts the controls.
- **Controls** (`crates/controls`): per frame (from the game's pad update) reads the keys, works out
  the player's state, and hands the bound actions' values to the game's action readers. Most
  keys are native bindings: the game's own keyboard device is attached to the player's controls
  and each action gets the key as its source, so the game itself decides what is active. The rest
  goes through the game's own functions, reached by redirected call sites (and one UI vtable slot)
  checked against the supported build: the cameras' look input (`camera.rs`), the menus' focus, Settings controls and hover
  (`menu.rs`), the world map's camera (`worldmap.rs`), weapon slots through the game's equip
  function (`weapons.rs`), the key page in the pause menu (`keymenu/`; `rebind/` works out which lines
  of `truekeys.ini` a function's key is on and moves them), the pressure meter as a small movie of our own on the game's UI (`ui.rs`,
  `meter.rs`), the note in the game's help text box (`toast.rs`), and the action readers and pad
  writers (`hooks.rs`).
- **Host layer** (`crates/host`): Windows plumbing without a C runtime: allocator, files, log,
  checked call-site redirects. On PengVIn (`native.rs`; told by the missing Windows module list) the
  functions come through the game's own `GetProcAddress`, the few it doesn't have are ours on the C
  library in the process, and the mouse is read on PengVIn's own Wayland connection with an event
  queue of ours, or from X11 raw events.
- **Icon library** (`tools/build_icon_library.py`): written from scratch (SWF / Scaleform GFx
  tags, AVM2 bytecode) with the pictures in `assets/`; only the class names the game looks icons
  up by come from the game.

## Layout

```
crates/host       Windows plumbing (no_std)
crates/controls   the controls
crates/runtime    the runtime (keycaps, start-up); with --features standin, the DLL the installer puts in
                  (--features pengvin: the one for PengVIn)
installer/        the app: installer and bindings editor (Windows and Linux)
patcher/          the older patcher, ini_upgrade.py (brings an old truekeys.ini up to date)
tools/            build_icon_library.py, previous_defaults.py (config/previous from git), package_release.py
assets/keycaps    keycap and stick pictures (glyphs.bin = keycap order)
assets/kenney     Kenney "Input Prompts" pictures used for controller buttons
config/           default truekeys.ini; previous/: every earlier default (for the upgrade)
docs/             the control map page (GitHub Pages) and the README images
docs/research     notes on the game's control system, Ghidra scripts
data/actions.tsv  the game's action table: index, name hash, name (where used)
patches/          larp-amd changes only the older patched exe needs
```

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) first: native keyboard & mouse only (never controller
input), and one key per function. AI agents: [AGENTS.md](AGENTS.md).

## License

[GNU General Public License v3.0](LICENSE) for everything except the third-party content listed in
[THIRD-PARTY.md](THIRD-PARTY.md). You can use, change and share truekeys, but if you pass on a copy or
a changed version, it has to stay under the GPL, with its source available.

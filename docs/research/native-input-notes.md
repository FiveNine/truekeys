# Research notes: weapons, menus, map, camera

Notes behind the weapon slots, the menu hover, the map extras and the F11 / F8 tools. The research
and the first versions are Night6767's; truekeys rebuilt them in its own crates. Addresses are for
the supported build (see the README), from the preferred image base `0x140000000`. Every function
the plug-in calls or hooks is checked against its first bytes before anything is placed.

Ghidra scripts used for this (decompile a list of addresses, trace callers, read a vtable):
[ghidra-scripts.txt](ghidra-scripts.txt).

## Control system

- `0x149AB1BC0`: the keyboard / mouse device (input registry slot 0, vtable `0x1465F2100`).
  `0x140A75A50 (device, &state, source, &flags, value)` is its set-source function, which sends an
  event to the control system when a value changes.
- `0x14AB77B90`: the control system (vtable `0x1465B4A10`). `+0x44` control count, `+0x48` the
  controls (0x160 bytes each, `+0x128` the name hash, `+0x04 / +0x08` its mappings), `+0x2F0` the
  per-source records (groups of 0x790 bytes: 16 control bytes, then 16 records of 0x78 bytes;
  `+0x0C / +0x10` and `+0x1C / +0x20` the mapping lists).
- Mappings: `+0x00` class, `+0x08` owner (the input context), `+0x10` source set (`+0x04` count,
  `+0x08` 12-byte entries `{source, second source (0xF000 none), mode}`), `+0x18` control index,
  `+0x1C` state, `+0x41` active. Classes (vtable RVAs): plain `0x65B4C80` (0x60 bytes), stages
  `0x65B4E00` (0x78), threshold `0x65B4F20` (0x50).
- Source sets are shared between mappings: growing one in place corrupts its neighbours (caught with
  a hardware write watch). Always give a mapping a copy of its own.
- Input listeners (prompts and the like) are filed by input source: `0x14097CC80 (registry, listener)`
  asks `0x1452466E0` for the sources of each of the listener's actions and adds the listener to
  that source's list (`registry + 0x140`, a map; `+0x118 / +0x120` all listeners). `0x1406F9820`
  walks every list each frame. Change an action's sources while listeners are filed and one is
  still under the old source when it goes: the next walk calls into a dead object (a null vtable
  at `0x140613B56`). That is the crash of handing the bindings to another device in mid-game.
  The game's own way out is the byte `0x14AB7B151`: its control update `0x142232FF0` clears it
  (`0x142232C80`), sets it when it applies a queued binding change (`0x141C82242`, together with
  `0x14AB7B152`), then runs the input update; while it is set, `0x14097C340` (from the registry's
  update `0x14097C000`) empties the map and files every listener again (`0x1456E1B90`). The
  routing-dirty mark (`control system + 0x2787`, cleared by `0x141509B80`) does not set it.
  A batch of source changes, including ATM amount keys, hidden mappings and
  `host_pad = auto` hand-offs, requests one refresh. After that, the plug-in repeats the
  request for up to 30 input updates. Once the routing is clear, at most one more follows.
  A keyboard attachment alone changes no source list and does not restart the counter.
  The input update hook, image bounds and registry check must all be valid to request
  a refresh. A failed check cancels the outstanding requests.
  Edit `[native]` only with the game closed. A change in `[foot]` can move the ATM amount
  keys while the game is running without changing any `[native]` setting.

## Weapons

- `0x1405332F0 (equipped, &guid, slot, &options) -> u32` equips an item. `equipped` = the player's
  ECS component 0x19 + 0x10. It runs for every ped, so a hook keeps to the player's own component.
  - `slot` must be 0 (the right hand). A holster slot (2) stows the item instead of drawing it.
  - `options` (48 bytes, as `0x144AA2F10` fills them): `+0x00` = `0x0000_0003_0000_0002`
    (animated equip), `+0x0D` = `0x0101`, `+0x20` = 0 for a guid equip. For unarmed it is
    `0xA2719263` with a zero guid.
  - Called at `0x140532BBD`, `0x140A4AB54`, `0x141463C01`.
- The player's ECS components (as `0x1451CADA0` finds them): the ped (`0x14AB56E38`), its id `+0x9C`
  (`& 0x3E0000 == 0x60000`), the table `0x14ABBEED8` with stride `0x14ABBEECC`, the u16 slot at
  `((id & 0x1FFFF) * stride + component) * 2`, and the pools at `0x14ABBEEE8` (16 bytes each: start, size).
- Inventory (component 0x26) `+0x18 -> +0x10`: a hash table (layout from `0x1454164A0`). `+0x60` has
  the group count (a power of two) and `+0x68` the groups. Each group is 0x190 bytes: 16 control bytes
  (bit 7 clear = used), then 16 entries `{guid lo, guid hi, item}`.
- Item `+0x78`: the equippable part (`0x140C59A70`).
  - `+0x28` is the definition: `+0x10` weapon info, `+0x40` archetype. Weapon info has `+0x20` the
    weapon hash, `+0x370` (and `+0x374`) the fire type: 2 on the pistol and the rifle, 1 on the
    binoculars (2026-12-18 dumps; 3-5 taken as other shots, projectiles and sprays, not seen yet).
    `+0x364` bit 1, noted earlier as the firearm flag, is clear on both guns (they have `0x0C00`
    there), and `+0x110` / `+0x118` (ammo types) are empty on them.
  - `+0x30` (else definition `+0x100`) is the slot config. It holds three slot tables at
    `+0x28 / +0x30 / +0x38`, each `+0x10 -> +0x14` count, `+0x18` u32 slots. Slot 0 is the right
    hand, 1 the left hand, 2-3 holsters, 4+ back / sling. The equip check is
    `0x141138570 -> 0x1411385C0 -> 0x1411385D0`.
- Hashes seen: binoculars `0x316C3F7E`, flashlight `0x44E775A3`, fishing rod `0x6260CDB7`, knife
  `0x7155CD2C`, handgun `0x32E2EB0A`.
- The `SELECT_WEAPON_*` actions are in the action table, but the console control set has no
  control for them. That's why the slots equip directly.
- Verified so far: melee, sidearms, gadgets. Still to check: shotguns, rifles, snipers, throwables.

## Menus

- The UI system: message handler `0x14583F9B0`, slot `+0x20` of the vtable at `0x14619E180`. The
  menus' per-frame input job is `0x140CAB350 (job)`, called at `0x140CAB155` and `0x1422B32D9`.
- Screen stack: UI system `+0x5C` depth, `+0x60` entries. Each entry has `+0x2C` count and `+0x30`
  focus wrappers `{object, u8 kind: 0 controller, 1 manager}`.
- Focus nodes:
  - Controller: children at `+0x60` (count `+0x68`), list flag `+0x1A8`, current item `+0x19C`,
    item request `+0x180 / +0x184`.
  - Manager: `+0x58` / `+0x60`, `+0x198`, `+0x190`, request `+0x178 / +0x17C`.
  - Both: `+0x30 -> +0x10` the widget, `+0x48 -> +0x20` active.
- Widgets: `+0x70` parent, `+0x148` flags (`0x400` hidden), `+0x153` / `+0x155` (visible: `+0x155`
  set). Children are at `+0x16C` / `+0x170`.
- Helpers:
  - bounds `0x14108ABF0 (widget, &rect)`
  - is_focusable `0x14232F250` (controller) / `0x142A295F0` (manager)
  - dyn list `0x1408E84E0`, list item id `0x142A2BC50 (list, index)`
  - set target `0x14232F300` / `0x142A28820 (node, &target, 3 / 2)`
  - process focus `0x14232E580` / `0x142A28670 (node, 3 / 2, 1)`
- Calling helpers on unchecked objects crashes the game:
  - bounds calls vtable `+0x18` of every parent up `+0x70`, so check every parent's vtable first.
  - is_focusable calls vtable `+0x18` of every entry of the list at `+0x78` (`{entries, u16 count}`).
    In some menus an entry holds a hash (crash at `0x14230A693`), so check every entry first.
- Selectable rows carry a highlight child with vtable `0x1461A0F90`. Big cards nest it 2 levels down;
  the phone's icon grid uses `0x1461A7660`.
- Carousels: a viewport (`+0x6311FE0`) wraps one strip (`+0x631AD00`) of cards. Unwrap
  single-child containers and keep the outer viewport as the clip. A card at the edge, only partly
  in view, makes the game scroll it in. Hold the focus still until the pointer moves, or the
  carousel runs on to its end.
- Still open:
  - The top tab bars (pause / map and settings) aren't in the focus trees.
    - The pause / map bar is widget `+0x63149A0` (active tab `+0x338`). Its vtable slots `+0x68`
      `0x142A2C660`, `+0x70` `0x142A2C6B0`, `+0x78` `0x142A2C710` and `+0xE8` `0x142A2C760` are the
      place to look for a direct "set tab".
    - The settings bar sits in the top root at y 120-240.
    - Synthetic tab-key presses jumped two tabs.
  - Wheel notches in the long settings lists scroll unreliably. The arrow keys and W / S work.

## World map

- The camera fetch, cursor, drag and zoom are described in `crates/controls/src/worldmap.rs`.
- `0x1422DA980 (camera, 0, 1)` leaves an interior's view. It doesn't apply while the manager's
  (`0x1474FC260`) `+0x486` holds the map in the interior.

## Camera

- `0x140E4E3D0 (block, flag)` fills a camera's look block (see `camera.rs`). In the block:
  - `+0x20` is a zoom scale: about 1 on foot, about 0.5 through binoculars.
  - Signal-graph nodes sit at `+0xA0, +0x140, +0x1C0, +0x240, +0x2C0, +0x340, +0x3D0, +0x450, +0x4D0,
    +0x550, +0x5F0, +0x670`. Each node has `+0x0C` input count, `+0x10` inputs and `+0x38` core.
  - Zeroing the ramp accumulators at `+0x340 + 0x84 / 0x88 / 0x8C` stops a stick-fed look from
    coasting after its input stops (`[mouse] no_coast`).

## How the probes were made safely

1. Read game memory through `ReadProcessMemory` on the own process (`crates/controls/src/peek.rs`).
   A page that is gone gives an error, not a crash.
2. Check every parent or list chain before calling a game helper on it (above).
3. Never write into a shared mapping set; give the mapping a copy of its own.
4. Keep hooks of per-ped functions to the player's own objects.
5. Confirm offsets and prologues statically first (the Ghidra scripts). Then confirm the live values
   with a read-only dump (F11) before writing a hook.

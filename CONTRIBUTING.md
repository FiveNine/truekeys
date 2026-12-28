# Contributing to truekeys

truekeys exists so that the keyboard and mouse drive the game **natively**: each key sends the game's
own control actions, the way a PC game reads its keyboard. Two rules follow from that. A pull request
that breaks either one won't be merged, however well it works in game.

Using an AI tool to write your change is fine. Point it at [AGENTS.md](AGENTS.md), which holds the
same rules for agents, and check what it wrote against the two rules below before you open the PR.
You are responsible for the change, not the tool.

## Rule 1: native keyboard & mouse only, never controller input

- A key sends the game's own actions (`INPUT_` names, written without `INPUT_` in `truekeys.ini`) or
  acts as one of the `[native]` keys. It never presses a pad button, moves a stick or pulls a trigger.
  This holds as a stopgap too, and "for now" too.
- No new `pad:` targets in `config/truekeys.ini`.
- No code that writes the game's pad state, imitates a controller (XInput or otherwise) or lets the
  host's pad through while the keyboard and mouse are in use. A real controller gets the game only
  while it is the device in use (`host_pad = auto`, the default; `crates/controls/src/device.rs`):
  a key never reaches the game as pad input.
- When the game only reacts to a pad button somewhere (it checks the pad itself rather than an
  action), the fix is to hook that check so it reads the game action instead. One example is
  `HIDDEN_BY_BINDING` in `crates/controls/src/lib.rs`, which sends D-pad mappings the action table
  doesn't list to an action's native key. [docs/research](docs/research/native-input-notes.md) has
  the notes on the control system.
- If you can't find a native path, open an issue that describes what you found. Don't send a pad
  workaround.

The defaults still have one exception: motorbike and bicycle lean (`Num8` / `Num5 = pad:LS_UP` /
`pad:LS_DOWN`), because the game leans only from the left stick. It is a known gap that needs a native
replacement. Don't use it as a precedent.

## Rule 2: one function, one key

- In each state (on foot, aiming, car, menu, …), a game function has **one** key. Don't give a second
  key something that already has one, whether through a `key:` alias or the same action on another
  line.
- To move a function to another key, take it off the old key in the same change.
- One key may carry several actions when they are the same function in different contexts, such as
  `E = CONTEXT CONTEXT_Y LOOT TALK …` (the game picks whichever is active). That is still one function
  on one key.
- One key doing different things in different states is fine. For example, `Q` is cover on foot and
  the radio menu in a car.
- `F13`–`F16` are internal `[native]` slots that a single physical key reaches (for example
  `Tab = key:F13`). They don't count as extra keys.
- **Exception: menus and the map** (`[menu]`, `[map]`). These keep the usual PC extras: back on Esc,
  Backspace and right-click; accept on Enter, Space and left-click; the mouse wheel for up and down.
  The exception covers only these menu basics. It doesn't apply to gameplay states, and it isn't a
  reason to add other second keys in menus.
- If you think a function really needs a second key, open an issue first. Don't put the second key in
  a PR.

These rules cover the defaults and the code. Players can bind anything they like in their own
`truekeys.ini`.

## Before you open a pull request

- **Test it in the game** on the [supported build](README.md#supported-build). In the PR, say which
  host and which states you tried. Try each change more than once, especially taps and holds: one
  try that works can be luck.
- **Don't edit `[native]` lines while the game runs.** Native binds are set up at start-up, and
  swapping them mid-game can crash it. Change them with the game closed. Other sections reload live.
  The Key Bindings page in the pause menu may move them: it only puts another key in the game's
  lists, and refuses a change that needs other lists (`rekey::live`).
- **Run the tests** (the commands are under [Build](README.md#build)):
  `cargo test --target x86_64-unknown-linux-gnu -p truekeys-host -p truekeys-controls -p truekeys-runtime`,
  `cargo test --target x86_64-unknown-linux-gnu` in `installer/`, and
  `python3 -m unittest discover -s patcher`.
- **If you changed the default `config/truekeys.ini`:** after committing it, run
  `tools/previous_defaults.py` and commit `config/previous/`, so that the installer's **Update**
  recognises the old default. List the controls you changed in the PR so the
  [control map](docs/index.html) and the README pictures can be updated.
- **Nothing from the game goes in the repository.** That means no exe, no game files, no extracted
  assets and no decompiled code. Addresses, name hashes and notes in your own words are fine.
- **Keep to the existing layout**: `crates/host`, `crates/controls`, `crates/runtime`,
  `installer/`, `tools/`, `config/`. Don't move the project into a subfolder or add a parallel copy of
  a crate.
- **Don't hard-code keys** in the code for something a player presses: every key comes from
  `truekeys.ini`, so other layouts (AZERTY's ZQSD) can remap it. See AGENTS.md for how.
- Keep one change per PR.
- What you send in is licensed under the project's license, the [GNU GPL v3.0](LICENSE).

## Finding the right action

- `data/actions.tsv`: the game's action table (index, name hash, name where known).
- **F11** in game writes `truekeys-dump-<n>.txt`, the game's controls by input context.
  **F8** records `truekeys-timeline-<n>.txt`, which shows which actions a key press set.
- Actions that share a binding id across contexts are one function. Name a hidden mapping by its
  binding id rather than guessing from one context.
- `truekeys-run<N>.log` next to the game lists the bindings it read and every key press.

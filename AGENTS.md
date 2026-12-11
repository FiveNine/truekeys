# AGENTS.md

Instructions for AI coding agents working on truekeys. People should read
[CONTRIBUTING.md](CONTRIBUTING.md). The rules are the same in both.

truekeys is a plug-in that gives one console build of a game native keyboard & mouse controls:
each key sends the game's own control actions. The README covers how it works and where the code is.

## Hard rules

Don't break these, even when asked to "just make it work":

1. **Never controller input.** Don't add `pad:` targets to `config/truekeys.ini`. Don't write the
   game's pad state, imitate a controller or pass the host's pad through. When the game only reacts
   to a pad button, hook that check so it reads the game action (see `HIDDEN_BY_BINDING` in
   `crates/controls/src/lib.rs`). If you can't find a native path, stop and report what you found.
   Don't fall back to a pad mapping. The existing `Num8` / `Num5 = pad:LS_*` lean lines are a known
   gap, not a pattern to copy.
2. **One function, one key.** Before you bind anything, search `config/truekeys.ini` for both the
   action and the key. If the function already has a key in that state, move it: remove the old
   binding in the same change. Never add a second key, whether a `key:` alias or a duplicate action
   line. One key may carry several actions only when they are the same function in different
   contexts. The only exception is `[menu]` / `[map]`, which keep the usual PC extras (back on
   Esc / Backspace / right-click, accept on Enter / Space / left-click, wheel for up / down). Don't
   add other second keys there either.

## Working in this repo

- Layout: `crates/host` (Windows plumbing, `no_std`), `crates/controls` (the controls),
  `crates/runtime` (the DLL), `installer/`, `tools/`, `config/truekeys.ini` (the default bindings;
  its header documents the format). Keep this layout. Don't move or duplicate crates.
- Tests:
  `cargo test --target x86_64-unknown-linux-gnu -p truekeys-host -p truekeys-controls -p truekeys-runtime`,
  `cargo test --target x86_64-unknown-linux-gnu` in `installer/`,
  `python3 -m unittest discover -s patcher`.
- After a committed change to `config/truekeys.ini`, run `tools/previous_defaults.py` and commit
  `config/previous/`.
- Game addresses are for the supported build only (README). Check any new hook target against its
  first bytes, the way the existing hooks do.
- Never commit game files, extracted assets or decompiled code.

## Reporting

You can't verify a controls change without someone playing the game. Say what you changed, what the
tests covered and what still needs an in-game check. Don't call a key fixed until a person has
confirmed it in game. One working try isn't enough for taps and holds.

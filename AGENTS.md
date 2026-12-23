# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Tauri 2 desktop app: a clean, minimal alternative client for the Bongo Cat Steam game (app 3419430). It runs as the game on Steam and is wire-compatible with it, but it is not gamified: system look, light/dark from the OS, a tray-panel menu, and few settings. Rust owns Steam, input and windows; React draws the cats. **Read `README_DEV.md` before you make non-trivial changes.** It covers the architecture, the overlay and click-through design, the multiplayer protocol, and CI.

## Commands

```sh
pnpm install
pnpm tauri dev                 # run app (starts Steam if closed)
pnpm tauri build               # bundle (dmg / NSIS)
pnpm build                     # tsc typecheck + vite build (what CI runs for frontend)
pnpm test                      # chat command check (node:test, also in CI)
cd src-tauri && cargo test     # Rust tests; art test skips if game not installed
cd src-tauri && cargo test lobby::tests::base59_roundtrip   # single test
```

There is no lint script, and the only frontend test is the chat command check. Version lives in `package.json` only, and `tauri.conf.json` reads it.

## Architecture in brief

- Two windows, one frontend bundle: `src/main.tsx` routes by window label (`menu` goes to `src/menu/Menu.tsx`, anything else to `src/overlay/Overlay.tsx`). `menu` is a 380×600 tray panel that hides on blur (`show_menu` in `menu.rs`).
- `src-tauri/src/` is split by feature. `lib.rs` holds app setup, the command list, `Shared` state, Steam startup, the main loop (Steam callbacks, taps to stats, lobby tick) and small art/log commands. `economy.rs` is score, inventory, chests, crafting, emotes and drop timers, `overlay.rs` the overlay window and click-through hit testing, `tray_only.rs` the mode without it, `tray_cat.rs` its icon in our own outfit, `menu.rs` the tray icon, the native settings menu and the menu panel. `input/` is global input: `mod.rs` picks a source (`rdev.rs` live events, `poll.rs` for macOS without Input Monitoring, `cursor.rs` when rdev fails elsewhere), and sources only report to `InputSink`, which holds the shared rules. The other modules are `lobby.rs` (Steam lobbies), `inventory.rs` (blocking ISteamInventory wrapper, since the steamworks crate lacks it), `offline.rs` (last known items and score, taps made without Steam), `presets.rs` (outfit presets shared with the game), `pawpass.rs` (seasonal pass progress and item total, read from the game install), `unity.rs` (reads the game's Unity files), `art.rs` (copies sprites from the local game install), `window.rs` (showing over fullscreen apps), `opener/` (open links, reveal files), `gameprefs/` (the game's PlayerPrefs) and `devdriver.rs`. One module per feature. Only a feature with several real implementations becomes a folder, with `mod.rs` as the port and one adapter per system (`opener/`, `gameprefs/`) or kind (`input/`); no files for no-ops.
- Rust owns the prefs (`prefs.rs`, a JSON file) and everything that talks to Steam or must run without a window (`player.rs`: lobby presence, random outfit, outfit sync). The overlay only renders. Windows keep a copy (`src/lib/prefs.ts`), kept up to date by the `prefs` event. Keep both `Prefs` types in sync.
- The multiplayer protocol (lobby keys, chat channels, base59 lobby codes) must stay wire-compatible with the real game. Keep `lobby.rs` and `src/lib/lobby.ts` in sync, and see the tables in README_DEV.md.
- `build.rs` copies the Steam runtime lib out of the `steamworks-sys` sources (version parsed from `Cargo.lock`) to sit next to the binary. Bumping steamworks touches this.

## Gotchas

- Tauri sync commands run on the main thread. Never hold a mutex across window getters or setters, because that deadlocks. `update_hit` copies state out of the lock first.
- The overlay window is click-through and only as big as the bounding box around the cats. Hit areas are `[data-hit]` rects reported through `set_hit_rects`. CSS `:hover` does not work, so use the `hover` event from Rust.
- Lobby members are polled every 500 ms on purpose, because the steamworks 0.13 `LobbyChatUpdate` callback panics.
- Need to know how the real game does something? See `decompile/README.md`: it decompiles the installed game into `decompile/out/`. Grep there instead of guessing.
- Debug builds expose a dev driver on `127.0.0.1:7311` that runs JS in a window, so you can inspect the running app:
  `printf 'main\treturn document.title' | nc 127.0.0.1 7311`

## Conventions

- `src/components/ui/` is shadcn-generated (`components.json`).
- Keep it minimal. Theme tokens live in `src/index.css`, and overlay chrome uses the `pill` utility. No new fonts or ornamental animation. Prefer a direct interaction or a sensible default over a new setting.
- One branch per milestone, with stacked PRs via `gh stack`.
- Commit messages are written in caveman voice (see `git log`).

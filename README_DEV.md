# Development

Direction: a clean, minimal alternative client for the game, not a second gamified one. It keeps the important features, stays wire-compatible, and stays light. New features go through that filter (see "Look").

Rust own Steam. React draw cat. Tauri glue.

## Setup

Need:
- Rust stable
- Node 26 + pnpm
- Steam running, game (app 3419430) owned. Installed too, for art.
- macOS: Xcode Command Line Tools
- Windows: WebView2 + MSVC build tools. See <https://tauri.app/start/prerequisites/>

```sh
pnpm install
pnpm tauri dev        # run app
pnpm tauri build      # bundle
cd src-tauri && cargo test   # art test skips if game not installed
```

Version lives in `package.json`; `tauri.conf.json` reads it.

## Layout

`src-tauri/src/`
- `main.rs` - entry, calls `bongo_cat_buddy_lib::run()`.
- `lib.rs` - app setup, command list, `Shared` state, Steam startup (`connect_steam`), main loop (Steam callbacks, taps to stats, lobby tick, player), small art / log commands.
- `economy.rs` - score, inventory state, chests, crafting, emotes, background drop timers (`Ticker::tick`).
- `prefs.rs` - all settings and local item state, saved in `<app data>/prefs.json` (dev builds: `prefs.dev.json`). See Prefs.
- `offline.rs` - what we last knew from Steam (items, score) and the taps made without it. See Offline.
- `presets.rs` - outfit presets, shared with the game (see Steam).
- `player.rs` - what our player does without any window: lobby member data, rejoin last lobby, random outfit, state shared with the game. Runs in the main loop when something changed (`Player::touch`).
- `tray_only.rs` - tray-only mode: hides the overlay, tray icon taps along (`icon`, `Ticker::tick`).
- `overlay.rs` - overlay window setup, click-through and hover hit testing (`update_hit`, `set_hit_rects`).
- `tray_cat.rs` - the tray icon in our own skin, hat and bongos (see Tray only).
- `menu.rs` - tray icon, native settings menu (`entries`, `clicked`) and menu panel (`show_menu`, `open_menu`, `PANEL_HID`).
- `window.rs` - what overlay and menu panel share: `over_fullscreen` (macOS only, no-op elsewhere).
- `opener/` - `open` a link or folder, `reveal` a file. One adapter per system.
- `input/` - global input. `run` in `mod.rs` picks a source; every source only reports to `InputSink`, which holds the rules (taps, hover, Alt). One adapter per kind: `rdev.rs` = live events (Windows, macOS with Input Monitoring), `poll.rs` = macOS without it (polled counters), `cursor.rs` = fallback when rdev fails outside macOS (cursor only, polled every 100 ms).
- `lobby.rs` - Steam lobbies, wired like the game so both clients see each other.
- `inventory.rs` - blocking wrapper around ISteamInventory (not in steamworks crate).
- `pawpass.rs` - seasonal PawPass progress and the item total, by the game's own rules (see Steam).
- `unity.rs` - reads objects out of the game's Unity files, for `art.rs` and `pawpass.rs`.
- `art.rs` - copies the default cat sprites out of the local game install. Item art comes from the item CDN, except bongo parts (`<Name>Left/LeftPunch/Right/RightPunch`, CDN 404s): `item_art` extracts those on first use into `<app data>/art/items/`.
- `gameprefs/` - the game's own Unity PlayerPrefs, for the shared outfit, emote wheel, presets, favorites and hidden items (see Steam). `read` / `write` / `write_flag` / `dump`, one adapter per system.
- `devdriver.rs` - debug-only remote control.

One module per feature. Only when a feature has several real implementations it becomes a folder: `mod.rs` = port and shared code, plus one adapter per system (`macos.rs`, `windows.rs`, `other.rs`) or per kind (`input/`). No files for no-ops.

`src/`
- `main.tsx` - routes by window label: `menu` -> `Menu`, else `Overlay`.
- `overlay/` - `Overlay.tsx`, `RemoteCat.tsx`, `Chest.tsx`, `Effects.tsx` (rockets, snowballs). Transparent cat window.
- `menu/` - `Menu.tsx`: two tabs, Wardrobe (`Inventory`) and Social (`Lobby`); `Crafting` covers the panel, opened by the Craft button (shown when 10 spares of a quality exist). Window `menu` is a tray panel (380x600, no decorations), see below.
- `lib/` - `prefs.ts` (this window's copy of the prefs, `usePrefs`), `lobby.ts` (protocol, channels), `items.ts`, `score.ts` (our score, `useScore`).
- `components/` - `CatFigure.tsx`, `EmoteParticle.tsx`, `ui/` (shadcn).

## Prefs

Rust owns them (`prefs.rs`), so everything works with the overlay hidden. The overlay only renders: it sends clicks as commands and draws what events say.

- Window start: `get_prefs` gives all, before the first render (`loadPrefs`). After that the `prefs` event carries `[window that asked or null, only the changed keys]`, null = none. The asking window skips its own, it shows the change already.
- `set_prefs` takes a patch. A value that doesn't fit is skipped, alone. Rust changes go through `prefs::update`.
- Before the file they lived in the web view's localStorage: with no file yet, the first `get_prefs` hands them over, and nothing in Rust acts on prefs before that.
- New pref: add it to `Prefs` in both `prefs.rs` (with default) and `prefs.ts`.

Chests: `open_chest` or a gift (channel 4) opens them in `economy.rs`, which also tells the lobby and wears the item. The `chest` event (`Opening`) tells the overlay to spin, pop up or show the error.

## Cat figure

`CatFigure.tsx`, layout from the game's scene (`BobTransform`): 128-unit squares, body at (-6, 10), hat (10, 45), bongos (-16, -31). Draw order: bongos left punch, body, hat, right paw, bongos left, bongos right (punch), right paw punch. The hat is under the right paw, so what a skin holds there stays visible. Box 144 x 155 units, `BONGOS_H` (36) taller with bongos (`figureH`). Rows line cats up by their feet without bongos, so bodies stay level and bongos hang below. Score row / name tag sit `ART_END` (14) units above the box bottom either way.

Inventory: one slot each for hat, skin, bongos (`COSMETICS` in `items.ts`). Hats and bongos start with a "None" tile (id -1, not equipped = key missing in `equipped`). Skins have none: no skin = default cat.

## Steam

- `connect_steam` on own thread: `Client::init_app(3419430)`. Fail = open `steam://`, retry every 2 s for 2 min with notice "Starting Steam…", then every 30 s quietly, forever. Windows show before. `Shared.steam` / `Shared.art` are `OnceLock`, empty until connect. Main loop register callbacks on first tick with client, load inventory once online (again every 40 s until it worked).
- `build.rs` copies Steam runtime lib (`libsteam_api.dylib` / `steam_api64.dll`; `libsteam_api.so` on Linux) from `steamworks-sys` crate sources (version from `Cargo.lock`) into `target/<profile>/`, next to the binary.
- `tauri.conf.json` bundles it into macOS app: `Contents/MacOS/libsteam_api.dylib`.
- `tauri.windows.conf.json` bundles `steam_api64.dll` next to the exe.
- Outfit shared with the game: its Unity PlayerPrefs `EQUIPPED_ITEMS_3`, JSON list of equipped item ids (hat, skin, bongos; slot comes from the item, old saves repeat ids or hold -1). macOS via `defaults` (domain `com.Irox-Games.BongoCat`, never the plist file, cfprefsd caches). Windows `HKCU\Software\Irox Games\BongoCat`, value `EQUIPPED_ITEMS_3_h<djb2-xor hash>`, REG_BINARY UTF-8 + 0, via `reg.exe` (untested). Only when Steam says the game is installed, checked each start. Start: game's value changed since last sync (`gameOutfit` pref) = worn in game meanwhile, we take it; else game gets ours. Game and Buddy can't run at once (see Joining from Steam), so no live conflict.
- Emote wheel: same, `EQUIPPED_EMOTES_3`, JSON list of ids, order counts (`gameEmotes` pref). An empty wheel in the game before the first sync doesn't clear ours.
- Favorites and hidden items, both ways: the game keeps an int `Favorite_<item id>` / `Hidden_<item id>` each, no key = none. At start we take what was marked or unmarked there since we last synced (`gameFavorites`, `gameHidden` prefs), after that ours go there (`give` in `player.rs`).
- PawPass: taps also raise `PP_PR_<season>` of the active pass, if we joined it (own its free or premium key) and never past its total. Season dates, keys and totals and the item flags behind `TotalItems` are read at startup from the installed game (`pawpass.rs`), so a new season needs no update here. If that fails, a line in the log and neither is counted. `PP_PR_2609` is never written while it is 0, since the game moves old progress there only then. `PP_ACTIVE` is only read.
- PawPass rewards claim themselves once their milestone is reached, no UI: `ExchangeItems` with the pass key (comes back) + the milestone's claim token, like the game's Claim button. Holding the token = not claimed yet. Checked when taps come in, for every pass, so also past ones and a premium pass bought late. Steam doesn't check the taps, `Pass::claims` does. A failed one is tried again after a minute. Buying premium stays in the game.
- If outfit or wheel can't be read, nothing of these is written in that run.
- Outfit presets: PlayerPrefs `PRESETS` + Steam Cloud `presets.json`, both `[{"SkinItemId","HatItemId","BongosItemId"}]`, none = -1 / -1 / 0. The game merges both on start, so a change goes to both. Not readable = error, nothing written. `presets` pref = our copy to show. A second computer can bring a deleted one back from its local copy, like in the game.
- Main loop pumps Steam callbacks and lobby tick. Stats uploaded about once a minute like the game.

## Offline

Steam not running, or not connected to its servers (`logged_on`, checked every second) = `Shared.online` false, `online` event, "Offline" in the panel. Chests, crafting, presets and lobby are off (`economy::locked`, UI), the rest goes on.

- `items.json` (catalog, owned items) and `score.json` in app data (dev builds: `*.dev.json`). `get_catalog` / `get_inventory` / `get_score` give these until Steam delivers. Never mixed into `economy.stacks`: they are only to look at.
- Art of what we wear is kept in `art/cdn/` (`art::cdn`, bongos in `art/items/`). `CatFigure` asks for it when the CDN fails.
- Taps while there is no client, or no stats from it, wait in `score.json` by Steam account, saved every 10 s and on quit. On connect they are added to Steam's value. `sent` = lifetime taps before + how many, until Steam confirms (`UserStatsStored`): next start compares it with Steam's value, so taps are neither lost nor added twice.
- Once stats are loaded, Steam gets all taps, also in its own offline mode (not tested what it does with them).
- Lobby rejoin and game sync run only when online. `lastLobby` stays when Steam is the reason a rejoin failed.

## Logs

- `tauri-plugin-log`, Info level, 1 MB, keeps one old file. Goes to the OS log dir (`~/Library/Logs/com.bongocatbuddy.app/`, Windows `%LOCALAPPDATA%\com.bongocatbuddy.app\logs`) and stdout. Panics and every failed `blocking` command are logged. Tray menu > "Show log file" reveals the file (`open -R` / `explorer /select`): opening the folder fails on macOS, it ends in `.app` so it counts as an app bundle.

## Look

Minimal, system-like, not gamified. Tokens in `src/index.css`: system font, neutral grays, system blue. Light/dark follows the OS (`prefers-color-scheme`; the `dark:` variant is that media query, no class). Overlay chrome (score, name tags, bubbles, small buttons) uses the `pill` utility. Settings stay few: what can be a direct interaction is one (click score / a name tag = always / on hover only, dimmed while hovered in that mode so the click shows; cats are ghosts: clicks go through, a hovered cat, its tag and a friend's gift chests turn see-through and only our own visible chest buttons and open chat input take clicks, emote bar, chat and menu button stay hidden (when each part shows, fades and takes clicks = its flags in `src/overlay/parts.ts`); Alt / Option held (or the "Always solid" setting) = solid: drag, click a cat = pat, right-click = settings menu, click the score / tag / item popup, chat and menu button, gift chests, emote bar, snowballs; letting go mid-drag or mid-throw does not break it; keys unreadable (Windows, rdev failed) = always solid; hint "Hold ⌥ to grab" ("Alt" on Windows) in our hovered score tag for 3 s, once per start until Alt was used. The score / name tag morphs into chat input, bubbles, item popups (ours click to the item in the menu) and anything the app has to say (errors, notices, hints, resize %) and back, so never a third pill, lying over the cat below meanwhile (tags stack by height on screen, higher above; `Tag.tsx`), hidden tags expand for that too; bubbles show 2 lines, longer ones autoscroll; a hovered tag (its own hover id `tag:<id>`) keeps its event and stops scrolling, the wheel scrolls it; emote bar on top while hovered and solid; chests shrink to dots while their bar is hidden, emote bar only when emotes are picked, chests only while you hold a token of that kind (Steam's playtime generator drops them)). Menu is a narrow tray panel, so UI must fit 380 px wide..

## Settings menu

All settings are in the native menu on a right click on the tray icon; a right click on a cat opens the same one at the cursor (`open_settings`). There is no settings page.

- `entries` in `menu.rs` turns the prefs into plain data, `build` makes the native menu of it. A setting's item id is `set:<pref>:<json value>`, so a click needs no code per setting.
- The main loop rebuilds the tray's menu when that data changed (`SettingsMenu::touch`, on every pref change and when the mouse enters the icon: screens and autostart change without telling us).
- No sliders in native menus: Size and Max cats have steps. A value between them (Alt + scroll) stays, with none checked.
- New setting: one line in `entries`.

## Tray only

`trayOnly` pref, a check item in the settings menu. The overlay window is really hidden (`hide`; back with `show_quietly`, since `show` takes the keyboard on macOS) and draws nothing. Nothing else depends on it, see Prefs. `main` starts hidden (`tauri.conf.json`), the first tick shows it unless the mode is on.

- Icon: `tray.png` with one paw moved down for 100 ms per tap, left and right in turn, plus a dot when a chest can be opened (token and 1000 taps). Paw and dot positions are constants for that file: new art = new numbers. Set only when it changes.
- Taps: title next to the icon on macOS, tooltip on Windows. A notice ("Starting Steam…") takes the tooltip.
- Menu gets Open chest / Open emote chest; the panel then opens on the won item (`show_item`).
- Tray cat (submenu, only in this mode): the default icon above or our skin (`traySkin`), that one also with hat and bongos (`trayHat`, `trayBongos`). For our skin `tray_cat.rs` draws the icon from the full art, layers as in `CatFigure.tsx`, cut to what the frames use and shrunk to 36 px (18 pt on Retina). In color, so not a template: macOS doesn't fit it to a light or dark bar. Art loads on its own thread when the outfit or these prefs change (skin and hat from the CDN, bongos from the game, also the cat when we wear no skin). Until it is there the icon stays as it was; if any of it fails it is the plain cat, tried again every 5 min.
- Windows squeezes icons into a square, so there the icon is centered in one (untested).

## Menu panel

Hovering a tile tries the item on, on our cat on the overlay (emotes show their art above its head): the `try-on` event with the items, none = over. The dice does the same with a random outfit from Rust (`roll_outfit`): a click wears the one shown, the next click another. Never saved, so other players don't see it. The panel losing focus ends it too (from Rust, since a hidden page gets no pointer leave). A click wears it, a right click has Favorite / Hide.

`show_menu` in `menu.rs`. Left click on tray icon toggles the panel, hung below the icon (above it when the tray sits in the bottom half, like Windows taskbar). The menu button on a cat (`open_menu`) opens it too. Hides on blur and on Escape. A tray click blurs the open panel first, so a click within 300 ms of that blur does not reopen it (`PANEL_HID`).

## Overlay and input

- One transparent always-on-top window `main`. Size = bounding box of all cats + 24 px padding (`PAD` in `Overlay.tsx`), 60 px left and right (`PAD_X`: room for a grown tag pushing its chests / buttons out).
- Click-through by default (`set_ignore_cursor_events`). Rust gets global mouse moves from `input/`. Frontend reports with `set_hit_rects`: hover rects (first match wins: tags, then the visible parts of each cat, then whole `[data-hit]` boxes, ours first) and `solid` rects (`hold` = true while the button is down, something is dragged or a resize runs, so letting go of Alt meanwhile does not end it). `update_hit` turns click-through off only when cursor is over a solid rect. Each solid rect has a 5th value "also solid without Alt" (parts with `ghostClick` in `parts.ts`; true for all when `alwaysSolid` is on); the others count only while Alt / Option is held.
- Units: cursor and window origin are kept in the unit the OS reports the mouse in (physical px; points on macOS); `Hit::test` divides by the window's scale.
- Chat commands: `overlay/commands.ts` holds one table (`COMMANDS`) behind parser and suggestions. New setting in `entries` (`menu.rs`) usually needs one line there too. `overlay/ChatInput.tsx` = the input and its list. Quit / logs go through `menu_action`, autostart through `toggle_autostart` (both `menu.rs`). `commands.ts` imports with relative `.ts` paths: `pnpm test` runs it in plain node. Left out: emotes not on the wheel (ownership proof does not cover them, consumables aside), tray cat settings (no input in that mode), `/craft` and presets (presets: issue #43).
- A tap does not render `Overlay`: `MyCat` in `Overlay.tsx` holds the paws, the score lives in `src/lib/score.ts` (`useScore`). So whatever changes click areas without rendering `Overlay` (tag size, cat art loaded, squish finished) calls `remeasure` from `mask.ts`.
- Solid = opaque pixels of each cat sprite + buttons/inputs. `src/lib/mask.ts`: sprite drawn to 32x32 canvas, alpha cells merged to rects, LRU cache of 64 masks, fetched on demand. Item CDN has no CORS, so Rust `fetch_art` (ureq, CDN urls only) gives the bytes. Mask not ready or unreadable = whole sprite square.
- Events to frontend: `hover` (`[id, alt]` of the hovered rect and whether Alt is held, or null; CSS `:hover` cannot see click-through window).
- macOS input: `input::run` checks `CGPreflightListenEventAccess` (never prompts; answer cached per process, so a new grant needs a restart; a stale grant reads as not granted). Granted = rdev. Not granted, or rdev fails = `poll::run`: every 16 ms, 50 ms after 3 s without input.
  - Keys = `CGEventSourceCounterForEventType(keyDown)` deltas. macOS 27.2.1 refreshes counters only every 0.5 s (measured; same for all processes, polling faster does not help), so each batch is spread over the next 0.5 s to keep paws moving (a key shows up to ~1 s late). Held key counts once (measured).
  - Clicks = `CGEventSourceButtonState` edges, instant, reconciled with the click counters so clicks between two polls still count once.
  - Modifiers = new bits in `CGEventSourceFlagsState`. Cursor = `CGEventGetLocation`.
- Windows input: rdev only. If it fails, cursor polled every 100 ms + notice.
- Drag:
  - Window stretched to screen during drag, then shrunk; cats move inside it. Row/column re-flows live while our cat is dragged. No native window drag (`startDragging`): Option held near a screen edge makes macOS tile the window, cat gone.
  - Free layout: every cat moves on its own. When a drag starts, all other cats' current positions are saved to `catPos` (never-dragged cats would otherwise follow ours, since they sit in their row spot).
  - Swap: a friend's cat dropped onto another friend's (both offsets under a third of a figure; ours is no target), which turns see-through while letting go would swap. Free: they trade `catPos`. Row/column: they trade places in `catOrder` (`swapCats`: two `moveCat`s, so players in between get tracked); dropped elsewhere the cat goes back.
  - Row/column spots (`lineSpots`): other cats line up from ours. A line grows first toward the side of the screen with more room, then from our cat toward the other side. A full line wraps to the next line, also toward more room. Its first cat sits level with ours, then it grows the same way.
  - Order of other cats (row/column spots, and which ones `maxCats` keeps): tracked ones, then the rest by steam id (a joiner squeezes in at their place, may push the last out of `maxCats`), changed by dragging players in the Social tab (pointer events, not HTML5 drag: Tauri file drop eats that on Windows). `catOrder` pref = one list of steam ids, the tracked players, always on top in that order. A drop tracks the dragged player plus every untracked one between the tracked ones and its new spot; untracked ones it passed below that stay untracked (`ordered` / `moveCat` in `lobby.ts`). A tracked player who rejoins gets their place back.
  - Snap (PowerPoint-style, `snap` in `Overlay.tsx`): box onto screen edges/center, cat art onto other cats' edges/centers, within 8 px. Snaps live (row/column: screen only). Shift held = no snap.
- Resize: Alt + wheel over a cat (Alt even with `alwaysSolid`) steps `catScale` for all cats, 50-400% in 5% steps, shown as "125%" in our score tag. Feet stay put (`myPos` / `catPos` shift along). Until 600 ms after the last scroll the window is stretched to screen like in a drag and holds the mouse, so a shrinking cat does not lose it. Over a long bubble the wheel scrolls the bubble.
- Rockets and snowballs (`Effects.tsx`, item ids `ROCKET` / `SNOWBALL` in `items.ts`) fly over the whole screen: window stretched to screen while any is in the air or dragged, then shrunk. Snowball: dragged out of the emote bar, thrown where let go (`startThrow` in `Overlay.tsx`), one per drag; right click, Escape or blur cancels. Rocket: a click. Only in a lobby: consumables are used up. Other emotes still float up in the cat's box.
- Why: moving window left/top edge while webview repaints makes cats jump 1-2 frames on macOS (measured). So it moves only at the start and end of a drag.
- Why small window: full-screen transparent window costs graphics memory.

| Window | Total (dev build) |
|---|---|
| Full-screen | ~330 MB |
| Box around cats | ~118 MB (app 40 + WebContent 62 + GPU 16) |

Gotcha: Tauri sync commands run on main thread. Never hold a mutex across window getters/setters. Deadlock. (`update_hit` copies state out of the lock first.)

## Multiplayer protocol

Compatible with the real game. Source: `lobby.rs`, `src/lib/lobby.ts`.

Lobby data:

| Key | Value |
|---|---|
| `LOBBY_NAME` | name |
| `LOBBYCODE` | custom code, 5-12 chars |
| `HIDE_LOBBY_CODE` | `"True"` / `"False"`, owner only; `True` = members don't show the code |
| `PRIVATE_LOBBY` | 0 private, 1 friends, 2 public |
| `z_heathenMode` | `"General"` |
| `LobbyClosed` | set = closed, hidden from list |
| `z_heathenKick` | list of kicked ids; if it contains us, we leave |

Member data: `hat`, `skin`, `bongos` (item id, -1 none), `chest_ready`, `emote_chest_ready` (`"true"`/`"false"`).

Ownership proof (game `LobbyItemOwnership`): the game only draws another player's hat/skin/bongos, and only plays their emotes, once it has checked they own them. Without it they see a plain cat. `publish_proof` in `lobby.rs`:

| Key | Value |
|---|---|
| `item_proof_emotes` | equipped emote ids, comma list |
| `item_proof_0`..`3` | base64 of `SerializeResult(GetItemsByID(instances of worn items + emotes))`, 8000 chars each |
| `item_proof_count` | chunks used, 0-4 |

Readers `DeserializeResult` it and accept it for 1 hour. We republish when the outfit/emotes change, when the member list changes (game does that for joiners), and every 30 min.

Chat: UTF-8 JSON `{"Channel":n,"Message":"..."}`.

| Channel | Meaning | Message |
|---|---|---|
| 2 | taps | count since last message |
| 3 | speech | text (max 100 chars in UI) |
| 4 | open chest | `target:0\|1` (0 cosmetic, 1 emote). Sender paid 1000 taps, receiver opens ready chest free |
| 5 | got item | item def id |
| 6 | emote | emote def id. Snowball (1850): `id:<target steam id>` or `id:<x>:<y>`, fractions of the screen, y from the bottom |
| 7 | reset leaderboard | - |
| 8 | pat | `target` steam id |

Chests can give several items (events add a consumable): `open_chest` returns all, each goes out on channel 5.
No taps (channel 2) from a player for 2 min = away, their cat shows 💤 (`AFK_MS` in `RemoteCat.tsx`, same time as the game).

Rest:
- Lobby code = base59 of lobby id, alphabet `0123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz`. Or custom `LOBBYCODE`.
- Random join widens distance filter `Default` -> `Far` -> `Worldwide`, needs 1 open slot.
- Public list: Steam caps a lobby list at 50 and has no offset. Next page = same request with `LOBBY_NAME` `NotEqual` every name already shown. Only one list request at a time (a second cancels the first), so `list_lobbies` holds a lock.
- Max 250 members.
- Rich presence `connect` = raw lobby id (friends join via Steam).
- Members polled every 500 ms. Reason: steamworks 0.13 `LobbyChatUpdate` callback panics on combined flags.

### Joining from Steam

Buddy runs as app 3419430, so Steam treats it as the game. Tested on macOS (issue #7):

| Case | What happens |
|---|---|
| Buddy running, game not | Invite / `steam://joinlobby/3419430/<lobby>/<user>` arrive in Buddy as `GameLobbyJoinRequested`. Friends list "Join game" uses our rich presence `connect` and arrives as `GameRichPresenceJoinRequested`. Both go to `join_later` in `lobby.rs`. Works. |
| Buddy running, user starts game | Steam refuses: `LaunchApp ... WaitingPrevProcess`, then `AppError_16`. Game cannot start while Buddy runs. |
| Nothing running | Steam starts the real game with `+connect_lobby <id>`. Buddy cannot catch this, no hook for `steam://` links. |
| Game running, then Buddy | Not tested (game would not launch on the test Mac). Unknown who gets the callback. |

steamworks 0.13 wraps both callbacks, so no raw `sys` needed.

## Reading the game

Decompile the game to read how it does things: see [`decompile/README.md`](decompile/README.md).

## Dev driver

Debug builds only (`devdriver.rs`). TCP on `127.0.0.1:7311`. Text before tab = window label (`main` or `menu`); after tab = body of async JS function run in that window. Return value (or error) written back.

```sh
printf 'main\treturn document.title' | nc 127.0.0.1 7311
```

## CI and release

Workflows in `.github/workflows/`:
- `build.yml` - on PRs: typecheck + build frontend, `cargo test`.
- `package.yml` - on PRs touching `src-tauri/` (any base, so stacked PRs get checked too), and reusable (`workflow_call`, input `version`). `tauri build` on `macos-latest` (arm64 -> dmg) and `windows-latest` (NSIS setup exe). Uploaded as artifacts.
- `release.yml` - on push of tag `v*` or push to `main`. Version = tag, else latest release with patch + 1 (`.github/actions/determine-version`). Then package, GitHub Release with generated notes, then update `Casks/bongocatbuddy.rb` (version + sha256) on `main`.
- macOS signing: self-signed cert `BongoCatBuddy` (secrets `MACOS_CERT_P12` base64 + `MACOS_CERT_PASSWORD`), imported into a temp keychain in `package.yml`. Not notarized. Point: the grant is optional, but macOS ties Input Monitoring to the signing cert, not the build hash (ad-hoc), so the grant survives updates. Lose or replace the cert = every user grants again once. No secret = ad-hoc.

## Conventions

- One branch per milestone. Stacked PRs via `gh stack`.
- Commit messages in caveman voice.

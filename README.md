# BongoCatBuddy

**Cat tap. You tap. Cat happy.** A clean, minimal client for the Bongo Cat Steam game.

[![Release](https://img.shields.io/github/v/release/janthoXO/BongoCatBuddy)](https://github.com/janthoXO/BongoCatBuddy/releases)
[![Build](https://github.com/janthoXO/BongoCatBuddy/actions/workflows/build.yml/badge.svg)](https://github.com/janthoXO/BongoCatBuddy/actions/workflows/build.yml)
![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows-blue)

BongoCatBuddy is an unofficial, minimal alternative client for the [Bongo Cat game on Steam](https://store.steampowered.com/app/3419430/). It runs instead of the game: a transparent, always-on-top cat taps along with your keyboard and mouse, and your taps, items and stats count on your real Steam account. You can also play in the game's multiplayer lobbies, together with people using the game.

It keeps the game's main features but leaves out the busy, gamified UI:

- a clean system look that follows light and dark mode
- a small menu that lives in the tray
- only the settings that matter

It is a lightweight Tauri app (Rust and the system web view), not a game engine.

## Features

- **Desktop pet overlay.** A transparent, always-on-top cat that taps with every global key press and mouse click, in any app. Cats are ghosts: clicks go through them to the app below, and a hovered cat turns see-through, with only your own chest buttons clickable. Hold Option (macOS) or Alt (Windows) to make cats solid: the emote bar, chat and menu buttons appear, and you can drag them, pat them, right-click for settings, scroll to resize them all, click your score to always show it or only on hover. Prefer that all the time? Turn on **Always solid** in the settings. Shift while dragging turns snapping off. Cat size, flip and screen choice are configurable.
- **Tray menu.** Click the tray (menu bar) icon for a small panel with your items and lobbies. It closes when you click elsewhere. Right-click the icon (or a cat, with Option / Alt held) for all settings.
- **Tray only.** Cat in the way? Turn on **Tray only** in the settings: the cats on screen go away and the tray icon taps along instead, with your taps next to it (Windows: in its tooltip) and a dot when a chest can be opened. Under **Tray cat** in the settings it can wear your own skin, hat and bongos. Taps, drops, lobbies and random outfits go on as usual. Windows may hide the icon behind the taskbar's **^** arrow: drag it onto the taskbar to keep it in view.
- **Real Steam progress.** The app talks to Steam directly through the Steamworks API, so taps, score and stats count for your Steam account in the real game.
- **Inventory, chests and crafting.** Browse your hats, skins, bongos and emotes and try them on: point at an item and your cat on the desktop wears it, click to keep it on, right-click to mark it as favorite (first in the list) or hide it. Favorites and hidden items are shared with the real game. Save outfits as presets in the row above the items, right-click one to delete it; the game has the same ones. When a cosmetic or emote chest is ready, it appears next to your score (1000 taps each). Craft new items from duplicates.
- **Cosmetics and emotes.** Equip hats, skins and bongos (or wear no hat or no bongos), or let a random outfit change every 15, 30 or 60 minutes. Shuffle it any time with the dice button; point at it to see the outfit first. Pick favorite emotes (the same as in the game's emote wheel); they pop up in a small bar above your cat when you hover it with Option / Alt held. Click a rocket to fire it across the screen, drag a snowball onto another cat to throw it.
- **Multiplayer lobbies.** Join the game's Steam lobbies by code, join a random lobby, pick from the public list, or invite online Steam friends. A lobby holds up to 250 members. Other players' cats appear on your screen and yours on theirs, with a 💤 when someone is away. Drag one onto another (Option / Alt held) to swap their places. As host you can hide the lobby code.
- **Works offline.** Without a connection to Steam your cat still shows, dressed and with your last score. Taps are kept and added to Steam when it is back. Chests, crafting, saving presets and lobbies wait until then.
- **Chat commands.** Change your outfit and settings, join a lobby or fire an emote by typing in the chat input, also outside a lobby. See [Chat commands](#chat-commands).
- **Social extras.** Pat other cats (with Option / Alt held), send chat bubbles, see what others get from chests, and gift a chest to another player for 1000 taps (with Option / Alt held).
- **Light on memory.** The overlay window is only as big as the box around the cats, not the whole screen. In a dev build that is about 118 MB in total, against about 330 MB for a full-screen overlay. A side-by-side comparison with the game is planned in [#14](https://github.com/janthoXO/BongoCatBuddy/issues/14).

## Install

Releases: <https://github.com/janthoXO/BongoCatBuddy/releases>

### macOS (Apple Silicon), Homebrew

```sh
brew tap janthoXO/bongocatbuddy https://github.com/janthoXO/BongoCatBuddy
brew install --cask bongocatbuddy
```

The app is self-signed, not notarized. The cask removes the quarantine flag for you. It works right away. The Input Monitoring permission is [optional](#does-it-need-the-input-monitoring-permission-on-macos).

Manual install: download `BongoCatBuddy_<version>_aarch64.dmg` from Releases and drag the app to Applications. If macOS blocks it, open System Settings, Privacy & Security, and click **Open Anyway**.

### Windows

Download `BongoCatBuddy_<version>_x64-setup.exe` from Releases and run it. The installer is unsigned, so SmartScreen may warn: click **More info**, then **Run anyway**.

### Requirements

- Steam installed and logged in. If Steam is closed, the app starts it.
- You own the Bongo Cat game. Install it too, so the app can read the cat art from it (see the FAQ).

## Quick start

1. Start Steam.
2. Launch BongoCatBuddy. The cat appears on your screen. Hold Option (macOS) or Alt (Windows) to grab it.
3. Click the tray (menu bar) icon to open the menu. The menu button on a hovered cat (Option / Alt held) opens it too.
4. The menu has two tabs, Wardrobe and Social. Settings are in the tray icon's right-click menu.
5. To play with others, open the **Social** tab and join by code, join random, or pick a public lobby.

## Chat commands

Hold Option (macOS) or Alt (Windows) and click **Say something** on your own cat, in a lobby or not. Type `/` for commands or `:` for emotes to get a list above your score: up / down to move, Tab or a click to complete. Enter runs exactly what you typed, not the highlighted suggestion, and Esc closes. If a command is wrong or fails you see why, the input stays open and nothing is sent to the lobby.

| Command | What it does |
|---|---|
| `/shuffle` | Random outfit |
| `/equip <item>` | Wear a hat, skin or bongos |
| `/unequip hat\|skin\|bongos` | Take it off |
| `/preset <number>` or `/preset save` | Wear a saved outfit, or save this one |
| `/chest`, `/chest emote` | Open a chest (1000 taps) |
| `/join CODE`, `/join @friend` | Join a lobby by code, or your friend's |
| `/leave` | Leave the lobby |
| `/menu` | Open the menu |
| `/tray` | Tray only: hides the cats and this input. Back via the tray icon's right-click menu |
| `/ghost` | Clicks go through the cats (off = **Always solid**) |
| `/size 50` to `/size 400` | Size of all cats, in percent |
| `/flip` | Mirror your cat |
| `/lock` | Lock your cat's position |
| `/screen <name>` | Move the cats to another screen |
| `/layout row\|column\|free` | How other cats line up |
| `/maxcats 1` to `/maxcats 50` | How many other cats show |
| `/random off\|15\|30\|60` | Random outfit every so many minutes |
| `/random favorites` | Random outfit from favorites only, on or off |
| `/autoequip` | Wear new items |
| `/mute` | Hide others' chat bubbles |
| `/pats` | React to pats |
| `/popups` | Show others' new items |
| `/rejoin` | Rejoin the last lobby on start |
| `/autostart` | Start with system, on or off |
| `/logs` | Show the log file |
| `/quit`, `/exit` | Quit the app |

`/ghost`, `/flip`, `/lock`, `/autoequip`, `/mute`, `/pats`, `/popups` and `/rejoin` switch the setting over, or take `on` / `off`.

Type `:` and a name to use an emote from your emote bar or a consumable you own, and `:snowball <player>` to throw a snowball at their cat. Consumables work only in a lobby.

Everything else is chat, including `:)` and `:D`. Start with a space to send something that looks like a command. If you click elsewhere, plain text is sent, but a command never runs.

## FAQ

### Is BongoCatBuddy official?

No. It is an unofficial community project, not affiliated with or endorsed by the developers of the Bongo Cat game or by Valve.

### Do my taps count in the real game?

Yes. The app uses the Steamworks API with the game's app id (3419430), so taps, stats and items go to your own Steam account, as if you were running the game. You must be logged in to Steam and own the game.

### Does it ship the game's art?

No. The cat sprites are not included. On first start the app extracts them from your own installed copy of the game into its app data folder, and bongo art the first time a cat wears them. If the game is not installed, a placeholder cat is shown and bongos are not drawn.

### Can I play in the same lobbies as other Bongo Cat players?

Yes. The app speaks the same lobby protocol as the game, so players using the game and players using BongoCatBuddy see each other.

### Which platforms are supported?

Release builds exist for macOS on Apple Silicon and Windows x64. Intel Macs and Linux have no release build yet, but you can build from source.

### Does it need the Input Monitoring permission on macOS?

No. It works right after install. Without the permission, Buddy can only read how many keys were pressed, never which ones. macOS updates that count only every half second, so the cat reacts to keys up to about a second late. Clicks and modifier keys (Shift, Option and so on) react right away. All taps still count, and a held key counts once.

If you want the cat to react to keys instantly, allow it in System Settings, Privacy & Security, Input Monitoring (add it with + if it's not listed), then restart Buddy. With the permission, Buddy uses key events only to count presses, ignore auto-repeat and see whether Option (cats turn solid) is held. It does not store or send which keys you pressed.

### How much memory does it use?

About 118 MB in total in a dev build (app 40 MB, web content 62 MB, GPU 16 MB), because the transparent overlay window only covers the cats. A full-screen overlay measured about 330 MB.

## Development

See [README_DEV.md](README_DEV.md) for setup, architecture and the multiplayer protocol. Built with Tauri 2 (Rust), React and shadcn/ui.

## Disclaimer

BongoCatBuddy is an unofficial fan project. It is not affiliated with, endorsed by, or connected to the developers or publishers of the Bongo Cat game, or to Valve. Bongo Cat and Steam are trademarks of their respective owners. You need your own copy of the game.

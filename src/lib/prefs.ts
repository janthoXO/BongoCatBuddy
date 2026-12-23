import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { Cosmetic } from "@/lib/items";

/** An outfit preset, as the game's own JSON has it; "none" is -1 for hat and skin, 0 for bongos. */
export type Preset = { SkinItemId: number; HatItemId: number; BongosItemId: number };

/** Player settings and local item state. Rust owns them, with the defaults: keep in sync with prefs.rs. */
export type Prefs = {
  /** size multiplier for every cat (ours and other players'), within CAT_SCALE */
  catScale: number;
  lockPosition: boolean;
  /** cats always take clicks; else clicks go through them unless Alt / Option is held */
  alwaysSolid: boolean;
  /** held Alt over a cat once, so the hint about it is gone */
  altUsed: boolean;
  flip: boolean;
  /** no overlay: the tray icon is the cat */
  trayOnly: boolean;
  /** that cat is ours, in our skin; else the default icon */
  traySkin: boolean;
  /** ... with our hat, our bongos */
  trayHat: boolean;
  trayBongos: boolean;
  /** score only on hover; clicking the score toggles it */
  hideCounter: boolean;
  autoEquipDrops: boolean;
  /** minutes between random outfits (hat, skin, bongos), 0 = off; like the game's hat randomizer */
  randomOutfit: number;
  /** random outfits only use favorites */
  randomFavorites: boolean;
  /** rejoin the last lobby on start */
  joinLastLobby: boolean;
  /** raw id of the lobby we were in when the app closed */
  lastLobby?: string;
  /** name for lobbies we create; none = "<name>'s Lobby" */
  lobbyName?: string;
  /** lobbies we create hide their code from members */
  hideLobbyCode: boolean;
  /** "row"/"column": other players' cats line up beside / above-below ours and follow it; "free": each is dragged on its own */
  catLayout: "row" | "column" | "free";
  /** at most this many other cats are shown, 1 to 50 */
  maxCats: number;
  /** show what other players get from chests */
  multiplayerPopups: boolean;
  /** react to pats from others */
  receivePats: boolean;
  muteChats: boolean;
  /** steam ids whose name tag always shows (else only on hover); clicking the tag toggles it */
  shownNames: string[];
  /** steam ids whose cat is not shown */
  hiddenPlayers: string[];
  /** screen (monitor name) the overlay covers; the primary one when unset or gone */
  monitor?: string;
  /** our cat's box, px inside the overlay */
  myPos?: [number, number];
  /** free layout: other cats' boxes by steam id */
  catPos: Record<string, [number, number]>;
  /** steam ids moved in the Social tab, in the player's order (see `ordered` in lobby.ts) */
  catOrder: string[];
  /** worn item per slot; none = no hat / default skin / no bongos */
  equipped: Partial<Record<Cosmetic, number>>;
  /** the game's own equipped ids (sorted) when we last synced them */
  gameOutfit?: number[];
  /** emote/consumable ids shown in the emote wheel */
  emotes: number[];
  /** the game's own emote wheel when we last synced */
  gameEmotes?: number[];
  /** outfit presets shared with the game, newest first; change them with `set_preset` only */
  presets: Preset[];
  favorites: number[];
  /** the game's own favorites when we last synced (they sync both ways) */
  gameFavorites: number[];
  hidden: number[];
  /** the game's own hidden items when we last synced (they sync both ways) */
  gameHidden: number[];
};

/** how the UI names the key that makes cats solid */
export const ALT = navigator.userAgent.includes("Mac") ? "⌥" : "Alt";
export const CAT_SCALE = { min: 0.5, max: 4, step: 0.05 };
export const MAX_WHEEL_EMOTES = 8;

let prefs: Prefs;
const subs = new Set<() => void>();
function apply(patch: object) {
  prefs = { ...prefs, ...patch };
  subs.forEach((f) => f());
}

/** Gets the prefs from Rust and follows their changes. Await it before anything renders. */
export async function loadPrefs() {
  let old: unknown;
  try {
    // where they lived before Rust had them; it takes these once, when it has no file yet
    old = JSON.parse(localStorage.getItem("prefs") ?? "null");
  } catch {
    // no storage or not JSON: nothing to take over
  }
  const me = getCurrentWindow().label;
  const early: object[] = [];
  // our own changes show already (see `update`); null = back to none
  await listen<[string | null, Record<string, unknown>]>("prefs", ({ payload: [from, patch] }) => {
    if (from === me) return;
    const p = Object.fromEntries(Object.entries(patch).map(([k, v]) => [k, v ?? undefined]));
    if (prefs) apply(p);
    else early.push(p);
  });
  prefs = await invoke<Prefs>("get_prefs", { old });
  early.forEach(apply);
}

function update(patch: Partial<Prefs>) {
  apply(patch);
  // JSON drops undefined
  const sent = Object.fromEntries(Object.entries(patch).map(([k, v]) => [k, v ?? null]));
  invoke("set_prefs", { patch: sent }).catch(() => {});
}

const subscribe = (f: () => void) => {
  subs.add(f);
  return () => void subs.delete(f);
};

/** Current prefs and an updater; updates are saved and reach every window. */
export const usePrefs = () => [useSyncExternalStore(subscribe, () => prefs), update] as const;

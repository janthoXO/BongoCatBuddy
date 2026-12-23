import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { FIGURE_W, figureH } from "@/components/CatFigure";
import { COSMETICS, type Cosmetic, type Item } from "@/lib/items";

/** Lobby member as Rust reports it (see `lobby::Member`). Steam ids are strings (u64). */
export type Member = {
  id: string;
  name: string;
  hat: number | null;
  skin: number | null;
  bongos: number | null;
  chest_ready: boolean;
  emote_chest_ready: boolean;
};

export type LobbyState = {
  /** raw lobby id */
  id: string;
  /** what players type to join */
  code: string;
  /** the host hides the code (`code` is empty unless we own the lobby) */
  code_hidden: boolean;
  name: string;
  visibility: Visibility;
  /** we own the lobby */
  owner: boolean;
  /** our own steam id */
  me: string;
  members: Member[];
};

export type Visibility = 0 | 1 | 2; // private, friends only, public
export const VISIBILITY_NAMES = ["Private", "Friends", "Public"] as const;

export type ListedLobby = { id: string; name: string; members: number; max: number };
export type LobbyPage = { lobbies: ListedLobby[]; more: boolean };
/** `lobby`: raw id of the lobby they are in, when Steam knows it. */
export type Friend = { id: string; name: string; in_game: boolean; lobby: string | null };

/** Lobby chat channels, as the game numbers them. */
export const CH = {
  /** number of taps since the last message */
  taps: 2,
  /** speech bubble text */
  speech: 3,
  /** "<target steamid>:<0 cosmetic | 1 emote>": the sender paid to open the target's chest */
  openChest: 4,
  /** item def id the sender just got */
  item: 5,
  /** emote def id the sender used; thrown snowballs add where they hit, see `parseEmote` */
  emote: 6,
  resetLeaderboard: 7,
  /** "<target steamid>": the sender patted the target */
  pat: 8,
} as const;

/** A chat message from another player in our lobby (own messages are never delivered). */
export type LobbyMsg = { from: string; channel: number; message: string };

export const MAX_SPEECH = 100;

/** Where a snowball hits: a player's cat, or a spot as fractions of the screen (y from the bottom, like Unity). */
export type Target = { cat: string } | { x: number; y: number };

/** Reads an `emote` message: "<item>", "<item>:<steam id>" or "<item>:<x>:<y>". Null when malformed. */
export function parseEmote(message: string): { id: number; to?: Target } | null {
  const [item, ...at] = message.split(":");
  const id = Number(item);
  if (!item || !Number.isInteger(id)) return null;
  if (at.length === 0) return { id };
  if (at.length === 1) return /^\d+$/.test(at[0]) ? { id, to: { cat: at[0] } } : null;
  const [x, y] = at.map((v) => (v.trim() ? Number(v) : NaN));
  if (at.length > 2 || !Number.isFinite(x) || !Number.isFinite(y)) return null;
  const unit = (v: number) => Math.min(1, Math.max(0, v));
  return { id, to: { x: unit(x), y: unit(y) } };
}

export const formatThrow = (id: number, to: Target) =>
  "cat" in to ? `${id}:${to.cat}` : `${id}:${to.x.toFixed(4)}:${to.y.toFixed(4)}`;

/** The lobby we are in, or null. */
export function useLobby() {
  const [lobby, setLobby] = useState<LobbyState | null>(null);
  useEffect(() => {
    invoke<LobbyState | null>("get_lobby").then(setLobby).catch(() => {});
    const un = listen<LobbyState | null>("lobby", (e) => setLobby(e.payload));
    return () => void un.then((f) => f());
  }, []);
  return lobby;
}

/** Calls `cb` for every lobby chat message; returns the unlisten function promise. */
export const onLobbyMsg = (cb: (m: LobbyMsg) => void) => listen<LobbyMsg>("lobby-msg", (e) => cb(e.payload));

export const lobbySend = (channel: number, message: string) =>
  invoke<boolean>("lobby_send", { channel, message }).catch(() => false);

/** What a member wears, by slot; ids that aren't an item of that slot are dropped, like the game does. */
export function outfitOf(m: Member, catalog: Map<number, Item> | null): Partial<Record<Cosmetic, Item>> {
  const out: Partial<Record<Cosmetic, Item>> = {};
  for (const s of COSMETICS) {
    const it = m[s] === null ? undefined : catalog?.get(m[s]);
    if (it?.slot === s) out[s] = it;
  }
  return out;
}

/** Size of a remote cat window: the cat figure (with or without bongos) plus room for emotes on top and a name tag below. */
export const remoteLayout = (scale: number, bongos = false) => {
  const u = 1.25 * scale;
  const figW = FIGURE_W * u;
  const figH = figureH(bongos) * u;
  const top = 44; // emotes float up from the head
  // The sprites end ~14 units above the figure box, so the name tag + gift chests row tucks up into it.
  const bottom = 40 - 14 * u;
  return { u, figW, figH, top, w: Math.ceil(Math.max(figW + 24, 180)), h: Math.ceil(top + figH + bottom) };
};

/**
 * Members in the player's order: the tracked ones (`order`, set by dragging in the Social tab)
 * first, in that order, then everyone else by steam id. So a joining player squeezes in at their
 * place either way, which can push the last cat out of `maxCats`.
 */
export function ordered<T extends { id: string }>(members: T[], order: string[]): T[] {
  const rank = new Map(order.map((id, i) => [id, i]));
  const tracked = members.filter((m) => rank.has(m.id)).sort((a, b) => rank.get(a.id)! - rank.get(b.id)!);
  const rest = members.filter((m) => !rank.has(m.id)).sort((a, b) => a.id.length - b.id.length || (a.id < b.id ? -1 : 1));
  return [...tracked, ...rest];
}

/** The new `order` after `a` and `b` of `members` trade places; those between them get tracked (see `moveCat`). */
export function swapCats(members: { id: string }[], order: string[], a: string, b: string): string[] {
  const list = (o: string[]) => ordered(members, o).map((m) => m.id);
  const ids = list(order);
  const [i, j] = [ids.indexOf(a), ids.indexOf(b)];
  if (i < 0 || j < 0) return order;
  const next = moveCat(ids, order, a, j);
  return moveCat(list(next), next, b, i);
}

/**
 * The new `order` after `id` is dragged to index `to` in `shown` (ids as `ordered` lists them).
 * The dragged player gets tracked, and so does every untracked one between the tracked ones and
 * its new spot (tracked stay on top); the ones it passed below that stay untracked. Tracked
 * players not here now keep their place after the one before them.
 */
export function moveCat(shown: string[], order: string[], id: string, to: number): string[] {
  const i = shown.indexOf(id);
  if (i < 0) return order;
  const count = shown.filter((m) => order.includes(m)).length + (order.includes(id) ? 0 : 1);
  const next = shown.filter((m) => m !== id);
  next.splice(to, 0, id);
  const out = next.slice(0, Math.max(to + 1, count));
  order.forEach((m, k) => {
    if (!out.includes(m)) out.splice(k ? out.indexOf(order[k - 1]) + 1 : 0, 0, m);
  });
  return out;
}

// Relative imports with an ending: `pnpm test` runs this in plain node, which knows no "@/".
import { applyPreset, CHEST_PRICE, COSMETICS, isCosmetic, SNOWBALL, toPreset, type Cosmetic, type Item } from "../lib/items.ts";
import { CAT_SCALE, type Prefs } from "../lib/prefs.ts";
import type { Friend, LobbyState, Target } from "@/lib/lobby";
import type { Score } from "@/lib/score";
import type { Kind } from "./Chest";

/** What commands know and can do. */
export type Ctx = {
  prefs: Prefs;
  update: (patch: Partial<Prefs>) => void;
  /** a Rust command */
  call: <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
  lobby: LobbyState | null;
  /** owned items */
  items: Item[];
  /** what `:name` fires: the emotes picked for the wheel and every owned consumable */
  emotes: Item[];
  /** other players whose cat shows */
  players: { id: string; name: string }[];
  /** online friends, as of when the input opened */
  friends: Friend[];
  screens: string[];
  /** chests with a token that aren't opening already */
  chests: Record<Kind, boolean>;
  emote: (item: Item, to?: Target) => void;
  resize: (scale: number) => void;
};

type Command = {
  /** the first is the main one, the rest are aliases */
  names: string[];
  hint: string;
  /** what can follow; without, nothing may */
  args?: (c: Ctx) => string[];
  /** Throws what went wrong; returns what to say when the change doesn't show by itself. */
  run: (arg: string, c: Ctx) => unknown;
};

/** For comparing names: "Party Hat" = "partyhat". */
const norm = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
/** Same name; one without any letters or digits only as it is. */
const same = (a: string, b: string) => a === b || (norm(a) !== "" && norm(a) === norm(b));
const named = <T extends { name: string }>(list: T[], name: string) =>
  list.find((x) => x.name === name) ?? list.find((x) => same(x.name, name));

/** An emote as typed after the colon: "Face Bonk Emoji" = "facebonk", "Snowball Consumable" = "snowball". */
const emoteName = (name: string) => norm(name).replace(/(.)(emoji|consumable)$/, "$1");

type BoolPref = { [K in keyof Prefs]-?: Prefs[K] extends boolean ? K : never }[keyof Prefs];
/** Turns a setting over, or `on` / `off`. `inverse`: the pref says the opposite of the label. */
const toggle = (names: string[], hint: string, label: string, key: BoolPref, inverse = false): Command => ({
  names,
  hint,
  args: () => ["on", "off"],
  run: (arg, { prefs, update }) => {
    if (!["", "on", "off"].includes(arg)) throw `/${names[0]}, or with on / off`;
    const on = arg ? arg === "on" : prefs[key] === inverse;
    update({ [key]: on !== inverse });
    return `${label} ${on ? "on" : "off"}`;
  },
});

const wearable = (c: Ctx) => c.items.filter((i) => isCosmetic(i.slot));
const reachable = (friends: Friend[]) => friends.filter((f) => f.lobby);

export const COMMANDS: Command[] = [
  {
    names: ["shuffle"],
    hint: "Random outfit",
    run: async (_, c) => c.update({ equipped: await c.call<Prefs["equipped"]>("roll_outfit") }),
  },
  {
    names: ["equip"],
    hint: "Wear a hat, skin or bongos",
    args: (c) => wearable(c).map((i) => i.name),
    run: (arg, c) => {
      if (!arg) throw "Wear what? /equip <item>";
      const it = named(wearable(c), arg);
      if (!it) throw `You have no hat, skin or bongos "${arg}"`;
      c.update({ equipped: { ...c.prefs.equipped, [it.slot as Cosmetic]: it.id } });
    },
  },
  {
    names: ["unequip"],
    hint: "Take off hat, skin or bongos",
    args: () => [...COSMETICS],
    run: (arg, c) => {
      if (!COSMETICS.includes(arg as Cosmetic)) throw "/unequip hat, skin or bongos";
      const { [arg as Cosmetic]: _, ...rest } = c.prefs.equipped;
      c.update({ equipped: rest });
    },
  },
  {
    names: ["preset"],
    hint: "Wear a saved outfit, or save this one",
    args: (c) => ["save", ...c.prefs.presets.map((_, i) => String(i + 1))],
    run: async (arg, c) => {
      if (arg === "save") {
        if (!Object.keys(c.prefs.equipped).length) throw "You wear nothing to save";
        await c.call("set_preset", { preset: toPreset(c.prefs.equipped), keep: true });
        return "Outfit saved";
      }
      // numbered as in the Wardrobe
      const p = /^\d+$/.test(arg) ? c.prefs.presets[Number(arg) - 1] : undefined;
      if (!p) throw c.prefs.presets.length ? `/preset save, or 1 to ${c.prefs.presets.length}` : "No presets yet: /preset save";
      c.update({ equipped: applyPreset(p, c.prefs.equipped, (id) => c.items.some((i) => i.id === id)) });
    },
  },
  {
    names: ["chest"],
    hint: `Open a chest, ${CHEST_PRICE} taps`,
    args: () => ["emote"],
    run: async (arg, c) => {
      if (arg && arg !== "emote") throw "/chest or /chest emote";
      const kind = arg ? "emote" : "cosmetic";
      if (!c.chests[kind]) throw "No chest ready";
      if (((await c.call<Score | null>("get_score"))?.current ?? 0) < CHEST_PRICE) throw `Needs ${CHEST_PRICE} taps`;
      c.call("open_chest", { kind }).catch(() => {}); // the `chest` event tells
    },
  },
  {
    names: ["join"],
    hint: "Lobby code or @friend",
    args: (c) => reachable(c.friends).map((f) => `@${f.name}`),
    run: async (arg, c) => {
      if (!arg || arg === "@") throw "/join CODE or /join @friend";
      if (!arg.startsWith("@")) return void (await c.call("lobby_join", { code: arg }));
      // they may have moved on since the input opened
      const friends = await c.call<Friend[]>("lobby_friends");
      const f = named(reachable(friends), arg.slice(1)) ?? named(friends, arg.slice(1));
      if (!f) throw `No friend "${arg.slice(1)}" online`;
      if (!f.lobby) throw `${f.name} is in no lobby Steam knows of`;
      if (f.lobby === c.lobby?.id) throw `You are in ${f.name}'s lobby already`;
      await c.call("lobby_join_id", { id: f.lobby });
    },
  },
  {
    names: ["leave"],
    hint: "Leave the lobby",
    run: async (_, c) => {
      if (!c.lobby) throw "Not in a lobby";
      await c.call("lobby_leave");
      return "Left the lobby";
    },
  },
  { names: ["menu"], hint: "Open the menu", run: (_, c) => c.call("open_menu").then(() => {}) },
  {
    names: ["tray"],
    hint: "Hide the cats. Back: right-click the tray icon",
    run: (_, c) => c.update({ trayOnly: true }),
  },
  toggle(["ghost"], "Clicks go through the cats", "Click-through", "alwaysSolid", true),
  {
    names: ["size"],
    hint: `${CAT_SCALE.min * 100} to ${CAT_SCALE.max * 100} %`,
    args: () => ["50", "75", "100", "125", "150", "200", "300", "400"],
    run: (arg, c) => {
      const n = /^\d+\s*%?$/.test(arg) ? parseInt(arg) / 100 : NaN;
      if (!(n >= CAT_SCALE.min && n <= CAT_SCALE.max)) throw `/size ${CAT_SCALE.min * 100} to ${CAT_SCALE.max * 100}`;
      c.resize(n);
    },
  },
  toggle(["flip"], "Mirror your cat", "Flip", "flip"),
  toggle(["lock"], "Lock your cat's position", "Lock position", "lockPosition"),
  {
    names: ["screen"],
    hint: "Move the cats to another screen",
    args: (c) => c.screens,
    run: (arg, c) => {
      const monitor = c.screens.find((s) => same(s, arg));
      if (!monitor) throw `Screens: ${c.screens.join(", ")}`;
      c.update({ monitor });
    },
  },
  {
    names: ["layout"],
    hint: "How other cats line up",
    args: () => ["row", "column", "free"],
    run: (arg, c) => {
      if (arg !== "row" && arg !== "column" && arg !== "free") throw "/layout row, column or free";
      c.update({ catLayout: arg });
    },
  },
  {
    names: ["maxcats"],
    hint: "How many other cats show, 1 to 50",
    args: () => ["1", "2", "4", "8", "12", "16", "25", "50"],
    run: (arg, c) => {
      const n = /^\d+$/.test(arg) ? Number(arg) : 0;
      if (n < 1 || n > 50) throw "/maxcats 1 to 50";
      c.update({ maxCats: n });
      return `Up to ${n} other cat${n > 1 ? "s" : ""}`;
    },
  },
  {
    names: ["random"],
    hint: "Random outfit every 15, 30 or 60 min",
    args: () => ["off", "15", "30", "60", "favorites"],
    run: (arg, c) => {
      if (arg === "favorites") {
        c.update({ randomFavorites: !c.prefs.randomFavorites });
        return `Only favorites ${c.prefs.randomFavorites ? "off" : "on"}`;
      }
      if (!["off", "15", "30", "60"].includes(arg)) throw "/random off, 15, 30, 60 or favorites";
      c.update({ randomOutfit: arg === "off" ? 0 : Number(arg) });
      return arg === "off" ? "Random outfit off" : `Random outfit every ${arg} min`;
    },
  },
  toggle(["autoequip"], "Wear new items", "Wear new items", "autoEquipDrops"),
  toggle(["mute"], "Hide others' chat bubbles", "Mute", "muteChats"),
  toggle(["pats"], "React to pats", "Pats", "receivePats"),
  toggle(["popups"], "Show others' new items", "Others' new items", "multiplayerPopups"),
  toggle(["rejoin"], "Rejoin the last lobby on start", "Rejoin last lobby", "joinLastLobby"),
  {
    names: ["autostart"],
    hint: "Start with system",
    run: async (_, c) => `Start with system ${(await c.call<boolean>("toggle_autostart")) ? "on" : "off"}`,
  },
  { names: ["logs"], hint: "Show the log file", run: (_, c) => c.call("menu_action", { id: "logs" }).then(() => {}) },
  { names: ["quit", "exit"], hint: "Quit the app", run: (_, c) => c.call("menu_action", { id: "quit" }).then(() => {}) },
];

/** Else it is chat: `:)` and `:D` are, and so is anything after a space. */
export const isCommand = (text: string) => /^(\/|:\p{L}{2})/u.test(text);

/** "/name rest" */
function split(text: string): [string, string | null] {
  const [, name, rest] = /^\/(\S*)(?:\s+(.*))?$/s.exec(text) ?? [];
  return [(name ?? "").toLowerCase(), rest ?? null];
}

/** The snowball and what follows its name in ":snowball player", if that is what `text` says. */
function snowball(text: string, c: Ctx): [Item, string] | null {
  const ball = c.emotes.find((i) => i.id === SNOWBALL);
  const [, name, player] = /^:(\S+)\s+(.*)$/s.exec(text) ?? [];
  return ball && name && emoteName(ball.name) === emoteName(name) ? [ball, player.trim()] : null;
}

/** Runs a command (see `isCommand`), exactly as typed. Throws a string for the user; may return one. */
export async function runCommand(text: string, c: Ctx): Promise<string | void> {
  if (text.startsWith(":")) {
    const thrown = snowball(text, c);
    const typed = emoteName(text);
    const item = thrown?.[0] ?? c.emotes.find((i) => emoteName(i.name) === typed);
    if (!item) throw `No emote "${text.trim()}" in your emote bar`;
    if (item.slot === "consumable" && !c.lobby) throw "Only in a lobby";
    if (item.id !== SNOWBALL) return c.emote(item);
    const player = thrown && named(c.players, thrown[1]);
    if (!player) throw thrown?.[1] ? `No cat of "${thrown[1]}" here` : "At whom? :snowball <player>";
    return c.emote(item, { cat: player.id });
  }
  const [name, rest] = split(text);
  const cmd = COMMANDS.find((x) => x.names.includes(name));
  if (!cmd) throw `Unknown command /${name}`;
  const arg = (rest ?? "").trim();
  if (arg && !cmd.args) throw `/${name} takes nothing after it`;
  const said = await cmd.run(arg, c);
  if (typeof said === "string") return said;
}

export type Suggestion = {
  /** the whole input once completed */
  text: string;
  label: string;
  hint?: string;
};
const MAX_SUGGESTIONS = 50;

/** What starts with `typed`, then what contains it. */
function matching(names: string[], typed: string): string[] {
  const t = norm(typed);
  const at = names.map((n) => [n, norm(n).indexOf(t)] as const).filter(([, i]) => i >= 0);
  return [...at.filter(([, i]) => i === 0), ...at.filter(([, i]) => i > 0)].map(([n]) => n).slice(0, MAX_SUGGESTIONS);
}

/** How `text` could go on. */
export function suggest(text: string, c: Ctx): Suggestion[] {
  if (text.startsWith(":")) {
    const thrown = snowball(text, c);
    if (thrown) return matching(c.players.map((p) => p.name), thrown[1]).map((n) => ({ text: `${text.split(/\s/)[0]} ${n}`, label: n }));
    return matching(c.emotes.map((i) => emoteName(i.name)), text.slice(1)).map((name) => {
      const it = c.emotes.find((i) => emoteName(i.name) === name)!;
      return {
        text: `:${name}${it.id === SNOWBALL ? " " : ""}`,
        label: `:${name}`,
        hint: it.slot === "consumable" ? `${it.qty} left${c.lobby ? "" : ", only in a lobby"}` : undefined,
      };
    });
  }
  if (!text.startsWith("/")) return [];
  const [name, rest] = split(text);
  if (rest === null && !/\s$/.test(text))
    return COMMANDS.flatMap((x) => {
      const n = x.names.find((n) => n.startsWith(name));
      return n ? [{ text: `/${n}${x.args ? " " : ""}`, label: `/${n}`, hint: x.hint }] : [];
    });
  const args = COMMANDS.find((x) => x.names.includes(name))?.args?.(c) ?? [];
  return matching(args, rest ?? "").map((a) => ({ text: `/${name} ${a}`, label: a }));
}

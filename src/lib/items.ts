import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit, emitTo, listen } from "@tauri-apps/api/event";

/** Raw item definition as Steam publishes it (see Rust `ItemDef`). */
type RawDef = { id: number; name: string; kind: string; tags: string; name_color: string };
type Owned = { def: number; qty: number };

export type Slot = "hat" | "skin" | "bongos" | "emote" | "consumable" | "uitheme";
/** What the cat wears, one item each, like the game's `ItemSlots.Cosmetics`. */
export const COSMETICS = ["hat", "skin", "bongos"] as const;
export type Cosmetic = (typeof COSMETICS)[number];
export const isCosmetic = (s: Slot | null): s is Cosmetic => COSMETICS.includes(s as Cosmetic);
export const QUALITIES = ["common", "uncommon", "rare", "epic", "legendary", "unique"] as const;
export type Quality = (typeof QUALITIES)[number];

export type Item = {
  id: number;
  name: string;
  slot: Slot | null;
  quality: Quality | null;
  /** quality used by duplicate exchanges (cosmetics_quality / emote_quality) */
  craftQuality: Quality | null;
  craftGroup: "cosmetics" | "emote" | null;
  event: string | null;
  color: string;
  qty: number;
};

export const QUALITY_COLORS: Record<Quality, string> = {
  common: "#B0B0B0",
  uncommon: "#5ACC3D",
  rare: "#258ED4",
  epic: "#B939DB",
  legendary: "#FFB000",
  unique: "#FF3D87",
};

/** Duplicate exchange recipes: 10 items of a quality -> 1 of the next one. */
export const CRAFT_RECIPES: Record<"cosmetics" | "emote", Partial<Record<Quality, number>>> = {
  cosmetics: { common: 16, uncommon: 17, rare: 18, epic: 19 },
  emote: { common: 30, uncommon: 31, rare: 32, epic: 33 },
};
export const CRAFT_INPUT = 10;
export type Recipe = { group: "cosmetics" | "emote"; quality: Quality };
/** Spare copies (all but one of each item) that go into that recipe. */
export const spares = (owned: Item[], { group, quality }: Recipe) =>
  owned.filter((i) => i.craftGroup === group && i.craftQuality === quality).reduce((n, i) => n + i.qty - 1, 0);
/** The first recipe we have enough spares for. */
export function craftable(owned: Item[] | null): Recipe | null {
  for (const group of ["cosmetics", "emote"] as const)
    for (const quality of QUALITIES)
      if (CRAFT_RECIPES[group][quality] && spares(owned ?? [], { group, quality }) >= CRAFT_INPUT) return { group, quality };
  return null;
}

/** Id of the "wear none" tile, like the game's "none". */
export const NONE = -1;

export const CHEST_PRICE = 1000;
export const CHEST_TOKEN = 98;
export const EMOTE_CHEST_TOKEN = 90;
/** Consumables that fly over the screen instead of floating up like an emote (see Effects.tsx). */
export const ROCKET = 903;
export const SNOWBALL = 1850;

const CDN = "https://pub-d6170922fa31462fa15463d240b18424.r2.dev/";
const file = (name: string) => name.replace(/ /g, "");
/** Inventory icon. */
export const iconUrl = (item: Pick<Item, "name">) => `${CDN}${file(item.name)}Icon.png`;
/** Full 256x256 art; `part` is "" for hats/emotes, or Left/LeftPunch/Right/RightPunch for skins (bongo parts are local, see CatFigure). */
export const artUrl = (item: Pick<Item, "name">, part = "") => `${CDN}${file(item.name)}${part}.png`;

function toItem(d: RawDef, qty: number): Item {
  const tags = Object.fromEntries(
    d.tags.split(";").filter(Boolean).map((t) => t.split(":") as [string, string]),
  );
  const cq = (tags.cosmetics_quality ?? tags.emote_quality ?? null) as Quality | null;
  return {
    id: d.id,
    name: d.name,
    slot: (tags.itemslot ?? null) as Slot | null,
    quality: (tags.quality ?? null) as Quality | null,
    craftQuality: cq,
    craftGroup: tags.cosmetics_quality ? "cosmetics" : tags.emote_quality ? "emote" : null,
    event: tags.event ?? null,
    color: d.name_color ? `#${d.name_color}` : "#FFFFFF",
    qty,
  };
}

/** Live value of a Rust getter command, kept up to date by an event of the same data. */
function useLive<T>(command: string, event: string): T | null {
  const [value, setValue] = useState<T | null>(null);
  useEffect(() => {
    invoke<T | null>(command).then((v) => v && setValue(v)).catch(() => {});
    const un = listen<T>(event, (e) => setValue(e.payload));
    return () => void un.then((f) => f());
  }, [command, event]);
  return value;
}

/**
 * All item definitions plus the owned items (qty > 0) with their counts.
 * `catalog` maps every definition id to an Item (qty 0 if not owned).
 * Both are null until Steam has delivered them.
 */
export function useItems() {
  const defs = useLive<RawDef[]>("get_catalog", "catalog");
  const owned = useLive<Owned[]>("get_inventory", "inventory");
  return useMemo(() => {
    if (!defs) return { catalog: null, owned: null };
    const qty = new Map(owned?.map((o) => [o.def, o.qty]));
    const catalog = new Map(defs.map((d) => [d.id, toItem(d, qty.get(d.id) ?? 0)]));
    return {
      catalog,
      owned: owned ? [...catalog.values()].filter((i) => i.qty > 0) : null,
    };
  }, [defs, owned]);
}

/** Tries `items` on, on our cat on the overlay, until called with none. Nothing is saved, other players don't see it. */
export const tryOn = (...items: Item[]) => void emitTo("main", "try-on", items).catch(() => {});

const FOCUS = "focus-item";
/** Opens the menu on the Wardrobe tab with item `id` selected. The menu window may not exist yet, so the id also waits in localStorage. */
export function showItem(id: number) {
  try {
    localStorage.setItem(FOCUS, String(id));
  } catch {
    // no storage (prefs wouldn't work either): nothing to focus
  }
  void emit(FOCUS, id).then(() => invoke("open_menu")).catch(() => {});
}
/** Calls `cb` with each item to show (see `showItem`): one waiting from before this window, then each new one. */
export function onShowItem(cb: (id: number) => void) {
  const take = () => {
    try {
      const v = localStorage.getItem(FOCUS);
      localStorage.removeItem(FOCUS);
      if (v) cb(Number(v));
    } catch {
      // ignore
    }
  };
  take();
  return listen(FOCUS, take);
}

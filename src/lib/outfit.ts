import { COSMETICS, type Item } from "@/lib/items";
import type { Prefs } from "@/lib/prefs";

/** Another owned, not hidden hat, skin and bongos (only favorites if set); an empty pool keeps the current one. */
export function randomOutfit(prefs: Prefs, catalog: Map<number, Item>): Prefs["equipped"] {
  const equipped = { ...prefs.equipped };
  for (const slot of COSMETICS) {
    const pool = [...catalog.values()].filter(
      (i) => i.slot === slot && i.qty > 0 && i.id !== prefs.equipped[slot] && !prefs.hidden.includes(i.id) && (!prefs.randomFavorites || prefs.favorites.includes(i.id)),
    );
    if (pool.length) equipped[slot] = pool[Math.floor(Math.random() * pool.length)].id;
  }
  return equipped;
}

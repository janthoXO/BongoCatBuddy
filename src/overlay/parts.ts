/**
 * When each part of a cat shows, fades and takes clicks. To change how a part behaves, change its
 * flags here: the components only ask `look` / `shows` and spread `clicks`.
 *
 * A cat is a ghost (hovered, clicks go through it) or solid (Alt held, or "Always solid").
 * On a solid cat every part that shows takes clicks.
 */
type Flags = {
  /** always; "pinned": while the tag is set to always show, else on hover; "solid": hovered and solid */
  show: "always" | "pinned" | "solid";
  /** see-through on a ghost */
  fades?: boolean;
  /** takes clicks on a ghost too */
  ghostClick?: boolean;
};

const PARTS = {
  cat: { show: "always", fades: true },
  /** score or name; not shown = collapsed to the dots pill */
  tag: { show: "pinned", fades: true },
  /** new items and speech bubbles, in the tag */
  popup: { show: "always", fades: true },
  /** errors, hints, resize %, in the tag */
  notice: { show: "always" },
  /** in the tag; Alt may be let go while typing */
  chatInput: { show: "always", ghostClick: true },
  /** our own ready chests */
  chest: { show: "pinned", ghostClick: true },
  /** a friend's ready chests: a stray click would cost us taps */
  giftChest: { show: "pinned", fades: true },
  chatButton: { show: "solid" },
  menuButton: { show: "solid" },
  emoteBar: { show: "solid" },
} satisfies Record<string, Flags>;

export type Part = keyof typeof PARTS;
/** `pinned`: its tag is set to always show. */
export type CatState = { hovered: boolean; ghost: boolean; pinned: boolean };

const flags = (part: Part): Flags => PARTS[part];

export const shows = (part: Part, cat: CatState) =>
  ({ always: true, pinned: cat.pinned || cat.hovered, solid: cat.hovered && !cat.ghost })[flags(part).show];

/** Opacity class. Hidden parts stay mounted, so the layout stays put; `opacity-0` takes no clicks (see `set_hit_rects`). */
export const look = (part: Part, cat: CatState) =>
  !shows(part, cat) ? "opacity-0" : cat.ghost && flags(part).fades ? "opacity-40" : "";

/** Spread on what takes the click: tells the hit testing whether it does on a ghost too. */
export const clicks = (part: Part) => ({ "data-ghost-click": flags(part).ghostClick });

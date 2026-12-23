import { useEffect, useLayoutEffect, useRef, useState, type ComponentProps } from "react";
import { availableMonitors, getCurrentWindow, primaryMonitor } from "@tauri-apps/api/window";
import { LogicalPosition, LogicalSize } from "@tauri-apps/api/dpi";
import { Heart, Menu, MessageCircle, PawPrint } from "lucide-react";
import { useItems, COSMETICS, isCosmetic, CHEST_TOKEN, EMOTE_CHEST_TOKEN, iconUrl, QUALITY_COLORS, ROCKET, showItem, SNOWBALL, type Item } from "@/lib/items";
import { ALT, CAT_SCALE, MAX_WHEEL_EMOTES, usePrefs, type Prefs } from "@/lib/prefs";
import { useScore } from "@/lib/score";
import Chest, { type Won } from "./Chest";
import { GHOST, Tag, type TagEvent } from "./Tag";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { CatFigure, FIGURE_W, figureH } from "@/components/CatFigure";
import { EmoteParticle } from "@/components/EmoteParticle";
import { CH, formatThrow, lobbySend, MAX_SPEECH, onLobbyMsg, ordered, outfitOf, parseEmote, remoteLayout, swapCats, useLobby, type Member, type Target } from "@/lib/lobby";
import { randomOutfit } from "@/lib/outfit";
import { Effects, Held, targetAt, type Point, type Shot } from "./Effects";
import { RemoteCat } from "./RemoteCat";
import { maskOf, onMask, remeasure } from "@/lib/mask";

const UNIT = 1.25; // px per unit at catScale 1
const HIT_MS = 100;

// Cat box in units = the figure (see CatFigure); taller with bongos.
const BOX_W = FIGURE_W;
// Fixed px (not scaled) around the cat box.
const SIDE = 30; // each side margin: room for the score row with its chests and buttons
const TOP = 0; // nothing reserved above the box: the emote bar overlaps its empty hat area
const ART_END = 14; // units: the cat art ends this far above the figure box; the score row tucks up into it
const WHEEL_W = 8 * 24 + 7 * 2 + 4; // widest emote bar: 8 emotes
const BOTTOM = 52; // score row + notice

export const layout = (scale: number, bongos = false) => {
  const u = UNIT * scale;
  const boxW = BOX_W * u;
  const boxH = figureH(bongos) * u;
  return {
    u, boxW, boxH,
    w: Math.ceil(Math.max(boxW + 2 * SIDE, WHEEL_W)),
    h: Math.ceil(TOP + boxH + BOTTOM),
  };
};

type Pos = [number, number];
type Rect = { x: number; y: number; w: number; h: number };

const PAD = 24; // room around the cats for floating emotes and hearts
// Room left and right of the cats: a tag grown to its widest pushes its chests / buttons out this
// far (see `Tag`); growing the window to the left instead would make the cats jump.
const PAD_X = 60;

const union = (a: Rect, b: Rect): Rect => {
  const x = Math.min(a.x, b.x);
  const y = Math.min(a.y, b.y);
  return { x, y, w: Math.max(a.x + a.w, b.x + b.w) - x, h: Math.max(a.y + a.h, b.y + b.h) - y };
};
const grow = (r: Rect, bx: number, by: number): Rect => ({ x: r.x - bx, y: r.y - by, w: r.w + 2 * bx, h: r.h + 2 * by });

const SNAP = 8; // px: a dragged cat this close to a screen edge or another cat's line jumps onto it

/**
 * PowerPoint-style magnet for a `w x h` box at `p`, per axis: the box onto a screen edge or the
 * screen center, or its cat (`fig`, inside the box) edge/center onto another cat's, nearest within SNAP.
 */
function snap(p: Pos, w: number, h: number, fig: Rect, cats: Rect[], S: Rect & { top: number }): Pos {
  const lines = (a: number, len: number) => [a, a + len / 2, a + len];
  const axis = (v: number, screen: number[], cat: number[], at: number, len: number) => {
    const c = [...screen, ...cat.flatMap((l) => lines(at, len).map((o) => l - o))]
      .reduce((a, b) => (Math.abs(b - v) < Math.abs(a - v) ? b : a), Infinity);
    return Math.abs(c - v) <= SNAP ? c : v;
  };
  return [
    axis(p[0], [0, (S.w - w) / 2, S.w - w], cats.flatMap((r) => lines(r.x, r.w)), fig.x, fig.w),
    axis(p[1], [S.top, (S.top + S.h - h) / 2, S.h - h], cats.flatMap((r) => lines(r.y, r.h)), fig.y, fig.h),
  ];
}

const GAP = 6; // px between what neighbouring cats show

/**
 * Spots (box positions) for other cats lined up from ours, `GAP` apart by what each cat really
 * shows: `occ[i]` (and `meOcc`) is that part inside its box (sprites and bars, see `occupied`). A
 * row runs along x with feet level with ours (`meFeet`, and `feet` px down inside a box), a column
 * along y with box centers aligned. Each line first grows toward the side of the screen with more
 * room, then toward the other side; a full line wraps to the next one, also toward more room, the
 * widest/tallest cat apart, whose first cat sits level with ours.
 */
function lineSpots(column: boolean, me: Rect, meOcc: Rect, meFeet: number, occ: Rect[], w: number, feet: number, S: Rect & { top: number }) {
  const mine = { x: me.x + meOcc.x, y: me.y + meOcc.y, w: meOcc.w, h: meOcc.h };
  const dx = mine.x + mine.w / 2 < S.w / 2 ? 1 : -1;
  const dy = mine.y + mine.h / 2 < (S.top + S.h) / 2 ? 1 : -1;
  const d = column ? dy : dx;
  const line = Math.max(...occ.map((o) => (column ? o.w : o.h))) + GAP;
  const along = (r: Rect) => (column ? [r.y, r.h] : [r.x, r.w]);
  const [lo, hi] = column ? [S.top, S.h] : [0, S.w];
  const [ma, ml] = along(mine);
  const spots: Pos[] = [];
  let k = 0; // line
  let span: Pos | null = [ma, ma + ml]; // what the line covers so far, along it; null = empty
  let dir = d; // side it grows to now
  for (const o of occ) {
    const [a, len] = along(o);
    for (;;) {
      const at: number = !span ? ma + (ml - len) / 2 - a : dir > 0 ? span[1] + GAP - a : span[0] - GAP - a - len;
      // off screen along the line: other side, then next line; a line always gets one cat so this
      // ends (too small a screen: overlap). Across it the spots are clamped onto the screen later.
      if (span && (at + a < lo || at + a + len > hi)) {
        if (dir === d) dir = -d;
        else [k, span, dir] = [k + 1, null, d];
        continue;
      }
      const across = column ? me.x + (me.w - w) / 2 + dx * k * line : meFeet - feet + dy * k * line;
      spots.push(column ? [across, at] : [at, across]);
      span = span ? [Math.min(span[0], at + a), Math.max(span[1], at + a + len)] : [at + a, at + a + len];
      break;
    }
  }
  return spots;
}

/** `el`'s layout box inside `box` (an ancestor), ignoring CSS transforms like bobbing or squish. */
function offsetIn(el: HTMLElement, box: HTMLElement): Rect {
  let [x, y] = [0, 0];
  for (let e: HTMLElement | null = el; e && e !== box; e = e.offsetParent as HTMLElement | null) {
    x += e.offsetLeft;
    y += e.offsetTop;
  }
  return { x, y, w: el.offsetWidth, h: el.offsetHeight };
}

/**
 * What a cat box really shows, inside it: its sprites' opaque cells (each whole sprite until its
 * mask is in) and its bars (`data-solid`, buttons). Not what floats (`data-float`: the emote bar,
 * a tag grown into an event, see `Tag`), which comes and goes; the layout must not move then.
 */
function occupied(box: HTMLElement): Rect | null {
  const parts: Rect[] = [];
  for (const fig of box.querySelectorAll<HTMLElement>("[data-figure]")) {
    const f = offsetIn(fig, box);
    const flip = fig.hasAttribute("data-flip");
    for (const img of fig.querySelectorAll("img")) {
      const r = offsetIn(img, fig);
      for (const [x, y, w, h] of maskOf(img.src) ?? [[0, 0, 1, 1]]) {
        const px = r.x + x * r.w;
        parts.push({ x: f.x + (flip ? f.w - px - w * r.w : px), y: f.y + r.y + y * r.h, w: w * r.w, h: h * r.h });
      }
    }
  }
  for (const el of box.querySelectorAll<HTMLElement>(":is([data-solid], button, input):not([data-float] *)")) {
    const r = offsetIn(el, box);
    if (r.w && r.h) parts.push(r);
  }
  return parts.length ? parts.reduce(union) : null;
}

type Particle = { k: number; item: Item };
type Popup = { k: number } & Won;
const MAX_SHOTS = 30; // rockets and snowballs in the air; more drop the oldest

/** Our cat. It listens to taps itself, so a tap renders this and not the whole overlay. */
function MyCat(props: Omit<ComponentProps<typeof CatFigure>, "left" | "right">) {
  const [left, setLeft] = useState(false);
  const [right, setRight] = useState(false);
  const wasLeft = useRef(false);
  const punching = useRef({ left: false, right: false });
  useEffect(() => {
    const punch = (side: "left" | "right") => {
      if (punching.current[side]) return;
      punching.current[side] = true;
      (side === "left" ? setLeft : setRight)(true);
      setTimeout(() => {
        punching.current[side] = false;
        (side === "left" ? setLeft : setRight)(false);
      }, HIT_MS);
    };
    const un = listen<number>("tap", () => {
      punch(wasLeft.current ? "right" : "left");
      wasLeft.current = !wasLeft.current;
    });
    return () => void un.then((f) => f());
  }, []);
  return <CatFigure {...props} left={left} right={right} />;
}

function ScoreText({ title }: { title: string }) {
  const score = useScore((s) => s);
  return (
    <span
      title={`${score ? `Lifetime: ${score.lifetime}\n` : ""}${title}`}
      className="flex items-center gap-1 px-2 text-sm font-medium leading-6 tabular-nums"
    >
      <PawPrint className="size-3.5 text-muted-foreground" />
      {score ? score.current.toLocaleString("en-US").replace(/,/g, " ") : "…"}
    </span>
  );
}

export default function Overlay() {
  const [prefs, update] = usePrefs();
  const { catalog } = useItems();
  const [error, setError] = useState<string | null>(null);
  const [flash, setFlash] = useState<string | null>(null);
  // What the mouse is over ("me", a steam id, `tag:` + either) and whether Alt is held, or null.
  // Comes from Rust, which also turns click-through off over what is solid (see `set_hit_rects`).
  const [over, setOver] = useState<[string, boolean] | null>(null);
  const [hover, alt] = over ?? [null, false];
  // left button down on the overlay
  const [pressed, setPressed] = useState(false);
  // The screen the cats live on (logical px, `top` = below the menu bar) and where the overlay
  // window really is on it. Cat positions are screen px, drawn relative to the window, which
  // only covers the cats (a full-screen transparent window costs ~150 MB of graphics memory).
  const [screen, setScreen] = useState<Rect & { top: number } | null>(null);
  const [win, setWin] = useState<Rect | null>(null);
  // Window rect when a native window drag started (moving the whole window, see below).
  const [nativeFrom, setNativeFrom] = useState<Rect | null>(null);
  const [drag, setDrag] = useState<{ id: string; dx: number; dy: number } | null>(null);
  // what each cat box really shows, by id (see `occupied`)
  const [occ, setOcc] = useState<Record<string, Rect>>({});
  // lowest screen y any tag shows or grows to (see `Tag`)
  const [reach, setReach] = useState(0);
  const dragged = useRef(false);
  // Alt + scroll changes the size right now
  const [resizing, setResizing] = useState(false);
  const resize = useRef({ raw: 1, timer: 0 }); // `raw`: the size before rounding to a step
  const [particles, setParticles] = useState<Particle[]>([]);
  const [shots, setShots] = useState<Shot[]>([]);
  // the snowball being dragged out of the emote bar, in screen px
  const [aim, setAim] = useState<{ item: Item; at: Point } | null>(null);
  const stage = useRef<HTMLDivElement>(null);
  const throwAt = useRef((_item: Item, _at: Point) => {});
  // snowball hits on other cats, by steam id
  const [hits, setHits] = useState<Record<string, number>>({});
  const [queue, setQueue] = useState<Popup[]>([]);
  const lobby = useLobby();
  const [chestReady, setChestReady] = useState({ cosmetic: false, emote: false });
  const [gift, setGift] = useState({ cosmetic: 0, emote: 0 });
  const [hearts, setHearts] = useState<number[]>([]);
  const [squish, setSquish] = useState(false);
  const [typing, setTyping] = useState(false);
  const [speech, setSpeech] = useState<{ k: number; text: string } | null>(null);
  const seq = useRef(0);

  const owned = (id?: number) => {
    const it = id === undefined ? undefined : catalog?.get(id);
    return it && it.qty > 0 ? it : undefined;
  };
  const skin = owned(prefs.equipped.skin);
  const hatItem = owned(prefs.equipped.hat);
  const bongos = owned(prefs.equipped.bongos);
  // no emotes picked in the inventory: no emote bar
  const wheelItems = prefs.emotes
    .map((id) => owned(id))
    .filter((i): i is Item => !!i)
    .slice(0, MAX_WHEEL_EMOTES);
  const wheelKey = wheelItems.map((i) => i.id).join();

  const L = layout(prefs.catScale, !!bongos);

  useEffect(() => {
    (async () => {
      const all = await availableMonitors();
      const m = all.find((x) => x.name === prefs.monitor) ?? (await primaryMonitor()) ?? all[0];
      if (!m) return;
      const sf = m.scaleFactor;
      setScreen({
        x: m.position.x / sf,
        y: m.position.y / sf,
        w: m.size.width / sf,
        h: m.size.height / sf,
        top: (m.workArea.position.y - m.position.y) / sf,
      });
    })().catch(() => {});
  }, [prefs.monitor]);
  useEffect(() => {
    if (!screen) return;
    const w = getCurrentWindow();
    const read = async () => {
      const sf = await w.scaleFactor();
      const p = (await w.outerPosition()).toLogical(sf);
      const s = (await w.innerSize()).toLogical(sf);
      setWin({ x: p.x - screen.x, y: p.y - screen.y, w: s.width, h: s.height });
    };
    void read();
    const un = [w.onMoved(read), w.onResized(read)];
    return () => un.forEach((u) => void u.then((f) => f()));
  }, [screen]);

  const S = screen ?? { x: 0, y: 0, w: innerWidth, h: innerHeight, top: 0 };
  // Without bongos: where feet are, so cats line up by their bodies; bongos hang below.
  const R = remoteLayout(prefs.catScale);
  const L0 = layout(prefs.catScale);
  const remote = (m: Member) => remoteLayout(prefs.catScale, !!outfitOf(m, catalog).bongos);
  const clamp = ([x, y]: Pos, w: number, h: number): Pos => [
    Math.max(0, Math.min(x, S.w - w)),
    Math.max(S.top, Math.min(y, S.h - h)),
  ];
  const at = (id: string, [x, y]: Pos): Pos => (drag?.id === id ? [x + drag.dx, y + drag.dy] : [x, y]);
  const myBase = clamp(prefs.myPos ?? [S.w - L.w - 40, S.h - L.h - 80], L.w, L.h);
  // during a native drag our cat rides along with the window
  const shift: Pos = nativeFrom && win ? [win.x - nativeFrom.x, win.y - nativeFrom.y] : [0, 0];
  const me = at("me", [myBase[0] + shift[0], myBase[1] + shift[1]]);
  const others = lobby
    ? ordered(lobby.members, prefs.catOrder).filter((m) => m.id !== lobby.me && !prefs.hiddenPlayers.includes(m.id)).slice(0, prefs.maxCats)
    : [];
  // The cat art ends 14 units above the figure's bottom (see remoteLayout). What each box really
  // shows is measured after rendering (`occ`); until then the whole box counts.
  const spots = lineSpots(
    prefs.catLayout === "column", { x: me[0], y: me[1], w: L.w, h: L.h }, occ.me ?? { x: 0, y: 0, w: L.w, h: L.h },
    me[1] + TOP + L0.boxH - 14 * L.u, others.map((m) => occ[m.id] ?? { x: 0, y: 0, w: R.w, h: remote(m).h }), R.w, R.top + R.figH - 14 * R.u, S,
  );
  const free = prefs.catLayout === "free";
  const placed = others.map((m, i) => {
    const r = remote(m);
    const base = clamp(free ? (prefs.catPos[m.id] ?? spots[i]) : spots[i], r.w, r.h);
    const fig: Rect = { x: (r.w - r.figW) / 2, y: r.top, w: r.figW, h: r.figH };
    return { m, r, fig, base, at: at(m.id, base) };
  });
  // where the cat art sits inside each box, and every cat on screen (snap targets)
  const myFig: Rect = { x: (L.w - L.boxW) / 2, y: TOP, w: L.boxW, h: L.boxH };
  const figs = [
    { id: "me", ...myFig, x: me[0] + myFig.x, y: me[1] + myFig.y },
    ...placed.map((o) => ({ id: o.m.id, ...o.fig, x: o.at[0] + o.fig.x, y: o.at[1] + o.fig.y })),
  ];

  // A friend's cat dragged onto another friend's: letting go swaps them.
  const held = placed.find((o) => o.m.id === drag?.id);
  const swapWith = held && placed.find((o) =>
    o !== held &&
    Math.abs(held.at[0] - o.at[0]) < held.r.figW / 3 &&
    Math.abs(held.at[1] - o.at[1]) < held.r.figH / 3)?.m.id;
  const swap = useRef(swapWith);
  swap.current = swapWith;

  // The window covers just the cats. Moving its left/top edge makes the cats jump for a frame
  // or two (the window moves before WebKit repaints), so drags avoid that: our cat alone drags
  // the whole window natively; with other cats the window first stretches over the screen once
  // and the drag happens inside it, so a row or column can re-flow live (a native drag keeps the
  // window's size and would cut off cats that move to the other side).
  // A tag grown into an event may reach below the cats (`reach`, screen y): the window covers it too.
  const cats = placed.reduce((r, o) => union(r, { x: o.at[0], y: o.at[1], w: o.r.w, h: o.r.h }), { x: me[0], y: me[1], w: L.w, h: L.h });
  const tight = grow(union(cats, { ...cats, h: Math.max(cats.h, reach - cats.y) }), PAD_X, PAD);
  const fit = (r: Rect): Rect => {
    const x = Math.max(0, r.x);
    const y = Math.max(S.top, r.y);
    return { x, y, w: Math.min(S.w, r.x + r.w) - x, h: Math.min(S.h, r.y + r.h) - y };
  };
  // Rockets and snowballs fly over the whole screen: the window covers it that long, like in a drag.
  const full = !!drag || !!aim || resizing || shots.length > 0;
  const want = fit(full ? { x: 0, y: 0, w: S.w, h: S.h } : tight);
  const wantKey = [want.x, want.y, want.w, want.h].map(Math.round).join();
  useEffect(() => {
    if (!screen || nativeFrom) return;
    const w = getCurrentWindow();
    void w
      .setPosition(new LogicalPosition(screen.x + want.x, screen.y + want.y))
      .then(() => w.setSize(new LogicalSize(want.w, want.h)))
      .catch(() => {});
  }, [wantKey, screen, nativeFrom]);
  const [ox, oy] = win ? [win.x, win.y] : [want.x, want.y];

  const wholeWindow = placed.length === 0 && !full;
  const startWindowDrag = (e: React.PointerEvent) => {
    if (e.button !== 0 || !win) return;
    setNativeFrom(win);
    getCurrentWindow().startDragging().catch(() => setNativeFrom(null));
  };
  // Clicking the score shows or hides it (hidden: only on hover).
  const toggleBar = () => update({ hideCounter: !prefs.hideCounter });
  // Rust reports the release (the page never sees it during a native drag, nor the click): save
  // where we are, snapped to the screen edges unless Shift is held. The other cats follow ours, so
  // no cat lines. Not moved: a click, which does nothing.
  const endNative = useRef((_shift: boolean) => {});
  endNative.current = (shiftKey) => {
    if (!nativeFrom) return;
    if (shift[0] || shift[1]) update({ myPos: clamp(shiftKey ? me : snap(me, L.w, L.h, myFig, [], S), L.w, L.h) });
    setNativeFrom(null);
  };
  useEffect(() => {
    const down = (e: PointerEvent) => e.button === 0 && setPressed(true);
    const up = () => setPressed(false);
    addEventListener("pointerdown", down, true);
    addEventListener("pointerup", up, true);
    addEventListener("pointercancel", up, true);
    const un = listen<boolean>("mouse-up", (e) => {
      endNative.current(e.payload);
      setTimeout(up, 100); // the page's own pointerup, if any, comes first
    });
    return () => {
      removeEventListener("pointerdown", down, true);
      removeEventListener("pointerup", up, true);
      removeEventListener("pointercancel", up, true);
      void un.then((f) => f());
    };
  }, []);

  /**
   * Drags a box with the pointer, snapping to the screen and the other cats unless Shift is held;
   * under 4px of movement it stays a click (see `dragged`). In a row or column another cat goes
   * back to its spot, unless dropped on one to swap with.
   */
  const startDrag = (id: string, from: Pos, w: number, h: number, fig: Rect) => (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    // screen coordinates: the window may move under the pointer while it grows
    const [sx, sy] = [e.screenX, e.screenY];
    // in a row or column the other cats follow ours: only the screen to snap to
    const cats = free ? figs.filter((f) => f.id !== id) : [];
    // free layout: every cat stays where it is, also the ones still in their first spot (those
    // follow ours), so they are saved once the drag really starts
    const pinned = { ...prefs.catPos, ...Object.fromEntries(placed.map((o) => [o.m.id, o.base])) };
    let last: { dx: number; dy: number } | null = null;
    dragged.current = false;
    const move = (ev: PointerEvent) => {
      const [dx, dy] = [ev.screenX - sx, ev.screenY - sy];
      if (!last && Math.hypot(dx, dy) < 4) return;
      if (!last && free) update({ catPos: pinned });
      const p: Pos = [from[0] + dx, from[1] + dy];
      const [x, y] = ev.shiftKey ? p : snap(p, w, h, fig, cats, S);
      last = { dx: x - from[0], dy: y - from[1] };
      dragged.current = true;
      setDrag({ id, ...last });
    };
    const up = () => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", up);
      setDrag(null);
      if (!last) return;
      const p = clamp([from[0] + last.dx, from[1] + last.dy], w, h);
      const other = swap.current;
      if (id === "me") update({ myPos: p });
      else if (free) update({ catPos: other ? { ...pinned, [id]: pinned[other], [other]: pinned[id] } : { ...pinned, [id]: p } });
      else if (other && lobby) update({ catOrder: swapCats(lobby.members.filter((m) => m.id !== lobby.me), prefs.catOrder, id, other) });
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  };

  /**
   * Alt + scroll over a cat resizes all of them, each around its feet. The window covers the screen
   * meanwhile, like in a drag, and keeps the mouse when a shrinking cat leaves the cursor.
   */
  const onWheel = (e: React.WheelEvent) => {
    if (!(alt || resizing) || pressed || drag || aim || nativeFrom) return;
    // a long bubble scrolls instead
    if (!resizing && (e.target as Element).closest("[data-hit^='tag:']")?.querySelector(".tag-fade")) return;
    const r = resize.current;
    if (!r.timer) r.raw = prefs.catScale;
    clearTimeout(r.timer);
    r.timer = setTimeout(() => {
      r.timer = 0;
      setResizing(false);
    }, 600);
    setResizing(true);
    r.raw = Math.min(CAT_SCALE.max, Math.max(CAT_SCALE.min, r.raw - e.deltaY * 0.001)); // a wheel notch: ~10%
    const next = Number((Math.round(r.raw / CAT_SCALE.step) * CAT_SCALE.step).toFixed(2));
    if (next === prefs.catScale) return;
    const move = ([x, y]: Pos, from: Pos, to: Pos): Pos => [x + from[0] - to[0], y + from[1] - to[1]];
    const myFeet = (l: typeof L0): Pos => [l.w / 2, l.boxH - ART_END * l.u];
    const feet = (l: typeof R): Pos => [l.w / 2, l.figH - ART_END * l.u];
    const [L1, R1] = [layout(next), remoteLayout(next)];
    update({
      catScale: next,
      myPos: move(prefs.myPos ?? myBase, myFeet(L0), myFeet(L1)),
      catPos: Object.fromEntries(Object.entries(prefs.catPos).map(([id, p]) => [id, move(p, feet(R), feet(R1))])),
    });
  };

  // Tell Rust where the boxes are after every render that moved one. Rust hovers the first rect
  // under the cursor: tags first (see `Tag`), then ours, since other boxes may overlap it (column).
  // Clicks only land on what is solid: each sprite's opaque cells (its whole square until its
  // mask is in) and the visible buttons; the rest of a box only hovers, clicks there go through.
  // Without Alt even that is limited to what hangs off the tags (chests, chat, menu) and the open
  // chat input, unless the cats are set to be always solid.
  const lastHit = useRef("");
  const [, setMasks] = useState(0);
  useEffect(() => onMask(() => setMasks((n) => n + 1)), []);
  useLayoutEffect(() => {
    // tags first (a grown one lies over other boxes), higher on screen first like they stack
    const tag = (el: HTMLElement) => el.dataset.hit!.startsWith("tag:");
    const els = [...document.querySelectorAll<HTMLElement>("[data-hit]")];
    const tags = els.filter(tag).map((el) => [el, el.getBoundingClientRect()] as const).sort((a, b) => a[1].y - b[1].y);
    const boxes = [...els.filter((el) => el.dataset.hit === "me"), ...els.filter((el) => el.dataset.hit !== "me" && !tag(el))];
    const rects = [...tags, ...boxes.map((el) => [el, el.getBoundingClientRect()] as const)].map(([el, r]) => [el.dataset.hit, r.x, r.y, r.width, r.height]);
    const solid = [...document.querySelectorAll<HTMLElement>("[data-hit] [data-figure] img, [data-hit] [data-solid], [data-hit] button:not(.opacity-0), [data-hit] input")]
      .flatMap((el) => {
        const always = prefs.alwaysSolid || el.matches(".tag-side button, input");
        const rect = (...r: number[]) => [...r.map(Math.round), always];
        const r = el.getBoundingClientRect();
        const m = el instanceof HTMLImageElement ? maskOf(el.src) : null;
        if (!m) return [rect(r.x, r.y, r.width, r.height)];
        const flip = !!el.closest("[data-flip]");
        return m.map(([x, y, w, h]) => rect(r.x + (flip ? 1 - x - w : x) * r.width, r.y + y * r.height, w * r.width, h * r.height));
      });
    const shown = Object.fromEntries(boxes.flatMap((el) => {
      const r = occupied(el);
      return r ? [[el.dataset.hit!, r]] : [];
    }));
    if (JSON.stringify(shown) !== JSON.stringify(occ)) setOcc(shown);
    const low = Math.ceil(oy + Math.max(0, ...[...document.querySelectorAll("[data-extent]")].map((el) => el.getBoundingClientRect().bottom)));
    if (low !== reach) setReach(low);
    // letting go of Alt meanwhile must not end it
    const hold = pressed || !!drag || !!aim || !!nativeFrom || resizing;
    const json = JSON.stringify([rects, solid, hold]);
    if (json === lastHit.current) return;
    lastHit.current = json;
    invoke("set_hit_rects", { rects, solid, hold }).catch(() => {});
  });

  // Multiplayer: what others see of us, and what they send us.
  useEffect(() => {
    if (!catalog) return;
    const data = {
      hat: String(hatItem?.id ?? -1),
      skin: String(skin?.id ?? -1),
      bongos: String(bongos?.id ?? -1),
      // the game only shows emotes (and outfit items) it can check we own, see `lobby::proof`
      item_proof_emotes: wheelItems.filter((i) => i.slot === "emote").map((i) => i.id).join(","),
      chest_ready: String(chestReady.cosmetic),
      emote_chest_ready: String(chestReady.emote),
    };
    invoke("lobby_set_me", { data }).catch(() => {});
  }, [catalog, hatItem?.id, skin?.id, bongos?.id, wheelKey, chestReady]);
  useEffect(() => {
    if (prefs.joinLastLobby && prefs.lastLobby)
      invoke("lobby_join_id", { id: prefs.lastLobby }).catch(() => update({ lastLobby: undefined }));
  }, []);
  useEffect(() => {
    if (!lobby) setAim(null);
    if (lobby && lobby.id !== prefs.lastLobby) update({ lastLobby: lobby.id });
  }, [lobby?.id]);
  const getSquished = () => {
    setSquish(true);
    setTimeout(() => setSquish(false), 700);
  };
  const shoot = (s: Omit<Shot, "k">) => setShots((all) => [...all, { ...s, k: ++seq.current }].slice(-MAX_SHOTS));
  const live = useRef({ me: "", receivePats: true, catalog, shown: [] as string[] });
  live.current = { me: lobby?.me ?? "", receivePats: prefs.receivePats, catalog, shown: others.map((m) => m.id) };
  useEffect(() => {
    const un = onLobbyMsg((m) => {
      const { me, receivePats } = live.current;
      if (m.channel === CH.pat && m.message === me && receivePats) {
        getSquished();
        const k = ++seq.current;
        setHearts((h) => [...h, k]);
        setTimeout(() => setHearts((h) => h.filter((x) => x !== k)), 1500);
      } else if (m.channel === CH.openChest) {
        const [target, type] = m.message.split(":");
        if (target === me) {
          const kind = type === "1" ? "emote" : "cosmetic";
          setGift((g) => ({ ...g, [kind]: g[kind] + 1 }));
        }
      } else if (m.channel === CH.emote) {
        // the cat itself shows the other emotes (RemoteCat)
        const { catalog, shown } = live.current;
        const e = parseEmote(m.message);
        const item = e && catalog?.get(e.id);
        if (!item || !shown.includes(m.from)) return;
        if (item.id === ROCKET) shoot({ item, from: m.from });
        else if (item.id === SNOWBALL && e.to) {
          const to = "cat" in e.to && e.to.cat === me ? { cat: "me" } : e.to;
          if (!("cat" in to) || to.cat === "me" || shown.includes(to.cat)) shoot({ item, from: m.from, to });
        }
      }
    });
    return () => void un.then((f) => f());
  }, []);
  const say = (text: string) => {
    setTyping(false);
    text = text.trim().slice(0, MAX_SPEECH);
    if (!text) return;
    setSpeech({ k: ++seq.current, text });
    void lobbySend(CH.speech, text);
  };

  useEffect(() => {
    invoke("set_ignore_mouse", { ignore: prefs.ignoreMouse }).catch(() => {});
  }, [prefs.ignoreMouse]);

  // Random outfit, like the game's hat randomizer: every N minutes another owned, not hidden
  // hat, skin and bongos (only favorites if set). Reads the latest prefs/catalog so they don't restart the timer.
  const outfit = useRef({ prefs, catalog });
  outfit.current = { prefs, catalog };
  useEffect(() => {
    if (!prefs.randomOutfit) return;
    const t = setInterval(() => {
      const { prefs: p, catalog: c } = outfit.current;
      if (!c) return;
      update({ equipped: randomOutfit(p, c) });
    }, prefs.randomOutfit * 60_000);
    return () => clearInterval(t);
  }, [prefs.randomOutfit]);

  // The game keeps its outfit in its own prefs (equipped ids); we share it. Once Steam is up
  // (catalog), take the game's when it changed since we last synced (worn in the game meanwhile),
  // else it gets ours. Game not installed: Err, ours stays local only. Checked again on every start.
  const [gameSync, setGameSync] = useState(false);
  const askedGame = useRef(false);
  const same = (a?: number[], b?: number[]) => !!a && !!b && a.join() === b.join();
  useEffect(() => {
    if (!catalog || askedGame.current) return;
    askedGame.current = true;
    invoke<number[] | null>("game_outfit")
      .then((ids) => {
        const g = ids && [...new Set(ids)].sort((a, b) => a - b);
        if (g && !same(g, outfit.current.prefs.gameOutfit)) {
          const equipped: Prefs["equipped"] = {};
          for (const id of g) {
            const slot = catalog.get(id)?.slot ?? null;
            if (isCosmetic(slot)) equipped[slot] = id;
          }
          update({ equipped, gameOutfit: g });
        }
        setGameSync(true);
      })
      .catch(() => {});
  }, [catalog]);
  const wear = COSMETICS.flatMap((s) => prefs.equipped[s] ?? []).sort((a, b) => a - b);
  useEffect(() => {
    if (!gameSync || same(wear, prefs.gameOutfit)) return;
    invoke("set_game_outfit", { ids: wear })
      .then(() => update({ gameOutfit: wear }))
      .catch(() => {});
  }, [gameSync, wear.join()]);

  useEffect(() => {
    invoke<string | null>("get_notice").then(setError).catch(() => {});

    const unlisten = [
      listen<string>("notice", (e) => setError(e.payload)),
      listen<[string, boolean] | null>("hover", (e) => setOver(e.payload)),
      listen<string>("lobby-error", (e) => {
        setFlash(e.payload);
        setTimeout(() => setFlash(null), 4000);
      }),
    ];
    return () => unlisten.forEach((p) => p.then((f) => f()));
  }, []);


  const onWon = (won: Won[]) => {
    // the cosmetic first, the consumable an event adds after it
    const extra = (w: Won) => Number(catalog?.get(w.id)?.slot === "consumable");
    const items = [...won].sort((a, b) => extra(a) - extra(b));
    setQueue((q) => [...q, ...items.map((w) => ({ k: ++seq.current, ...w }))]);
    const equipped = { ...prefs.equipped };
    for (const { id } of items) {
      void lobbySend(CH.item, String(id));
      const slot = catalog?.get(id)?.slot ?? null;
      if (isCosmetic(slot)) equipped[slot] = id;
    }
    if (prefs.autoEquipDrops) update({ equipped });
  };
  const head = queue[0];
  const won = head && (catalog?.get(head.id) ?? null);

  const useEmote = (item: Item, to?: Target) => {
    if (item.slot === "consumable" && !lobby) return; // would be used up with nobody to see it
    if (item.id === ROCKET || to) shoot({ item, from: "me", to });
    else {
      const k = ++seq.current;
      setParticles((p) => [...p, { k, item }]);
      setTimeout(() => setParticles((p) => p.filter((x) => x.k !== k)), 1500);
    }
    void lobbySend(CH.emote, to ? formatThrow(item.id, to) : String(item.id));
    invoke("use_emote", { def: item.id }).catch((e) => {
      setFlash(String(e));
      setTimeout(() => setFlash(null), 3000);
    });
  };

  /**
   * Drags a snowball out of the emote bar and throws it where it is let go. Right click, Escape or
   * losing focus cancels. Mouse events, not pointer ones: those don't report a second button. The
   * listeners stay until the left button is up, so a cancelling right click opens no menu.
   */
  const startThrow = (item: Item) => (e: React.MouseEvent) => {
    if (e.button !== 0) return;
    const [sx, sy] = [e.screenX, e.screenY];
    let state: "pressed" | "dragging" | "cancelled" = "pressed";
    // the stage starts at the screen's corner, wherever the window is by now
    const at = (ev: MouseEvent): Point => {
      const r = stage.current!.getBoundingClientRect();
      return [ev.clientX - r.x, ev.clientY - r.y];
    };
    const move = (ev: MouseEvent) => {
      if (!(ev.buttons & 1)) {
        // let go where we didn't see it
        off.abort();
        return setAim(null);
      }
      if (state === "pressed" && Math.hypot(ev.screenX - sx, ev.screenY - sy) >= 4) {
        state = "dragging";
        void getCurrentWindow().setFocus().catch(() => {}); // Escape needs it
      }
      if (state === "dragging") setAim({ item, at: at(ev) });
    };
    const cancel = () => {
      state = "cancelled";
      setAim(null);
    };
    const down = (ev: MouseEvent) => ev.button === 2 && cancel();
    const menu = (ev: MouseEvent) => {
      ev.preventDefault();
      ev.stopPropagation();
      cancel();
    };
    const key = (ev: KeyboardEvent) => ev.key === "Escape" && cancel();
    const up = (ev: MouseEvent) => {
      if (ev.button !== 0) return;
      off.abort();
      setAim(null);
      if (state === "dragging") throwAt.current(item, at(ev));
      else if (state === "pressed") {
        setFlash("Drag the snowball to throw it");
        setTimeout(() => setFlash(null), 3000);
      }
    };
    const off = new AbortController();
    const opts = { capture: true, signal: off.signal };
    addEventListener("mousemove", move, opts);
    addEventListener("mousedown", down, opts);
    addEventListener("contextmenu", menu, opts);
    addEventListener("mouseup", up, opts);
    addEventListener("keydown", key, opts);
    addEventListener("blur", cancel, { signal: off.signal });
  };

  const boxLeft = (L.w - L.boxW) / 2;
  const chestsRight = me[0] + L.w / 2 < S.w / 2;
  // Chests flank the score pill under the cat, so they never cover the art.
  const headY = TOP + 95 * L.u; // around the cat's head: emotes and hearts float up from here
  const rowTop = TOP + L.boxH - ART_END * L.u + 2;
  // Hovered while clicks go through it: see-through, but its tag, emote bar and buttons still show.
  const ghost = (id: string) =>
    !prefs.alwaysSolid && !alt && !drag && !aim && !nativeFrom && !resizing && (hover === id || hover === `tag:${id}`);
  const ghostMe = ghost("me");
  const notice = resizing ? `${Math.round(prefs.catScale * 100)}%` : flash ?? error ?? (ghostMe && !prefs.altUsed ? `Hold ${ALT} to grab the cats` : null);
  useEffect(() => {
    if (alt && !prefs.altUsed && !prefs.alwaysSolid) update({ altUsed: true });
  }, [alt]);
  const openMenu = () => void invoke("open_menu").catch(() => {});
  const hovered = hover === "me" || hover === "tag:me" || drag?.id === "me";
  const wheel = (hovered && !drag) || !!aim; // stays while dragging out of it
  const showOnHover = hovered ? "" : "opacity-0";
  // What the score tag turns into for a while: typing, else a new item, else what we said.
  const event: TagEvent | null = typing
    ? {
        k: "typing",
        node: (
          <input
            autoFocus
            maxLength={MAX_SPEECH}
            placeholder="Say something…"
            onKeyDown={(e) => {
              if (e.key === "Enter") say(e.currentTarget.value);
              if (e.key === "Escape") setTyping(false);
            }}
            onBlur={(e) => say(e.currentTarget.value)}
            className="block bg-transparent px-3 text-xs leading-6 outline-none"
            style={{ width: L.w - 16 }}
          />
        ),
      }
    : head && won !== undefined
      ? {
          k: head.k,
          ms: 4000,
          onDone: () => setQueue((q) => (q[0]?.k === head.k ? q.slice(1) : q)),
          title: "Show in inventory",
          onClick: () => {
            showItem(head.id);
            setQueue((q) => q.slice(1));
          },
          node: (
            <div className="relative flex items-center gap-2 py-1 pl-3 pr-3 text-left">
              <span
                className="absolute inset-y-0 left-0 w-1.5"
                style={{ background: won?.quality ? QUALITY_COLORS[won.quality] : "var(--border)" }}
              />
              {won ? <PopupIcon item={won} /> : null}
              <div className="min-w-0 leading-tight">
                {head.fresh ? (
                  <p className="text-[10px] font-semibold text-primary">New item</p>
                ) : (
                  <p className="text-[10px] text-muted-foreground">Duplicate{won && won.qty > 1 ? ` · ×${won.qty}` : ""}</p>
                )}
                <p className="flex items-center gap-1 text-xs font-semibold text-foreground">
                  <span className="truncate">{won?.name ?? `#${head.id}`}</span>
                  {won?.quality && (
                    <span className="size-2 shrink-0 rounded-full" style={{ background: QUALITY_COLORS[won.quality] }} />
                  )}
                </p>
              </div>
            </div>
          ),
        }
      : speech
        ? {
            k: speech.k,
            text: speech.text,
            ms: 5000,
            onDone: () => setSpeech((s) => (s?.k === speech.k ? null : s)),
          }
        : null;
  // what hangs off the score tag: the chests toward more screen room, the hover buttons the other way
  const chests = (
    <>
      <Chest
        kind="cosmetic"
        onReady={(r) => setChestReady((c) => (c.cosmetic === r ? c : { ...c, cosmetic: r }))}
        gift={gift.cosmetic}
        tokens={catalog ? (catalog.get(CHEST_TOKEN)?.qty ?? 0) : null}
        onWon={onWon}
        compact={prefs.hideCounter && !hovered}
      />
      <Chest
        kind="emote"
        onReady={(r) => setChestReady((c) => (c.emote === r ? c : { ...c, emote: r }))}
        gift={gift.emote}
        tokens={catalog ? (catalog.get(EMOTE_CHEST_TOKEN)?.qty ?? 0) : null}
        onWon={onWon}
        compact={prefs.hideCounter && !hovered}
      />
    </>
  );
  const barTitle = `Click to ${prefs.hideCounter ? "always show" : "show only on hover"}`;
  const buttons = (
    <>
      {lobby && (
        <button
          type="button"
          title="Say something"
          onClick={() => setTyping(true)}
          className={`pill flex size-6 items-center justify-center transition-opacity ${showOnHover}`}
        >
          <MessageCircle className="size-3" />
        </button>
      )}
      <button
        type="button"
        title="Menu"
        onClick={openMenu}
        className={`pill flex size-6 items-center justify-center transition-opacity ${showOnHover}`}
      >
        <Menu className="size-3" />
      </button>
    </>
  );
  const scene = { cats: Object.fromEntries(figs.map((f) => [f.id, f])), screen: S };
  // the cats and the lobby as they are when the snowball is let go, not when the drag began
  throwAt.current = (item, at) => useEmote(item, targetAt(at, scene));
  const cx = me[0] - ox + L.w / 2;
  const room = Math.min(cx, (win?.w ?? want.w) - cx);
  // Tags stack by height on screen: a tag grown into an event lies over the cat below it.
  const z = Object.fromEntries(
    [["me", me[1]] as const, ...placed.map((o) => [o.m.id, o.at[1]] as const)]
      .sort((a, b) => b[1] - a[1])
      .map(([id], i) => [id, 40 + i]),
  );
  // The emote bar, just above the visible art (hat or ears, see `occupied`), inside the window's
  // padding; it grows up from there, over the hat when there is no room.
  const islandTop = 2 - PAD;
  const islandH = Math.max((occ.me?.y ?? TOP) - 4 - islandTop, 48);

  return (
    <main className="relative h-svh w-svw overflow-hidden" onWheel={onWheel}>
      {placed.map(({ m, r, fig, base, at: [x, y] }) => (
        <RemoteCat
          key={m.id}
          member={m}
          catalog={catalog}
          prefs={prefs}
          hovered={hover === m.id || hover === `tag:${m.id}`}
          ghost={ghost(m.id) || swapWith === m.id}
          tagHeld={hover === `tag:${m.id}`}
          room={Math.min(x - ox + r.w / 2, (win?.w ?? want.w) - (x - ox + r.w / 2))}
          pinned={prefs.shownNames.includes(m.id)}
          onToggleName={() =>
            update({ shownNames: prefs.shownNames.includes(m.id) ? prefs.shownNames.filter((x) => x !== m.id) : [...prefs.shownNames, m.id] })
          }
          chestsRight={x + r.w / 2 < S.w / 2}
          z={z[m.id]}
          hits={hits[m.id] ?? 0}
          x={x - ox}
          y={y - oy}
          drag={{ onPointerDown: startDrag(m.id, base, r.w, r.h, fig), wasDragged: () => dragged.current }}
        />
      ))}
      <div data-hit="me" className="absolute" style={{ left: me[0] - ox, top: me[1] - oy, width: L.w, height: L.h }}>

        {/* the emote bar on top while hovered; everything that happens shows in the score tag */}
        <div
          data-float
          onAnimationEnd={remeasure} // popped in: the buttons have their size
          className={`pointer-events-none absolute left-0 z-20 flex w-full flex-col items-center justify-end transition-opacity ${ghostMe ? GHOST : ""}`}
          style={{ top: islandTop, height: islandH }}
        >
          {wheel && wheelItems.length > 0 ? (
            <div className="wheel-pop pill flex gap-0.5 p-0.5">
              {wheelItems.map((it) => (
                <button
                  key={it.id}
                  type="button"
                  title={it.slot === "consumable" && !lobby ? `${it.name}: only in a lobby` : it.id === SNOWBALL ? `${it.name}: drag to throw` : it.name}
                  disabled={it.slot === "consumable" && !lobby}
                  onMouseDown={it.id === SNOWBALL ? startThrow(it) : undefined}
                  onClick={(e) => {
                    e.stopPropagation();
                    if (it.id !== SNOWBALL) useEmote(it);
                  }}
                  className="pointer-events-auto relative flex size-6 items-center justify-center rounded-full hover:bg-accent disabled:opacity-40"
                >
                  <img src={iconUrl(it)} draggable={false} className="size-4 object-contain" />
                  {it.slot === "consumable" && (
                    <span className="pill absolute -right-1 -bottom-1 px-1 text-[9px] leading-tight tabular-nums">{it.qty}</span>
                  )}
                </button>
              ))}
            </div>
          ) : null}
        </div>

        <div
          className="pointer-events-none absolute left-0"
          style={{ top: 0, width: L.w, height: TOP + L.boxH }}
        >
          <div
            className={`pointer-events-auto absolute transition-opacity ${ghostMe ? GHOST : ""}`}
            style={{ left: boxLeft, top: TOP, width: L.boxW, height: L.boxH }}
            onPointerDown={prefs.lockPosition ? undefined : wholeWindow ? startWindowDrag : startDrag("me", myBase, L.w, L.h, myFig)}
            onContextMenu={(e) => {
              e.preventDefault();
              openMenu();
            }}
          >
            <MyCat
              className={squish ? "squish" : undefined}
              unit={L.u}
              skin={skin}
              hat={hatItem}
              bongos={bongos}
              flip={prefs.flip}
            />
          </div>
        </div>

        {hearts.map((k, i) => (
          <Heart
            key={k}
            className="emote-float pointer-events-none absolute z-30 size-6 fill-primary text-primary"
            style={{ left: L.w / 2 - 12 + ((i % 3) - 1) * 18, top: headY - 40 }}
          />
        ))}

        {particles.map((p) => (
          <EmoteParticle key={p.k} item={p.item} left={L.w / 2 - 32} top={headY - 32} />
        ))}

        <div
          className="absolute left-0 flex flex-col items-center gap-1"
          style={{ top: rowTop, width: L.w, zIndex: z.me }}
        >
          {/* score centered; ready chests hang off it toward more screen room, the hover buttons
              off the other end, so neither shifts it (the buttons stay mounted: the cat layout
              measures them, see `occupied`) */}
          <div className="relative flex h-6 items-center">
            <Tag
              rest={<ScoreText title={barTitle} />}
              look={!prefs.hideCounter ? "show" : hovered ? "dim" : "collapse"}
              dots={[chestReady.cosmetic, chestReady.emote]}
              event={event}
              onClick={toggleBar}
              ghost={ghostMe && !typing}
              title={barTitle}
              max={L.w - 8}
              hit="tag:me"
              held={hover === "tag:me" && !ghostMe}
              room={room}
              sides={chestsRight ? [buttons, chests] : [chests, buttons]}
            />
          </div>
          {notice && (
            <p
              className="pill max-w-full text-balance rounded-lg px-2 text-center text-[10px] leading-4 text-muted-foreground"
              style={{ maxWidth: L.w - 8 }}
            >
              {notice}
            </p>
          )}
        </div>
      </div>

      {/* the screen, whatever part of it the window covers */}
      <div ref={stage} className="pointer-events-none absolute z-60" style={{ left: -ox, top: -oy, width: S.w, height: S.h }}>
        <Effects
          shots={shots}
          {...scene}
          onHit={(id) => (id === "me" ? getSquished() : setHits((h) => ({ ...h, [id]: (h[id] ?? 0) + 1 })))}
          onDone={(k) => setShots((all) => all.filter((s) => s.k !== k))}
        />
        {aim && <Held {...aim} {...scene} />}
      </div>
    </main>
  );
}

function PopupIcon({ item }: { item: Item }) {
  const [ok, setOk] = useState(true);
  return ok ? (
    <img src={iconUrl(item)} onError={() => setOk(false)} draggable={false} className="size-9 object-contain" />
  ) : (
    <span className="flex size-9 items-center justify-center rounded bg-muted text-xs font-medium">
      {item.name.split(" ").map((w) => w[0]).join("").slice(0, 2)}
    </span>
  );
}

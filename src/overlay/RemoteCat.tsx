import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Gift, Heart, Smile } from "lucide-react";
import { iconUrl, QUALITY_COLORS, CHEST_PRICE, ROCKET, SNOWBALL, type Item } from "@/lib/items";
import type { Prefs } from "@/lib/prefs";
import { CH, MAX_SPEECH, lobbySend, onLobbyMsg, outfitOf, parseEmote, remoteLayout, type Member } from "@/lib/lobby";
import { CatFigure } from "@/components/CatFigure";
import { EmoteParticle } from "@/components/EmoteParticle";
import { remeasure } from "@/lib/mask";
import { GHOST, Tag, type TagEvent } from "./Tag";

const HIT_MS = 100;
const AFK_MS = 120_000; // no taps for this long: away, like the game
type Kind = "cosmetic" | "emote";

export function RemoteCat({
  member,
  catalog,
  prefs,
  hovered,
  ghost,
  pinned,
  onToggleName,
  chestsRight,
  x,
  y,
  z,
  tagHeld,
  room,
  hits,
  drag,
}: {
  member: Member;
  catalog: Map<number, Item> | null;
  prefs: Prefs;
  /** the mouse is over this cat's box (CSS :hover is unreliable in the click-through overlay) */
  hovered: boolean;
  /** see-through: hovered while clicks go through it (Alt not held), or another cat dropped here swaps with it */
  ghost: boolean;
  /** the name tag always shows, else only on hover; clicking it calls `onToggleName` */
  pinned: boolean;
  onToggleName: () => void;
  /** chests hang off the name tag's right end (more screen room there), else its left */
  chestsRight: boolean;
  /** box position in px inside the overlay */
  x: number;
  y: number;
  /** stacking order of the name tag row: cats higher on screen above, so a grown tag lies over the cat below */
  z: number;
  /** the pointer is over this cat's tag (its own hover target, see Tag) */
  tagHeld: boolean;
  /** px from the name tag's middle to the overlay window's nearer edge (see Tag) */
  room: number;
  /** snowballs that hit this cat so far; each squishes it */
  hits: number;
  /** start dragging on pointer down; `wasDragged()` is true right after a drag so the click is not a pat */
  drag: { onPointerDown: (e: React.PointerEvent) => void; wasDragged: () => boolean };
}) {
  const id = member.id;

  const [left, setLeft] = useState(false);
  const [right, setRight] = useState(false);
  const [particles, setParticles] = useState<{ k: number; item: Item }[]>([]);
  const [speech, setSpeech] = useState<{ k: number; text: string } | null>(null);
  const [queue, setQueue] = useState<{ k: number; id: number }[]>([]);
  const squishEl = useRef<HTMLDivElement>(null);
  const [hearts, setHearts] = useState<{ k: number; x: number }[]>([]);
  const [hidden, setHidden] = useState({ cosmetic: false, emote: false });
  const [fx, setFx] = useState<Kind | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [afk, setAfk] = useState(false);
  const idle = useRef(0);
  const wasLeft = useRef(false);
  const punching = useRef({ left: false, right: false });
  const seq = useRef(0);
  const live = useRef({ prefs, catalog });
  live.current = { prefs, catalog };

  const outfit = outfitOf(member, catalog);
  const L = remoteLayout(prefs.catScale, !!outfit.bongos);

  const burst = () => {
    const n = 1 + Math.floor(Math.random() * 3);
    const add = Array.from({ length: n }, () => ({ k: ++seq.current, x: Math.random() * 40 - 20 }));
    setHearts((h) => [...h, ...add]);
    setTimeout(() => setHearts((h) => h.filter((x) => !add.includes(x))), 1000);
  };
  const doSquish = () => {
    const a = squishEl.current?.animate(
      [{ transform: "scale(1)" }, { transform: "scale(1.15, 0.85)", offset: 0.2 }, { transform: "scale(0.9, 1.1)", offset: 0.55 }, { transform: "scale(1)" }],
      { duration: 700, easing: "ease-out" },
    );
    if (a) a.onfinish = remeasure; // the overlay may have measured it squished
  };

  useEffect(() => {
    if (hits) doSquish();
  }, [hits]);

  const awake = () => {
    setAfk(false);
    clearTimeout(idle.current);
    idle.current = setTimeout(() => setAfk(true), AFK_MS);
  };
  useEffect(() => {
    awake();
    return () => clearTimeout(idle.current);
  }, [id]);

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
    const un = onLobbyMsg((m) => {
      const { prefs, catalog } = live.current;
      if (m.channel === CH.pat) {
        if (m.message === id) doSquish();
        return;
      }
      if (m.from !== id) return;
      if (m.channel === CH.taps) {
        awake();
        punch(wasLeft.current ? "right" : "left");
        wasLeft.current = !wasLeft.current;
      } else if (m.channel === CH.emote) {
        const item = catalog?.get(parseEmote(m.message)?.id ?? -1);
        if (!item || item.id === ROCKET || item.id === SNOWBALL) return; // those fly over the screen (Overlay)
        const k = ++seq.current;
        setParticles((p) => [...p, { k, item }]);
        setTimeout(() => setParticles((p) => p.filter((x) => x.k !== k)), 1500);
      } else if (m.channel === CH.speech) {
        if (prefs.muteChats) return;
        const k = ++seq.current;
        setSpeech({ k, text: m.message.slice(0, MAX_SPEECH) });
      } else if (m.channel === CH.item) {
        if (!prefs.multiplayerPopups) return;
        setQueue((q) => [...q, { k: ++seq.current, id: Number(m.message) }]);
      }
    });
    return () => void un.then((f) => f());
  }, [id]);

  const head = queue[0];
  // A chest hidden after a gift comes back once the member's flag went false.
  useEffect(() => {
    setHidden((h) => ({
      cosmetic: h.cosmetic && !!member?.chest_ready,
      emote: h.emote && !!member?.emote_chest_ready,
    }));
  }, [member?.chest_ready, member?.emote_chest_ready]);

  const won = head && (catalog?.get(head.id) ?? null);
  const compact = !pinned && !hovered;
  const shown = (kind: Kind, ready: boolean) => ready && (!hidden[kind] || fx === kind);

  const gift = async (e: React.MouseEvent, kind: Kind) => {
    e.stopPropagation();
    try {
      await invoke("gift_chest", { target: id, kind });
      setHidden((h) => ({ ...h, [kind]: true }));
      setFx(kind);
      setTimeout(() => setFx(null), 1200);
      burst();
    } catch (er) {
      setErr(String(er));
      setTimeout(() => setErr(null), 3000);
    }
  };

  const chests: [Kind, boolean][] = [
    ["cosmetic", member.chest_ready],
    ["emote", member.emote_chest_ready],
  ];

  const event: TagEvent | null =
    head && won !== undefined
      ? {
          k: head.k,
          ms: 4000,
          onDone: () => setQueue((q) => (q[0]?.k === head.k ? q.slice(1) : q)),
          node: (
            <div className="relative flex items-center gap-2 py-1 pl-3 pr-3">
              <span
                className="absolute inset-y-0 left-0 w-1.5"
                style={{ background: won?.quality ? QUALITY_COLORS[won.quality] : "var(--border)" }}
              />
              {won ? <PopupIcon item={won} /> : null}
              <div className="min-w-0 leading-tight">
                <p className="truncate text-[9px] font-bold uppercase tracking-wide text-muted-foreground">
                  {member.name} got
                </p>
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

  const chestPills = chests.map(([kind, ready]) =>
    !shown(kind, ready) ? null : (
      <button
        key={kind}
        type="button"
        title={`Open ${member.name}'s chest for ${CHEST_PRICE} taps`}
        onPointerDown={(e) => e.stopPropagation()}
        onClick={(e) => void gift(e, kind)}
        // collapsed: invisible but there, so the layout stays put
        className={`pill pointer-events-auto relative flex size-6 items-center justify-center transition-opacity ${
          compact && fx !== kind ? "opacity-0" : ""
        }`}
      >
        {kind === "emote" ? <Smile className="size-3.5 text-primary" /> : <Gift className="size-3.5 text-primary" />}
        {fx === kind && (
          <span className="chest-float pointer-events-none absolute -top-3 text-xs font-semibold text-destructive">
            -{CHEST_PRICE}
          </span>
        )}
      </button>
    ),
  );

  return (
    <div
      data-hit={member.id}
      // boxes may overlap (column layout): only the cat and its buttons take the pointer
      className="pointer-events-none absolute"
      style={{ left: x, top: y, width: L.w, height: L.h }}
      onContextMenu={(e) => {
        e.preventDefault();
        void invoke("open_menu").catch(() => {});
      }}
    >
      <div
        className={`pointer-events-auto absolute transition-opacity ${ghost ? GHOST : ""}`}
        style={{ left: (L.w - L.figW) / 2, top: L.top, width: L.figW, height: L.figH }}
        onPointerDown={drag.onPointerDown}
        onClick={() => {
          if (drag.wasDragged()) return;
          doSquish();
          burst();
          void lobbySend(CH.pat, id);
        }}
      >
        <div ref={squishEl} style={{ transformOrigin: "bottom" }}>
          <CatFigure
            unit={L.u}
            {...outfit}
            left={left}
            right={right}
          />
        </div>
      </div>

      {afk && (
        <span className="snooze pointer-events-none absolute z-30 text-xl" style={{ left: L.w / 2 + 12 * L.u, top: L.top + L.figH * 0.28 }}>
          💤
        </span>
      )}

      {particles.map((p) => (
        <EmoteParticle key={p.k} item={p.item} left={L.w / 2 - 32} top={L.top - 20} />
      ))}

      {hearts.map((h) => (
        <Heart
          key={h.k}
          className="heart-float pointer-events-none absolute z-30 size-4 fill-primary text-primary"
          style={{ left: L.w / 2 + h.x - 8, top: L.top + L.figH / 3 }}
        />
      ))}

      <div
        className="pointer-events-none absolute left-0 flex flex-col items-center gap-0.5"
        style={{ top: L.top + L.figH - 14 * L.u, width: L.w, zIndex: z }}
      >
        {/* name tag centered, chests hang off it toward more screen room (like ours) */}
        <div className="relative flex items-center">
          <Tag
            rest={<span className="block max-w-28 truncate px-2 text-xs font-medium leading-6">{member.name}</span>}
            look={pinned ? "show" : hovered ? "dim" : "collapse"}
            dots={[shown("cosmetic", member.chest_ready), shown("emote", member.emote_chest_ready)]}
            event={event}
            onClick={onToggleName}
            title={`Click to ${pinned ? "show only on hover" : "always show"}`}
            max={L.w - 8}
            hit={`tag:${member.id}`}
            ghost={ghost}
            held={tagHeld && !ghost}
            room={room}
            sides={chestsRight ? [null, chestPills] : [chestPills, null]}
          />
        </div>
        {err && (
          <p
            className="pill truncate px-2 text-center text-[10px] leading-4 text-destructive"
            style={{ maxWidth: L.w - 8 }}
          >
            {err}
          </p>
        )}
      </div>
    </div>
  );
}

function PopupIcon({ item }: { item: Item }) {
  const [ok, setOk] = useState(true);
  return ok ? (
    <img src={iconUrl(item)} onError={() => setOk(false)} draggable={false} className="size-9 object-contain" />
  ) : (
    <span className="flex size-9 items-center justify-center rounded bg-muted text-xs font-bold">
      {item.name.split(" ").map((w) => w[0]).join("").slice(0, 2)}
    </span>
  );
}

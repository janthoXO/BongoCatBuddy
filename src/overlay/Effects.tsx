import { useEffect, useRef, useState } from "react";
import { iconUrl, ROCKET, type Item } from "@/lib/items";
import type { Target } from "@/lib/lobby";

type Point = [number, number];
type Rect = { x: number; y: number; w: number; h: number };

/** A rocket or snowball on its way; `from` is the cat that fired it ("me" or a steam id, like in `to`). */
export type Shot = { k: number; item: Item; from: string; to?: Target };

/** Everything here is in screen px; `cats` is where each cat's figure is right now. */
type Scene = { cats: Record<string, Rect>; screen: { w: number; h: number } };

const SIZE = 48;
const rand = (a: number, b: number) => a + Math.random() * (b - a);
/** A cat's head: things fly off from here and hit here. */
const head = (r: Rect): Point => [r.x + r.w * 0.45, r.y + r.h * 0.5];

/** Keyframes along a curve from `a` over `c` to `b`; `turn` gives the rotation (deg) for a heading (deg). */
function flight(a: Point, c: Point, b: Point, turn: (heading: number, t: number) => number): Keyframe[] {
  const N = 24;
  return Array.from({ length: N + 1 }, (_, i) => {
    const t = i / N;
    const u = 1 - t;
    const [x, y] = [0, 1].map((d) => u * u * a[d] + 2 * u * t * c[d] + t * t * b[d]);
    const [dx, dy] = [0, 1].map((d) => u * (c[d] - a[d]) + t * (b[d] - c[d]));
    const heading = (Math.atan2(dy, dx) * 180) / Math.PI;
    return { transform: `translate(${x - SIZE / 2}px, ${y - SIZE / 2}px) rotate(${turn(heading, t)}deg)` };
  });
}

function plan({ item, from, to }: Shot, { cats, screen: S }: Scene): { frames: Keyframe[]; end: Point } | null {
  if (!cats[from]) return null;
  const a = head(cats[from]);
  if (item.id === ROCKET) {
    // bursts somewhere in the upper part of the screen; the art points up right (-45 deg)
    const end: Point = [S.w * rand(0.2, 0.8), S.h * rand(0.15, 0.35)];
    return { end, frames: flight(a, [a[0] + (end[0] - a[0]) * 0.1, (a[1] + end[1]) / 2], end, (h) => h + 45) };
  }
  if (!to || ("cat" in to && !cats[to.cat])) return null;
  const end: Point = "cat" in to ? head(cats[to.cat]) : [to.x * S.w, (1 - to.y) * S.h];
  const far = Math.min(1, Math.hypot(end[0] - a[0], end[1] - a[1]) / 700);
  const top: Point = [(a[0] + end[0]) / 2 + rand(-60, 60) * far, (a[1] + end[1]) / 2 - 300 * far * rand(0.8, 1.25)];
  return { end, frames: flight(a, top, end, (_, t) => t * 360) };
}

const COLORS = ["#FFB000", "#FF3D87", "#258ED4", "#5ACC3D", "#B939DB"];
const SPARKS = 28;

function Burst({ at }: { at: Point }) {
  const [sparks] = useState(() =>
    Array.from({ length: SPARKS }, (_, i) => {
      const a = (i / SPARKS) * 2 * Math.PI;
      const r = i % 2 ? rand(90, 130) : rand(40, 70);
      return { x: Math.cos(a) * r, y: Math.sin(a) * r, color: COLORS[i % COLORS.length] };
    }),
  );
  return sparks.map((s, i) => (
    <span
      key={i}
      className="spark absolute size-2 rounded-full"
      style={{ left: at[0] - 4, top: at[1] - 4, background: s.color, "--x": `${s.x}px`, "--y": `${s.y}px` } as React.CSSProperties}
    />
  ));
}

function Splat({ at, size }: { at: Point; size: number }) {
  return (
    <svg viewBox="0 0 100 100" className="splat absolute" style={{ left: at[0] - size / 2, top: at[1] - size / 2, width: size, height: size }}>
      <g fill="#fff" stroke="#a9dbe6" strokeWidth="5" paintOrder="stroke">
        {[[50, 50, 27], [27, 38, 12], [70, 29, 13], [75, 62, 12], [35, 72, 13], [12, 60, 5], [90, 42, 5], [56, 90, 6], [44, 11, 5]].map(([x, y, r]) => (
          <circle key={`${x}-${y}`} cx={x} cy={y} r={r} />
        ))}
      </g>
      <circle cx="50" cy="50" r="25" fill="#fff" />
    </svg>
  );
}

function Flying({ shot, scene, onHit, onDone }: { shot: Shot; scene: Scene; onHit: (cat: string) => void; onDone: () => void }) {
  const rocket = shot.item.id === ROCKET;
  const [path] = useState(() => plan(shot, scene));
  const [landed, setLanded] = useState(false);
  const el = useRef<HTMLImageElement>(null);
  const cb = useRef({ onHit, onDone });
  cb.current = { onHit, onDone };
  const target = shot.to && "cat" in shot.to ? shot.to.cat : null;

  useEffect(() => {
    if (!path || !el.current) return cb.current.onDone();
    const a = el.current.animate(path.frames, { duration: rocket ? 1300 : 800, easing: rocket ? "ease-in" : "linear", fill: "both" });
    a.onfinish = () => {
      setLanded(true);
      if (target) cb.current.onHit(target);
    };
    return () => a.cancel();
  }, []);
  useEffect(() => {
    if (!landed) return;
    const t = setTimeout(() => cb.current.onDone(), rocket ? 1000 : 2500); // as long as `spark` / `splat` in index.css
    return () => clearTimeout(t);
  }, [landed]);

  if (!path) return null;
  if (!landed) return <img ref={el} src={iconUrl(shot.item)} draggable={false} className="absolute top-0 left-0 object-contain" style={{ width: SIZE, height: SIZE }} />;
  if (rocket) return <Burst at={path.end} />;
  // on a cat the snow sticks to it, also when it is dragged
  const cat = target ? scene.cats[target] : null;
  if (target && !cat) return null;
  return <Splat at={cat ? head(cat) : path.end} size={cat ? cat.w * 0.5 : 90} />;
}

/** Rockets and snowballs over the whole screen; the overlay window covers it while there are any. */
export function Effects({ shots, onHit, onDone, ...scene }: Scene & { shots: Shot[]; onHit: (cat: string) => void; onDone: (k: number) => void }) {
  return shots.map((s) => <Flying key={s.k} shot={s} scene={scene} onHit={onHit} onDone={() => onDone(s.k)} />);
}

/**
 * Aiming a snowball: takes the mouse on the whole screen. Left click throws at the cat under the
 * pointer or at that spot; right click, Escape or leaving the window ends it.
 */
export function Aim({ item, left, cats, screen: S, onThrow, onCancel }: Scene & { item: Item; left: number; onThrow: (to: Target) => void; onCancel: () => void }) {
  const [p, setP] = useState<Point | null>(null);
  const cancel = useRef(onCancel);
  cancel.current = onCancel;
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && cancel.current();
    const blur = () => cancel.current();
    addEventListener("keydown", key);
    addEventListener("blur", blur);
    return () => {
      removeEventListener("keydown", key);
      removeEventListener("blur", blur);
    };
  }, []);
  const catAt = ([x, y]: Point) => Object.entries(cats).find(([id, r]) => id !== "me" && x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)?.[0];
  // the layer starts at the screen's corner, so its own coordinates are screen px
  const at = (e: React.PointerEvent): Point => {
    const r = e.currentTarget.getBoundingClientRect();
    return [e.clientX - r.x, e.clientY - r.y];
  };
  const over = p && catAt(p);
  return (
    <div
      className="pointer-events-auto absolute inset-0 cursor-crosshair"
      onPointerMove={(e) => setP(at(e))}
      onPointerDown={(e) => {
        if (e.button === 2) return onCancel();
        if (e.button !== 0) return;
        const [x, y] = at(e);
        const cat = catAt([x, y]);
        onThrow(cat ? { cat } : { x: x / S.w, y: 1 - y / S.h });
      }}
      onContextMenu={(e) => e.preventDefault()}
    >
      {p && (
        <div className="pointer-events-none absolute flex flex-col items-center gap-1" style={{ left: p[0], top: p[1], transform: "translate(-50%, -14px)" }}>
          <img src={iconUrl(item)} draggable={false} className={`size-7 object-contain transition-transform ${over ? "scale-150" : "opacity-80"}`} />
          <span className="pill mt-1 px-2 text-[10px] leading-5 whitespace-nowrap">{left} left · right-click to stop</span>
        </div>
      )}
    </div>
  );
}

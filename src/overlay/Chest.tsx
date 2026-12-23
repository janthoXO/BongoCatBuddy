import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Gift, Loader2, Smile } from "lucide-react";
import { CHEST_PRICE } from "@/lib/items";
import { useScore } from "@/lib/score";
import { clicks, look, type CatState } from "./parts";

/** An item out of a chest; `fresh` = we didn't own one before. */
export type Won = { id: number; fresh: boolean };
export type Kind = "cosmetic" | "emote";
/** Rust started to open one of our chests (`busy`), or is done: what was in it, or why not. */
export type Opening = { kind: Kind; busy: boolean; won: Won[]; error: string | null };

/**
 * One chest shop bubble, shown while the player has a token of that kind. Rust opens it, on a click
 * here or for free when another player paid.
 */
export default function Chest({
  kind, ready, busy, opened, cat,
}: {
  kind: Kind;
  /** we have a token for it */
  ready: boolean;
  /** it is being opened */
  busy: boolean;
  /** how many of them were opened so far; each plays the animation */
  opened: number;
  /** what shows it goes by (see `parts.ts`) */
  cat: CatState;
}) {
  const [shake, setShake] = useState(false);
  const [fx, setFx] = useState(0); // >0 while the purchase animation plays
  useEffect(() => {
    if (!opened) return;
    setFx(opened);
    const t = setTimeout(() => setFx(0), 1200);
    return () => clearTimeout(t);
  }, [opened]);

  const afford = useScore((s) => s !== null && s.current >= CHEST_PRICE);
  if (!ready && !fx) return null;

  const click = (e: React.MouseEvent) => {
    e.stopPropagation();
    if (busy || !ready) return;
    if (!afford) {
      setShake(true);
      setTimeout(() => setShake(false), 400);
      return;
    }
    invoke("open_chest", { kind }).catch(() => {}); // the `chest` event tells
  };

  const emote = kind === "emote";
  const title = `${emote ? "Emote chest" : "Chest"}: ${afford ? "open" : "need"} ${CHEST_PRICE} taps`;
  const Icon = emote ? Smile : Gift;

  // A small pill in the score row; can't afford = dimmed (the price is in the tooltip).
  return (
    <div className="relative" onMouseDown={(e) => e.stopPropagation()}>
      {(ready || fx > 0) && (
        <button
          type="button"
          {...clicks("chest")}
          onClick={click}
          title={title}
          className={`pill flex size-6 items-center justify-center transition-opacity ${
            (!busy && !fx && look("chest", cat)) || (afford ? "" : "opacity-50")
          } ${shake ? "chest-shake" : ""} ${fx ? "chest-pop" : ""}`}
        >
          {busy ? <Loader2 className="size-3.5 animate-spin" /> : <Icon className="size-3.5 text-primary" />}
        </button>
      )}
      {fx > 0 && (
        <span className="chest-float pointer-events-none absolute -top-4 left-1/2 -translate-x-1/2 text-xs font-semibold text-destructive">
          -{CHEST_PRICE}
        </span>
      )}
    </div>
  );
}

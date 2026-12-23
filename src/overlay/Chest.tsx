import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Gift, Loader2, Smile } from "lucide-react";
import { CHEST_PRICE } from "@/lib/items";
import { useScore } from "@/lib/score";
import { clicks, look, type CatState } from "./parts";

/**
 * One chest shop bubble, shown while the player has a token of that kind (`tokens` is null until
 * the catalog is known).
 * When `gift` changes, another player paid for this chest: it opens for free if it is ready.
 */
export type Won = { id: number; fresh: boolean };

/** `cat`: what shows it goes by (see `parts.ts`). */
export default function Chest({
  kind, tokens, onWon, onError, onReady, gift, cat,
}: {
  kind: "cosmetic" | "emote";
  tokens: number | null;
  onWon: (won: Won[]) => void;
  onError: (text: string) => void;
  onReady: (ready: boolean) => void;
  gift: number;
  cat: CatState;
}) {
  const ready = (tokens ?? 0) > 0;
  const [busy, setBusy] = useState(false);
  const [shake, setShake] = useState(false);
  const [fx, setFx] = useState(0); // >0 while the purchase animation plays

  useEffect(() => {
    onReady(ready && !busy);
  }, [ready, busy]);

  const open = async (gift: boolean) => {
    setBusy(true);
    try {
      onWon(await invoke<Won[]>("open_chest", { kind, gift }));
      setFx((n) => n + 1);
      setTimeout(() => setFx(0), 1200);
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    if (gift && ready && !busy) void open(true);
  }, [gift]);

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
    void open(false);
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

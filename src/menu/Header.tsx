import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ChevronRightIcon, GiftIcon, PawPrintIcon, SmileIcon } from "lucide-react";
import { toast } from "sonner";
import { CatFigure } from "@/components/CatFigure";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/spinner";
import { CHEST_PRICE, CHEST_TOKEN, EMOTE_CHEST_TOKEN, NONE, artUrl, isCosmetic, useItems, type Cosmetic, type Item } from "@/lib/items";
import { useLobby } from "@/lib/lobby";
import { usePrefs } from "@/lib/prefs";
import { useScore } from "@/lib/score";
import { ItemIcon, tint } from "./ItemIcon";

/** Our cat, taps, chests and lobby. The cat tries on `preview` (an emote shows its art instead). */
export function Header({ preview, onSocial }: { preview: Item | null; onSocial: () => void }) {
  const { catalog } = useItems();
  const [prefs] = usePrefs();
  const taps = useScore((s) => s?.current ?? null);
  const lobby = useLobby();
  const look = (slot: Cosmetic) => {
    if (preview?.slot === slot) return preview.id === NONE ? undefined : preview;
    const it = catalog?.get(prefs.equipped[slot] ?? NONE);
    return it?.qty ? it : undefined;
  };

  return (
    <div className="flex shrink-0 items-center gap-3 rounded-xl bg-card p-3">
      <div
        className="flex h-28 w-28 shrink-0 items-center justify-center overflow-hidden rounded-xl bg-secondary"
        style={tint(preview?.quality ?? null, 22)}
      >
        {preview && !isCosmetic(preview.slot) ? (
          <BigArt key={preview.id} item={preview} />
        ) : (
          <CatFigure unit={0.65} hat={look("hat")} skin={look("skin")} bongos={look("bongos")} />
        )}
      </div>
      <div className="flex min-w-0 flex-1 flex-col items-start gap-1.5">
        <p className="flex items-center gap-1.5 text-lg leading-tight font-semibold tabular-nums">
          <PawPrintIcon className="size-4 text-muted-foreground" aria-hidden />
          {taps === null ? "…" : taps.toLocaleString()} taps
        </p>
        <Button variant="ghost" size="sm" className="-ml-2 max-w-full px-2 text-muted-foreground" onClick={onSocial}>
          <span className="truncate">{lobby ? lobby.name || "Unnamed lobby" : "Not in a lobby"}</span>
          {lobby && <span className="tabular-nums">· {lobby.members.length}</span>}
          <ChevronRightIcon />
        </Button>
        <div className="flex gap-1.5">
          <ChestButton kind="cosmetic" tokens={catalog?.get(CHEST_TOKEN)?.qty ?? 0} />
          <ChestButton kind="emote" tokens={catalog?.get(EMOTE_CHEST_TOKEN)?.qty ?? 0} />
        </div>
      </div>
    </div>
  );
}

/** Opens a chest, shown while we have a token for it. What was in it pops up on the overlay. */
function ChestButton({ kind, tokens }: { kind: "cosmetic" | "emote"; tokens: number }) {
  const [busy, setBusy] = useState(false);
  const afford = useScore((s) => s !== null && s.current >= CHEST_PRICE);
  if (!tokens) return null;
  const Icon = kind === "emote" ? SmileIcon : GiftIcon;
  const open = () => {
    setBusy(true);
    invoke("open_chest", { kind })
      .catch((e) => toast.error(String(e)))
      .finally(() => setBusy(false));
  };
  return (
    <Button
      variant="secondary"
      size="sm"
      disabled={busy || !afford}
      onClick={open}
      title={`${kind === "emote" ? "Emote chest" : "Chest"}: ${afford ? "open for" : "needs"} ${CHEST_PRICE} taps`}
    >
      {busy ? <Spinner /> : <Icon className="text-primary" />}
      {kind === "emote" ? "Emote" : "Chest"}
    </Button>
  );
}

/** Full art with the inventory icon as fallback. */
function BigArt({ item }: { item: Item }) {
  const [failed, setFailed] = useState(false);
  return failed ? (
    <ItemIcon item={item} className="size-20" />
  ) : (
    <img src={artUrl(item)} alt="" onError={() => setFailed(true)} className="size-24 object-contain" />
  );
}

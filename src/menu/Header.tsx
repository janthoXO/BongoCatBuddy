import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ChevronRightIcon, GiftIcon, PawPrintIcon, SmileIcon } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/spinner";
import { CHEST_PRICE, CHEST_TOKEN, EMOTE_CHEST_TOKEN, useItems } from "@/lib/items";
import { useLobby } from "@/lib/lobby";
import { useScore } from "@/lib/score";

/** Taps, chests and lobby. */
export function Header({ onSocial }: { onSocial: () => void }) {
  const { catalog } = useItems();
  const taps = useScore((s) => s?.current ?? null);
  const lobby = useLobby();

  return (
    <div className="flex shrink-0 flex-col items-start gap-1 rounded-xl bg-card p-3">
      <div className="flex min-h-7 w-full items-center gap-1.5">
        <p className="flex flex-1 items-center gap-1.5 text-lg leading-tight font-semibold tabular-nums">
          <PawPrintIcon className="size-4 text-muted-foreground" aria-hidden />
          {taps === null ? "…" : taps.toLocaleString()} taps
        </p>
        <ChestButton kind="cosmetic" tokens={catalog?.get(CHEST_TOKEN)?.qty ?? 0} />
        <ChestButton kind="emote" tokens={catalog?.get(EMOTE_CHEST_TOKEN)?.qty ?? 0} />
      </div>
      <Button variant="ghost" size="sm" className="-ml-2 max-w-full px-2 text-muted-foreground" onClick={onSocial}>
        <span className="truncate">{lobby ? lobby.name || "Unnamed lobby" : "Not in a lobby"}</span>
        {lobby && <span className="tabular-nums">· {lobby.members.length}</span>}
        <ChevronRightIcon />
      </Button>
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

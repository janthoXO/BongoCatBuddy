import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ChevronLeftIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Toaster } from "@/components/ui/sonner";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from "@/components/ui/empty";
import { TooltipProvider } from "@/components/ui/tooltip";
import { onShowItem, useOnline, type Recipe } from "@/lib/items";
import { Crafting } from "./Crafting";
import { Inventory } from "./Inventory";
import { Lobby } from "./Lobby";

const TABS = { wardrobe: "Wardrobe", social: "Social" };

/** The tray panel (see `show_menu` in menu.rs): hides on blur, and on Escape. */
export default function Menu() {
  const [tab, setTab] = useState("wardrobe");
  const online = useOnline();
  // trading duplicates, over the whole panel
  const [crafting, setCrafting] = useState<Recipe | null>(null);
  // an item to show (overlay popup clicked); `k` so the same item twice still counts
  const [focus, setFocus] = useState<{ id: number; k: number } | null>(null);
  useEffect(() => {
    const un = onShowItem((id) => {
      setTab("wardrobe");
      setCrafting(null);
      setFocus((f) => ({ id, k: (f?.k ?? 0) + 1 }));
    });
    return () => void un.then((f) => f());
  }, []);
  useEffect(() => {
    // not when it closed something open in the panel (a menu, a dialog)
    const esc = (e: KeyboardEvent) => e.key === "Escape" && !e.defaultPrevented && void getCurrentWindow().hide();
    addEventListener("keydown", esc);
    return () => removeEventListener("keydown", esc);
  }, []);

  const offline = !online && (
    <span title="No connection to Steam: showing what was last known" className="flex shrink-0 items-center gap-1.5 text-xs text-muted-foreground">
      <span className="size-1.5 rounded-full bg-muted-foreground" />
      Offline
    </span>
  );

  return (
    // timeout 0: each one waits, also right after another
    <TooltipProvider delay={1000} timeout={0}>
      <main className="flex h-svh flex-col gap-3 overflow-hidden rounded-xl border bg-background p-3 text-foreground">
        {crafting ? (
          <>
            <div className="flex items-center justify-between gap-2">
              <Button variant="ghost" size="sm" className="-ml-1" onClick={() => setCrafting(null)}>
                <ChevronLeftIcon />
                Wardrobe
              </Button>
              {offline}
            </div>
            <Crafting start={crafting} />
          </>
        ) : (
          <Tabs value={tab} onValueChange={(v) => setTab(String(v))} className="min-h-0 flex-1 gap-3">
            <div className="flex items-center gap-2">
              <TabsList className="flex-1 rounded-lg bg-muted p-0.5 group-data-horizontal/tabs:h-8">
                {Object.entries(TABS).map(([v, label]) => (
                  <TabsTrigger key={v} value={v} className="rounded-md text-sm after:hidden data-active:bg-card data-active:shadow-sm">
                    {label}
                  </TabsTrigger>
                ))}
              </TabsList>
              {offline}
            </div>
            <TabsContent value="wardrobe" className="flex min-h-0 flex-col">
              <Inventory focus={focus} onCraft={setCrafting} />
            </TabsContent>
            <TabsContent value="social" className="flex min-h-0 flex-col">
              {online ? (
                <Lobby />
              ) : (
                <Empty>
                  <EmptyHeader>
                    <EmptyTitle>Offline</EmptyTitle>
                    <EmptyDescription>Lobbies need a connection to Steam.</EmptyDescription>
                  </EmptyHeader>
                </Empty>
              )}
            </TabsContent>
          </Tabs>
        )}
        <Toaster />
      </main>
    </TooltipProvider>
  );
}

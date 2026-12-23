import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ChevronLeftIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Toaster } from "@/components/ui/sonner";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { TooltipProvider } from "@/components/ui/tooltip";
import { onShowItem, type Item, type Recipe } from "@/lib/items";
import { Crafting } from "./Crafting";
import { Header } from "./Header";
import { Inventory } from "./Inventory";
import { Lobby } from "./Lobby";

const TABS = { wardrobe: "Wardrobe", social: "Social" };

/** The tray panel (see `show_menu` in menu.rs): hides on blur, and on Escape. */
export default function Menu() {
  const [tab, setTab] = useState("wardrobe");
  // trading duplicates, over the whole panel
  const [crafting, setCrafting] = useState<Recipe | null>(null);
  // the item pointed at, tried on by the cat in the header
  const [preview, setPreview] = useState<Item | null>(null);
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

  return (
    <TooltipProvider>
      <main className="flex h-svh flex-col gap-3 overflow-hidden rounded-xl border bg-background p-3 text-foreground">
        {crafting ? (
          <>
            <Button variant="ghost" size="sm" className="-ml-1 self-start" onClick={() => setCrafting(null)}>
              <ChevronLeftIcon />
              Wardrobe
            </Button>
            <Crafting start={crafting} />
          </>
        ) : (
          <>
            <Header preview={preview} onSocial={() => setTab("social")} />
            <Tabs value={tab} onValueChange={(v) => setTab(String(v))} className="min-h-0 flex-1 gap-3">
              <TabsList className="w-full rounded-lg bg-muted p-0.5 group-data-horizontal/tabs:h-8">
                {Object.entries(TABS).map(([v, label]) => (
                  <TabsTrigger key={v} value={v} className="rounded-md text-sm after:hidden data-active:bg-card data-active:shadow-sm">
                    {label}
                  </TabsTrigger>
                ))}
              </TabsList>
              <TabsContent value="wardrobe" className="flex min-h-0 flex-col">
                <Inventory focus={focus} onPreview={setPreview} onCraft={setCrafting} />
              </TabsContent>
              <TabsContent value="social" className="flex min-h-0 flex-col">
                <Lobby />
              </TabsContent>
            </Tabs>
          </>
        )}
        <Toaster />
      </main>
    </TooltipProvider>
  );
}

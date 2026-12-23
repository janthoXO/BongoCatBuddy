import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { BanIcon, BookmarkPlusIcon, CheckIcon, DicesIcon, EyeIcon, EyeOffIcon, HammerIcon, ListFilterIcon, PackageOpenIcon, SearchIcon, StarIcon, Trash2Icon } from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuTrigger } from "@/components/ui/context-menu";
import { DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty";
import { InputGroup, InputGroupAddon, InputGroupInput } from "@/components/ui/input-group";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Skeleton } from "@/components/ui/skeleton";
import { Toggle } from "@/components/ui/toggle";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { COSMETICS, NONE, QUALITIES, applyPreset, craftable, isCosmetic, presetId, toPreset, tryOn, useItems, useOnline, type Cosmetic, type Item, type Quality, type Recipe } from "@/lib/items";
import { MAX_WHEEL_EMOTES, usePrefs, type Preset, type Prefs } from "@/lib/prefs";
import { cn } from "@/lib/utils";
import { ItemIcon, QualityDot, tint } from "./ItemIcon";

const CATEGORIES = {
  hat: "Hats",
  skin: "Skins",
  bongos: "Bongos",
  emote: "Emotes",
} as const;
type Category = keyof typeof CATEGORIES;

/** Tokens and UI themes (they only theme the game's own menus) have nothing to do here: not listed. */
function categoryOf(i: Item): Category | null {
  if (isCosmetic(i.slot)) return i.slot;
  if (i.slot === "emote" || i.slot === "consumable") return "emote";
  return null;
}

const NONE_NAMES: Record<Cosmetic, string> = { hat: "No hat", skin: "Default skin", bongos: "No bongos" };
/** Wear none: first tile of hats and bongos, and what presets try on for an empty slot. */
const none = (slot: Cosmetic): Item => ({
  id: NONE, name: NONE_NAMES[slot], slot, quality: null,
  craftQuality: null, craftGroup: null, color: "", qty: 0,
});
const noneFor = (c: Category) => (c === "hat" || c === "bongos" ? none(c) : null);

const toggle = (list: number[], id: number) =>
  list.includes(id) ? list.filter((x) => x !== id) : [...list, id];

const segment =
  "h-7 rounded-md px-3 text-sm aria-pressed:bg-card dark:aria-pressed:bg-white/15 aria-pressed:text-foreground aria-pressed:shadow-sm aria-pressed:hover:bg-card";

const checkBadge = (
  <span className="absolute -top-1 -right-1 flex size-4 items-center justify-center rounded-full bg-primary text-primary-foreground ring-2 ring-card">
    <CheckIcon className="size-3" strokeWidth={3} />
  </span>
);

/** Pointing at an item tries it on (see `tryOn`), a click wears it or puts it in the emote wheel, right click marks it as favorite or hides it. */
export function Inventory({ focus, onCraft }: {
  /** an item to mark and scroll to (from the overlay), once per `k` */
  focus: { id: number; k: number } | null;
  onCraft: (start: Recipe) => void;
}) {
  const { owned, catalog } = useItems();
  const [prefs, update] = usePrefs();
  const [category, setCategory] = useState<Category>("hat");
  const [showHidden, setShowHidden] = useState(false);
  const [marked, setMarked] = useState<number | null>(null);
  const [menuFor, setMenuFor] = useState<Item | null>(null);
  const [query, setQuery] = useState("");
  const [qualities, setQualities] = useState<Quality[]>([]);
  const [presetMenu, setPresetMenu] = useState<Preset | null>(null);
  const online = useOnline();

  const visible = useMemo(() => {
    const q = query.trim().toLowerCase();
    return (owned ?? []).filter(
      (i) =>
        (showHidden || !prefs.hidden.includes(i.id)) &&
        (!q || i.name.toLowerCase().includes(q)) &&
        (qualities.length === 0 || (i.quality !== null && qualities.includes(i.quality))),
    );
  }, [owned, showHidden, prefs.hidden, query, qualities]);
  const counts = useMemo(() => {
    const c: Record<Category, number> = { hat: 0, skin: 0, bongos: 0, emote: 0 };
    for (const i of visible) {
      const cat = categoryOf(i);
      if (cat) c[cat]++;
    }
    return c;
  }, [visible]);
  const items = useMemo(() => {
    const rank = (i: Item) => (i.quality ? QUALITIES.indexOf(i.quality) : -1);
    const list = visible
      .filter((i) => categoryOf(i) === category)
      .sort(
        (a, b) =>
          Number(prefs.favorites.includes(b.id)) - Number(prefs.favorites.includes(a.id)) ||
          rank(b) - rank(a) ||
          a.name.localeCompare(b.name),
      );
    const n = noneFor(category);
    return n && list.length && !query.trim() && !qualities.length ? [n, ...list] : list;
  }, [visible, category, prefs.favorites, query, qualities]);

  const recipe = useMemo(() => craftable(owned), [owned]);

  // The item may not be in `owned` yet (inventory event still on its way): wait for it.
  const focused = useRef(0);
  useEffect(() => {
    const it = focus && focus.k !== focused.current ? owned?.find((i) => i.id === focus.id) : undefined;
    const c = it && categoryOf(it);
    if (!it || !c) return;
    focused.current = focus!.k;
    setCategory(c);
    setQuery("");
    setQualities([]);
    if (prefs.hidden.includes(it.id)) setShowHidden(true);
    setMarked(it.id);
    setTimeout(() => document.querySelector(`[data-item="${it.id}"]`)?.scrollIntoView({ block: "nearest" }), 50);
  }, [focus?.k, owned]);

  const worn = (s: Cosmetic) => owned?.find((o) => o.id === prefs.equipped[s]);
  const isEquipped = (i: Item) =>
    isCosmetic(i.slot)
      ? i.id === NONE ? !worn(i.slot) : prefs.equipped[i.slot] === i.id
      : prefs.emotes.includes(i.id);
  useEffect(() => () => tryOn(), []);

  /** Equip/unequip or add/remove from the wheel. */
  function primary(item: Item) {
    setMarked(null);
    // taken off: show that, not the item still pointed at
    tryOn(...(isEquipped(item) ? [] : [item]));
    if (isCosmetic(item.slot)) {
      const { [item.slot]: _, ...rest } = prefs.equipped;
      update({ equipped: isEquipped(item) || item.id === NONE ? rest : { ...prefs.equipped, [item.slot]: item.id } });
    } else if (item.slot === "emote" || item.slot === "consumable") {
      if (!isEquipped(item) && prefs.emotes.length >= MAX_WHEEL_EMOTES) return void toast(`The emote wheel is full (${MAX_WHEEL_EMOTES})`);
      update({ emotes: toggle(prefs.emotes, item.id) });
    }
  }

  // the random outfit tried on while pointing at the dice; a click wears that one, the next click another
  const rolled = useRef<Promise<Prefs["equipped"]> | null>(null);
  const roll = () => invoke<Prefs["equipped"]>("roll_outfit");
  const itemsOf = (o: Prefs["equipped"]) => Object.values(o).flatMap((id) => catalog?.get(id) ?? []);
  function tryRandom() {
    const r = (rolled.current = roll());
    r.then((o) => rolled.current === r && tryOn(...itemsOf(o))).catch(() => {});
  }
  function endRandom() {
    rolled.current = null;
    tryOn();
  }
  async function wearRandom() {
    const r = rolled.current ?? roll();
    rolled.current = null;
    try {
      const equipped = await r;
      update({ equipped });
      tryOn(); // worn now; what was tried on would hide the next one
    } catch (e) {
      toast.error(String(e));
    }
  }

  const owns = (id: number) => !!owned?.some((i) => i.id === id);
  const outfit = toPreset({ skin: worn("skin")?.id, hat: worn("hat")?.id, bongos: worn("bongos")?.id });
  const isWorn = (p: Preset) => COSMETICS.every((s) => Math.max(presetId(p, s), 0) === Math.max(presetId(outfit, s), 0));
  const setPreset = (preset: Preset, keep: boolean) =>
    void invoke("set_preset", { preset, keep }).catch((e) => toast.error(String(e)));
  /** what picking `p` would change, to try it on */
  const presetItems = (p: Preset) =>
    COSMETICS.flatMap((s) => {
      const id = presetId(p, s);
      return id <= 0 ? none(s) : owns(id) ? (catalog?.get(id) ?? []) : [];
    });
  function wearPreset(p: Preset) {
    setMarked(null);
    update({ equipped: applyPreset(p, prefs.equipped, owns) });
    tryOn(); // worn now
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <div className="flex shrink-0 flex-col gap-2">
        <div className="flex items-center gap-2">
          <InputGroup className="h-9 flex-1 rounded-lg border-0 bg-card">
            <InputGroupAddon>
              <SearchIcon />
            </InputGroupAddon>
            <InputGroupInput
              placeholder="Search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              aria-label="Search items"
            />
          </InputGroup>
          <DropdownMenu>
            <DropdownMenuTrigger
              render={
                <Button
                  variant="ghost"
                  aria-label={`Filter by rarity${qualities.length ? `: ${qualities.join(", ")}` : ""}`}
                  title="Rarity"
                  className={cn("h-9 min-w-9 gap-1 rounded-lg bg-card px-2", qualities.length > 0 && "bg-accent")}
                />
              }
            >
              {qualities.length ? QUALITIES.filter((q) => qualities.includes(q)).map((q) => <QualityDot key={q} quality={q} />) : <ListFilterIcon />}
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-auto">
              {QUALITIES.map((q) => (
                <DropdownMenuCheckboxItem
                  key={q}
                  checked={qualities.includes(q)}
                  onCheckedChange={(on) => setQualities((s) => (on ? [...s, q] : s.filter((x) => x !== q)))}
                  className="capitalize"
                >
                  <QualityDot quality={q} />
                  {q}
                </DropdownMenuCheckboxItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  variant="ghost"
                  disabled={!catalog}
                  onPointerEnter={tryRandom}
                  onPointerLeave={endRandom}
                  onFocus={(e) => e.currentTarget.matches(":focus-visible") && tryRandom()}
                  onBlur={endRandom}
                  onClick={() => void wearRandom()}
                  aria-label="Random outfit"
                  className="size-9 rounded-lg bg-card"
                />
              }
            >
              <DicesIcon />
            </TooltipTrigger>
            <TooltipContent>Random outfit</TooltipContent>
          </Tooltip>
          <Tooltip>
            <TooltipTrigger
              render={
                <Toggle
                  pressed={showHidden}
                  onPressedChange={setShowHidden}
                  aria-label="Show hidden items"
                  className="size-9 rounded-lg bg-card aria-pressed:bg-accent aria-pressed:text-primary"
                />
              }
            >
              {showHidden ? <EyeIcon /> : <EyeOffIcon />}
            </TooltipTrigger>
            <TooltipContent>{showHidden ? "Hiding nothing" : "Show hidden items"}</TooltipContent>
          </Tooltip>
        </div>
        <ToggleGroup
          value={[category]}
          onValueChange={(v) => {
            if (!v[0]) return;
            setCategory(v[0] as Category);
            tryOn();
          }}
          className="w-full rounded-lg bg-muted p-0.5"
        >
          {(Object.keys(CATEGORIES) as Category[]).map((c) => (
            <ToggleGroupItem key={c} value={c} className={cn(segment, "flex-1")}>
              {CATEGORIES[c]}
              <span className="tabular-nums opacity-70">{counts[c]}</span>
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      </div>
      {owned && (
        <ContextMenu>
          <ContextMenuTrigger
            className="flex shrink-0 gap-2 overflow-x-auto p-1"
            onPointerLeave={() => tryOn()}
            onBlur={() => tryOn()}
            onContextMenu={(e) => {
              const n = (e.target as Element).closest<HTMLElement>("[data-preset]")?.dataset.preset;
              if (n !== undefined) return setPresetMenu(prefs.presets[Number(n)]);
              // nothing to do for "save" or between the tiles
              e.preventBaseUIHandler();
              e.preventDefault();
            }}
          >
            <Tooltip>
              <TooltipTrigger
                render={
                  <Button
                    variant="ghost"
                    disabled={!online || !COSMETICS.some(worn) || prefs.presets.some(isWorn)}
                    onClick={() => setPreset(outfit, true)}
                    aria-label="Save outfit"
                    className="size-10 shrink-0 rounded-lg bg-card"
                  />
                }
              >
                <BookmarkPlusIcon />
              </TooltipTrigger>
              <TooltipContent>Save outfit</TooltipContent>
            </Tooltip>
            {prefs.presets.map((p, n) => {
              const parts = COSMETICS.flatMap((s) => catalog?.get(presetId(p, s)) ?? []);
              const label = parts.map((i) => i.name).join(", ") || "Nothing worn";
              return (
                <button
                  key={n}
                  type="button"
                  data-preset={n}
                  title={label}
                  aria-label={label}
                  aria-pressed={isWorn(p)}
                  onPointerEnter={() => tryOn(...presetItems(p))}
                  onPointerLeave={() => tryOn()}
                  onFocus={(e) => e.currentTarget.matches(":focus-visible") && tryOn(...presetItems(p))}
                  onClick={() => wearPreset(p)}
                  className="relative flex h-10 min-w-10 shrink-0 items-center justify-center -space-x-2.5 rounded-lg bg-card px-1.5 outline-none transition-colors hover:bg-accent focus-visible:ring-3 focus-visible:ring-ring/60"
                >
                  {parts.map((i) => (
                    <ItemIcon key={i.id} item={i} className="size-7" />
                  ))}
                  {isWorn(p) && checkBadge}
                </button>
              );
            })}
          </ContextMenuTrigger>
          {presetMenu && (
            <ContextMenuContent>
              <ContextMenuItem disabled={!online} onClick={() => setPreset(presetMenu, false)}>
                <Trash2Icon />
                Delete preset
              </ContextMenuItem>
            </ContextMenuContent>
          )}
        </ContextMenu>
      )}
      <ScrollArea className="min-h-0 flex-1">
        {!owned ? (
          <div className="grid grid-cols-[repeat(auto-fill,64px)] gap-2.5 p-1.5">
            {Array.from({ length: 24 }, (_, n) => (
              <Skeleton key={n} className="size-16 rounded-xl" />
            ))}
          </div>
        ) : items.length === 0 ? (
          <Empty>
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <PackageOpenIcon />
              </EmptyMedia>
              <EmptyTitle>Nothing here</EmptyTitle>
              <EmptyDescription>
                {query || qualities.length
                  ? "No items match your filters."
                  : `You don't own any ${CATEGORIES[category].toLowerCase()} yet.`}
              </EmptyDescription>
            </EmptyHeader>
          </Empty>
        ) : (
          <ContextMenu>
            <ContextMenuTrigger
              className="grid grid-cols-[repeat(auto-fill,64px)] justify-between gap-2.5 p-1.5 pr-3"
              onPointerLeave={() => tryOn()}
              onBlur={() => tryOn()}
              onContextMenu={(e) => {
                const id = Number((e.target as Element).closest<HTMLElement>("[data-item]")?.dataset.item ?? NONE);
                if (id !== NONE) return setMenuFor(items.find((i) => i.id === id) ?? null);
                // nothing to do for "none" or between the tiles
                e.preventBaseUIHandler();
                e.preventDefault();
              }}
            >
              {items.map((i) => (
                <Tooltip key={i.id}>
                  <TooltipTrigger
                    render={
                      <button
                        type="button"
                        data-item={i.id}
                        aria-label={i.name}
                        aria-pressed={isEquipped(i)}
                        onPointerEnter={() => tryOn(i)}
                        onFocus={(e) => e.currentTarget.matches(":focus-visible") && tryOn(i)}
                        onClick={() => primary(i)}
                        style={tint(i.quality)}
                        className={cn(
                          "relative flex size-16 items-center justify-center rounded-xl bg-card outline-none transition-colors hover:bg-accent focus-visible:ring-3 focus-visible:ring-ring/60",
                          i.id === marked && "ring-2 ring-primary",
                          prefs.hidden.includes(i.id) && "opacity-50",
                        )}
                      />
                    }
                  >
                    {i.id === NONE ? <BanIcon className="size-8 text-muted-foreground" /> : <ItemIcon item={i} className="size-12" />}
                    {i.qty > 1 && (
                      <Badge variant="secondary" className="absolute -right-1 -bottom-1 h-4 px-1 text-[10px] tabular-nums">
                        {i.qty}
                      </Badge>
                    )}
                    {prefs.favorites.includes(i.id) && (
                      <StarIcon className="absolute top-1 left-1 size-3.5 fill-primary text-primary" />
                    )}
                    {isEquipped(i) && checkBadge}
                  </TooltipTrigger>
                  <TooltipContent>{i.name}</TooltipContent>
                </Tooltip>
              ))}
            </ContextMenuTrigger>
            {menuFor && (
              <ContextMenuContent>
                <ContextMenuItem onClick={() => update({ favorites: toggle(prefs.favorites, menuFor.id) })}>
                  <StarIcon />
                  {prefs.favorites.includes(menuFor.id) ? "Unfavorite" : "Favorite"}
                </ContextMenuItem>
                <ContextMenuItem onClick={() => update({ hidden: toggle(prefs.hidden, menuFor.id) })}>
                  {prefs.hidden.includes(menuFor.id) ? <EyeIcon /> : <EyeOffIcon />}
                  {prefs.hidden.includes(menuFor.id) ? "Unhide" : "Hide"}
                </ContextMenuItem>
              </ContextMenuContent>
            )}
          </ContextMenu>
        )}
      </ScrollArea>
      {recipe && (
        <Button variant="secondary" size="sm" className="self-end" disabled={!online} onClick={() => onCraft(recipe)}>
          <HammerIcon />
          Craft
        </Button>
      )}
    </div>
  );
}

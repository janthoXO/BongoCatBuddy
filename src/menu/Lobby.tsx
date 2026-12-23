import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ChevronRightIcon, CopyIcon, EllipsisIcon, EyeIcon, EyeOffIcon, GiftIcon, GripVerticalIcon, LogInIcon, LogOutIcon, RefreshCwIcon, UserPlusIcon } from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from "@/components/ui/empty";
import { Input } from "@/components/ui/input";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Spinner } from "@/components/ui/spinner";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { iconUrl, useItems } from "@/lib/items";
import { VISIBILITY_NAMES, moveCat, ordered, useLobby, type Friend, type ListedLobby, type LobbyPage, type LobbyState, type Visibility } from "@/lib/lobby";
import { usePrefs } from "@/lib/prefs";

const chipClass =
  "h-7 rounded-md px-3 text-sm aria-pressed:bg-card dark:aria-pressed:bg-white/15 aria-pressed:shadow-sm";

const fail = (e: unknown) => void toast.error(String(e));

function Card({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-1.5">
      <h2 className="flex items-center gap-2 px-3 text-xs font-medium uppercase tracking-wide text-muted-foreground">
        <span className="flex-1">{title}</span>
        {action}
      </h2>
      <div className="flex flex-col gap-3 rounded-xl bg-card p-3">{children}</div>
    </section>
  );
}

function VisibilityPicker({ value, disabled, onChange }: { value: Visibility; disabled?: boolean; onChange: (v: Visibility) => void }) {
  return (
    <ToggleGroup spacing={0} className="w-fit rounded-lg bg-muted p-0.5" disabled={disabled} value={[String(value)]} onValueChange={(v) => v[0] && onChange(Number(v[0]) as Visibility)}>
      {VISIBILITY_NAMES.map((n, i) => (
        <ToggleGroupItem key={n} value={String(i)} className={chipClass}>
          {n}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  );
}

const Refresh = ({ onClick, loading }: { onClick: () => void; loading: boolean }) => (
  <Button variant="ghost" size="icon-sm" aria-label="Refresh" disabled={loading} onClick={onClick}>
    {loading ? <Spinner /> : <RefreshCwIcon />}
  </Button>
);

/** Runs a lobby command, tracking whether one is pending and toasting failures. */
function useRun() {
  const [busy, setBusy] = useState(false);
  const run = useCallback(async (cmd: string, args?: Record<string, unknown>) => {
    setBusy(true);
    try {
      await invoke(cmd, args);
      return true;
    } catch (e) {
      fail(e);
      return false;
    } finally {
      setBusy(false);
    }
  }, []);
  return [busy, run] as const;
}

const LOBBIES = 5; // public lobbies shown at first, and added by "Show more"

function PublicLobbies({ busy, run }: { busy: boolean; run: ReturnType<typeof useRun>[1] }) {
  const [list, setList] = useState<ListedLobby[] | null>(null);
  const [more, setMore] = useState(false);
  const [shown, setShown] = useState(LOBBIES);
  const [loading, setLoading] = useState(false);
  // Steam has no offset: the next page skips every lobby name we already have (unnamed ones can repeat, so dedupe by id)
  const load = useCallback((have: ListedLobby[]) => {
    setLoading(true);
    invoke<LobbyPage>("lobby_list", { skip: [...new Set(have.map((l) => l.name).filter(Boolean))] })
      .then((p) => {
        setList([...have, ...p.lobbies.filter((l) => !have.some((h) => h.id === l.id))]);
        setMore(p.more);
      })
      .catch((e) => {
        setList(have);
        setMore(false);
        fail(e);
      })
      .finally(() => setLoading(false));
  }, []);
  useEffect(() => load([]), [load]);

  return (
    <Card title="Public lobbies" action={<Refresh onClick={() => (setShown(LOBBIES), load([]))} loading={loading} />}>
      {list?.length === 0 ? (
        <Empty className="p-4">
          <EmptyHeader>
            <EmptyTitle>No public lobbies</EmptyTitle>
            <EmptyDescription>Create one and others can find it here.</EmptyDescription>
          </EmptyHeader>
        </Empty>
      ) : (
        list?.slice(0, shown).map((l) => (
          <div key={l.id} className="flex items-center gap-2">
            <span className="min-w-0 flex-1 truncate font-medium">{l.name || "Unnamed lobby"}</span>
            <Badge variant="secondary" className="tabular-nums">
              {l.members}/{l.max}
            </Badge>
            <Button size="sm" disabled={busy} onClick={() => run("lobby_join_id", { id: l.id })}>
              Join
            </Button>
          </div>
        ))
      )}
      {!list && <Spinner className="mx-auto" />}
      {list && (more || list.length > shown) && (
        <Button
          variant="outline"
          disabled={loading}
          onClick={() => {
            setShown(shown + LOBBIES);
            if (more && list.length < shown + LOBBIES) load(list);
          }}
        >
          {loading && <Spinner />}
          Show more
        </Button>
      )}
    </Card>
  );
}

function Browse({ friends }: { friends: ReactNode }) {
  const [prefs] = usePrefs();
  const [busy, run] = useRun();
  const [code, setCode] = useState("");
  const [custom, setCustom] = useState("");
  const [vis, setVis] = useState<Visibility>(2);
  const join = () => code.length >= 5 && run("lobby_join", { code });

  return (
    <>
      <Card title="Join">
        <div className="flex gap-2">
          <Input
            value={code}
            maxLength={12}
            placeholder="Lobby code"
            onChange={(e) => setCode(e.target.value.trim())}
            onKeyDown={(e) => e.key === "Enter" && join()}
          />
          <Button disabled={busy || code.length < 5} onClick={join}>
            {busy && <Spinner />}
            Join
          </Button>
        </div>
        <Button variant="outline" disabled={busy} onClick={() => run("lobby_join_random")}>
          Join random
        </Button>
      </Card>
      <Card title="Create">
        <VisibilityPicker value={vis} onChange={setVis} />
        <div className="flex gap-2">
          <Input value={custom} maxLength={12} placeholder="Custom code (optional)" onChange={(e) => setCustom(e.target.value.trim())} />
          <Button
            disabled={busy || (custom.length > 0 && custom.length < 5)}
            onClick={() => run("lobby_create", { visibility: vis, code: custom || undefined, name: prefs.lobbyName, hideCode: prefs.hideLobbyCode })}
          >
            Create
          </Button>
        </div>
      </Card>
      {friends}
      <PublicLobbies busy={busy} run={run} />
    </>
  );
}

/** Friend ids we invited, by lobby id. */
type Invited = Record<string, string[]>;

function FriendRow({ f, lobby, invited, onInvite }: { f: Friend; lobby: LobbyState | null; invited: boolean; onInvite: () => void }) {
  const [busy, run] = useRun();
  const [open, setOpen] = useState(false);
  const here = f.lobby != null && f.lobby === lobby?.id;
  return (
    <div
      className="flex items-center gap-2"
      onContextMenu={(e) => {
        e.preventDefault();
        setOpen(true);
      }}
    >
      <span className="min-w-0 flex-1 truncate font-medium">{f.name}</span>
      {here ? <Badge>In your lobby</Badge> : f.lobby && <Badge variant="secondary">In a lobby</Badge>}
      {invited && <Badge variant="outline">Invited</Badge>}
      <DropdownMenu open={open} onOpenChange={setOpen}>
        <DropdownMenuTrigger render={<Button variant="ghost" size="icon-sm" aria-label="More" />}>
          <EllipsisIcon />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-auto">
          {f.in_game && (
            <DropdownMenuItem disabled={busy || !f.lobby || here} onClick={() => run("lobby_join_id", { id: f.lobby })}>
              <LogInIcon />
              Join game
            </DropdownMenuItem>
          )}
          <DropdownMenuItem disabled={invited || here} onClick={onInvite}>
            <UserPlusIcon />
            {lobby ? "Invite to lobby" : "Create lobby and invite"}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}

/** Online friends: the ones playing Bongo Cat (game or Buddy) up top, the rest folded away. */
function Friends({ lobby, invited, onInvited }: { lobby: LobbyState | null; invited: Invited; onInvited: (lobby: string, friend: string) => void }) {
  const [prefs] = usePrefs();
  const [friends, setFriends] = useState<Friend[] | null>(null);
  const [loading, setLoading] = useState(false);
  const poll = useCallback(
    () =>
      invoke<Friend[]>("lobby_friends")
        .then(setFriends)
        .catch((e) => {
          setFriends([]);
          fail(e);
        }),
    [],
  );
  const load = useCallback(() => {
    setLoading(true);
    poll().finally(() => setLoading(false));
  }, [poll]);
  useEffect(() => {
    load();
    // ponytail: poll, PersonaStateChange push if 5 s feels slow
    const t = setInterval(poll, 5000);
    return () => clearInterval(t);
  }, [load, poll]);

  const invite = (id: string) =>
    invoke<string>("lobby_invite", { friend: id, name: prefs.lobbyName, hideCode: prefs.hideLobbyCode })
      .then((l) => onInvited(l, id))
      .catch(fail);
  const row = (f: Friend) => (
    <FriendRow key={f.id} f={f} lobby={lobby} invited={!!lobby && !!invited[lobby.id]?.includes(f.id)} onInvite={() => invite(f.id)} />
  );
  const playing = friends?.filter((f) => f.in_game) ?? [];
  const others = friends?.filter((f) => !f.in_game) ?? [];

  return (
    <Card title="Friends" action={<Refresh onClick={load} loading={loading} />}>
      {friends && playing.length === 0 && <p className="text-sm text-muted-foreground">No friends playing Bongo Cat right now.</p>}
      {playing.map(row)}
      {others.length > 0 && (
        <details className="group">
          <summary className="flex cursor-pointer list-none items-center gap-1 text-sm font-medium text-muted-foreground">
            <ChevronRightIcon className="size-4 transition-transform group-open:rotate-90" />
            Other online friends · {others.length}
          </summary>
          <div className="mt-3 flex flex-col gap-3">{others.map(row)}</div>
        </details>
      )}
      {!friends && <Spinner className="mx-auto" />}
    </Card>
  );
}

function Joined({ lobby, friends }: { lobby: LobbyState; friends: ReactNode }) {
  const { catalog } = useItems();
  const [prefs, update] = usePrefs();
  const [busy, run] = useRun();
  const [name, setName] = useState(lobby.name);
  useEffect(() => setName(lobby.name), [lobby.name]);

  const saveName = async () => {
    if (name === lobby.name) return;
    if (!name.trim()) {
      // cleared: forget the saved name, keep the lobby's
      update({ lobbyName: undefined });
      return setName(lobby.name);
    }
    if (await run("lobby_configure", { name })) update({ lobbyName: name.trim() });
  };
  const toggleHideCode = async () => {
    const hideCode = !lobby.code_hidden;
    if (await run("lobby_configure", { hideCode })) update({ hideLobbyCode: hideCode });
  };
  const leave = () => run("lobby_leave");
  const toggleHidden = (id: string) =>
    update({ hiddenPlayers: prefs.hiddenPlayers.includes(id) ? prefs.hiddenPlayers.filter((h) => h !== id) : [...prefs.hiddenPlayers, id] });
  const icon = (id: number | null) => {
    const it = id == null ? undefined : catalog?.get(id);
    return it && <img key={id} src={iconUrl(it)} alt={it.name} title={it.name} className="size-6 object-contain" onError={(e) => (e.currentTarget.style.display = "none")} />;
  };

  const others = ordered(lobby.members.filter((m) => m.id !== lobby.me), prefs.catOrder);
  const mine = lobby.members.find((m) => m.id === lobby.me);
  const ids = others.map((o) => o.id);
  // Dragging a player reorders the list live; the order is saved on release (sets their cat's spot).
  const [drag, setDrag] = useState<{ id: string; to: number } | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const shown = others.filter((o) => o.id !== drag?.id);
  const dragged = drag && others.find((o) => o.id === drag.id);
  if (dragged) shown.splice(drag.to, 0, dragged);
  const startDrag = (id: string) => (e: React.PointerEvent<HTMLElement>) => {
    if (e.button !== 0 || (e.target as Element).closest("button")) return;
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    let to = ids.indexOf(id);
    setDrag({ id, to });
    const move = (ev: PointerEvent) => {
      const rows = [...list.current!.querySelectorAll<HTMLElement>("[data-row]")].filter((r) => r.dataset.row !== id);
      to = rows.filter((r) => {
        const b = r.getBoundingClientRect();
        return b.top + b.height / 2 < ev.clientY;
      }).length;
      setDrag({ id, to });
    };
    const end = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", end);
      el.removeEventListener("pointercancel", end);
      update({ catOrder: moveCat(ids, prefs.catOrder, id, to) });
      setDrag(null);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", end);
    el.addEventListener("pointercancel", end);
  };
  const row = (m: LobbyState["members"][number]) => {
    const hidden = prefs.hiddenPlayers.includes(m.id);
    const other = m.id !== lobby.me;
    return (
      <div
        key={m.id}
        data-row={other ? m.id : undefined}
        className={`flex touch-none items-center gap-2 select-none ${other ? "cursor-grab" : ""} ${drag?.id === m.id ? "cursor-grabbing opacity-60" : ""}`}
        onPointerDown={other ? startDrag(m.id) : undefined}
      >
        {other && <GripVerticalIcon className="-mx-1 size-4 shrink-0 text-muted-foreground" />}
        <span className="min-w-0 truncate font-medium">{m.name}</span>
        {m.id === lobby.me && <Badge>You</Badge>}
        {icon(m.hat)}
        {icon(m.skin)}
        {icon(m.bongos)}
        {(m.chest_ready || m.emote_chest_ready) && <GiftIcon className="size-4 text-primary" aria-label="Chest ready" />}
        <span className="flex-1" />
        {other && (
          <Button variant="ghost" size="icon-sm" aria-label={hidden ? "Show cat" : "Hide cat"} onClick={() => toggleHidden(m.id)}>
            {hidden ? <EyeOffIcon /> : <EyeIcon />}
          </Button>
        )}
      </div>
    );
  };

  return (
    <>
      <Card title="Lobby">
        {lobby.owner ? (
          <Input
            value={name}
            maxLength={32}
            placeholder="Lobby name"
            onChange={(e) => setName(e.target.value)}
            onBlur={saveName}
            onKeyDown={(e) => e.key === "Enter" && saveName()}
          />
        ) : (
          <p className="font-medium">{lobby.name || "Unnamed lobby"}</p>
        )}
        <div className="flex items-center gap-2">
          {lobby.visibility === 0 ? (
            <span className="rounded-md bg-muted px-2 py-1 text-sm">Private lobby</span>
          ) : (
            <>
              {lobby.code_hidden && !lobby.owner ? (
                <span className="rounded-md bg-muted px-2 py-1 text-sm">Code hidden by host</span>
              ) : (
                <>
                  <span className="rounded-md bg-muted px-2 py-1 font-mono text-sm">{lobby.code_hidden ? "•••••" : lobby.code}</span>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label="Copy code"
                    onClick={() => navigator.clipboard.writeText(lobby.code).then(() => toast("Copied"), fail)}
                  >
                    <CopyIcon />
                  </Button>
                </>
              )}
              {lobby.owner && (
                <Button
                  variant="ghost"
                  size="icon-sm"
                  disabled={busy}
                  aria-label={lobby.code_hidden ? "Show code to members" : "Hide code from members"}
                  onClick={toggleHideCode}
                >
                  {lobby.code_hidden ? <EyeIcon /> : <EyeOffIcon />}
                </Button>
              )}
            </>
          )}
        </div>
        <VisibilityPicker value={lobby.visibility} disabled={!lobby.owner || busy} onChange={(visibility) => run("lobby_configure", { visibility })} />
        <Button variant="destructive" disabled={busy} onClick={leave}>
          <LogOutIcon />
          Leave
        </Button>
      </Card>
      <Card title={`Players · ${lobby.members.length}`}>
        {mine && row(mine)}
        <div ref={list} className="flex flex-col gap-3">
          {shown.map(row)}
        </div>
        {others.length > 1 && <p className="text-xs text-muted-foreground">Drag players to set the order of their cats, or one cat onto another to swap them.</p>}
      </Card>
      {friends}
    </>
  );
}

export function Lobby() {
  const lobby = useLobby();
  useEffect(() => {
    const un = listen<string>("lobby-error", (e) => toast.error(e.payload));
    return () => void un.then((f) => f());
  }, []);

  // lives here so an invite that creates a lobby (Browse -> Joined) keeps it
  const [invited, setInvited] = useState<Invited>({});
  const onInvited = useCallback((l: string, f: string) => setInvited((v) => ({ ...v, [l]: [...(v[l] ?? []), f] })), []);
  const friends = <Friends lobby={lobby} invited={invited} onInvited={onInvited} />;

  return (
    <ScrollArea className="min-h-0 flex-1">
      <div className="flex flex-col gap-3 p-1 pr-3">{lobby ? <Joined lobby={lobby} friends={friends} /> : <Browse friends={friends} />}</div>
    </ScrollArea>
  );
}

import { useEffect, useRef, useState } from "react";
import { availableMonitors, getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import { MAX_SPEECH, type Friend } from "@/lib/lobby";
import { isCommand, runCommand, suggest, type Ctx, type Suggestion } from "./commands";
import { clicks } from "./parts";

const LIST = "chat-suggestions";
const ROW = 22; // px

type Open = { text: string; at: number; error: string | null; busy: boolean };

/**
 * The chat input's state: chat goes to `say`, commands (see `commands.ts`) run, `tell` says what
 * comes of them. The overlay puts `input` into the score tag and `list` above it.
 */
export function useChat(ctx: Omit<Ctx, "friends" | "screens" | "call">, say: (text: string) => void, tell: (text: string) => void) {
  const [open, setOpen] = useState<Open | null>(null);
  // counts openings, so a slow command doesn't close a later one
  const session = useRef(0);
  const [friends, setFriends] = useState<Friend[]>([]);
  const [screens, setScreens] = useState<string[]>([]);
  const c: Ctx = { ...ctx, friends, screens, call: invoke };
  const change = (patch: Partial<Open>) => setOpen((o) => o && { ...o, ...patch });

  const start = () => {
    session.current++;
    setOpen({ text: "", at: 0, error: null, busy: false });
    void getCurrentWindow().setFocus().catch(() => {}); // the click alone may not give it the keyboard
    invoke<Friend[]>("lobby_friends").then(setFriends).catch(() => {});
    availableMonitors().then((all) => setScreens(all.flatMap((m) => m.name ?? []))).catch(() => {});
  };
  const close = () => {
    session.current++;
    setOpen(null);
  };

  const enter = async () => {
    if (!open || open.busy) return;
    const { text } = open;
    if (!isCommand(text)) {
      if (text.trim() && !ctx.lobby) return change({ error: "Not in a lobby" });
      close();
      return say(text);
    }
    const mine = session.current;
    change({ busy: true, error: null });
    try {
      const said = await runCommand(text, c);
      if (session.current === mine) close();
      if (said) tell(said);
    } catch (e) {
      if (session.current === mine) change({ busy: false, error: String(e) });
      else tell(String(e));
    }
  };
  const blur = () => {
    if (!open) return;
    close();
    if (!open.busy && ctx.lobby && !isCommand(open.text)) say(open.text);
  };

  const options = open && !open.error && !open.busy ? suggest(open.text, c) : [];
  const complete = (s?: Suggestion) => s && change({ text: s.text, at: 0 });
  const keys = (e: React.KeyboardEvent) => {
    if (e.nativeEvent.isComposing) return;
    if (e.key === "Enter") void enter();
    else if (e.key === "Escape") close();
    // Tab never leaves the input: that would send what is in it
    else if (e.key === "Tab") complete(options[open!.at]);
    else if ((e.key === "ArrowDown" || e.key === "ArrowUp") && options.length)
      change({ at: (open!.at + (e.key === "ArrowDown" ? 1 : -1) + options.length) % options.length });
    else return;
    e.preventDefault();
  };

  return {
    open: !!open,
    start,
    input: (width: number) => (
      <input
        autoFocus
        role="combobox"
        aria-label="Say something, or a command"
        aria-autocomplete="list"
        aria-expanded={options.length > 0}
        aria-controls={LIST}
        aria-activedescendant={options.length ? `${LIST}-${open!.at}` : undefined}
        maxLength={MAX_SPEECH}
        placeholder={ctx.lobby ? "Say something or /" : "/command or :emote"}
        spellCheck={false}
        autoComplete="off"
        value={open?.text ?? ""}
        readOnly={open?.busy}
        onChange={(e) => change({ text: e.currentTarget.value, at: 0, error: null })}
        onKeyDown={keys}
        onBlur={blur}
        className={`block max-w-full bg-transparent px-3 text-xs leading-6 outline-none ${open?.busy ? "opacity-50" : ""}`}
        style={{ width }}
      />
    ),
    /** `room`: px it may be tall */
    list: (room: number) =>
      open?.error ? (
        <p role="alert" data-solid {...clicks("chatInput")} className="pill max-w-full px-2.5 py-1 text-center text-xs break-words text-destructive" style={{ borderRadius: 12 }}>
          {open.error}
        </p>
      ) : options.length ? (
        <Suggestions options={options} at={open!.at} room={room} onPick={complete} />
      ) : null,
  };
}

function Suggestions({ options, at, room, onPick }: { options: Suggestion[]; at: number; room: number; onPick: (s: Suggestion) => void }) {
  const active = useRef<HTMLLIElement>(null);
  useEffect(() => active.current?.scrollIntoView({ block: "nearest" }), [at, options[at]?.text]);
  return (
    <ul
      id={LIST}
      role="listbox"
      aria-label="Suggestions"
      data-solid
      {...clicks("chatInput")}
      onMouseDown={(e) => e.preventDefault()} // the input keeps the focus
      onWheel={(e) => e.stopPropagation()} // scrolls, not resizes
      className="pill tag-scroll w-full overflow-y-auto p-0.5 text-xs"
      style={{ maxHeight: Math.max(ROW + 4, Math.min(6.5 * ROW, room)), borderRadius: 12 }}
    >
      {options.map((s, i) => (
        <li
          key={s.text}
          id={`${LIST}-${i}`}
          ref={i === at ? active : undefined}
          role="option"
          aria-selected={i === at}
          title={s.hint}
          onClick={() => onPick(s)}
          className={`flex items-center gap-2 rounded-[10px] px-2 ${i === at ? "bg-accent" : ""}`}
          style={{ height: ROW }}
        >
          <span className="max-w-full shrink-0 truncate">{s.label}</span>
          <span className="truncate text-[10px] text-muted-foreground">{s.hint}</span>
        </li>
      ))}
    </ul>
  );
}

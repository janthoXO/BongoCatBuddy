// Ignored, not `types: node`: node's types would change what setTimeout returns in the whole app.
// @ts-ignore
import assert from "node:assert/strict";
// @ts-ignore
import { test } from "node:test";
import { applyPreset, SNOWBALL } from "../lib/items.ts";
import { isCommand, runCommand, suggest, type Ctx } from "./commands.ts";

const item = (id: number, name: string, slot: string) => ({ id, name, slot, qty: 2 }) as Ctx["items"][number];
const ball = item(SNOWBALL, "Snowball Consumable", "consumable");

/** A Ctx that logs what commands do. */
function fake(over: Partial<Ctx> = {}) {
  const log: unknown[][] = [];
  const friends = [{ name: "Some Friend", lobby: "123" }] as Ctx["friends"];
  const c: Ctx = {
    prefs: { alwaysSolid: false, equipped: { hat: 1, skin: 2 }, presets: [{ SkinItemId: -1, HatItemId: 3, BongosItemId: 0 }] } as unknown as Ctx["prefs"],
    update: (patch) => void log.push(["update", patch]),
    call: async <T>(command: string, args?: object) => {
      log.push([command, args]);
      return (command === "lobby_friends" ? friends : null) as T;
    },
    lobby: null,
    items: [item(3, "Party Hat", "hat")],
    emotes: [ball, item(4, "Wave Emoji", "emote"), item(5, "Rocket Consumable", "consumable")],
    players: [{ id: "765", name: "Ann" }],
    friends,
    screens: [],
    chests: { cosmetic: false, emote: false },
    emote: (i, to) => void log.push(["emote", i.id, to]),
    resize: (scale) => void log.push(["resize", scale]),
    ...over,
  };
  return { c, log };
}

/** What running `text` did. */
async function did(text: string, over?: Partial<Ctx>) {
  const { c, log } = fake(over);
  await runCommand(text, c);
  return log;
}

/** Commands throw plain strings, and do nothing then. */
async function refuses(text: string, over?: Partial<Ctx>) {
  const { c, log } = fake(over);
  await assert.rejects(runCommand(text, c), (e: unknown) => typeof e === "string", text);
  assert.deepEqual(log, [], text);
}

const inLobby = { lobby: { id: "9" } as Ctx["lobby"] };

test("chat or command", () => {
  for (const t of ["hi", ":)", ":D", ":", " /shuffle", " :wave"]) assert.equal(isCommand(t), false, t);
  for (const t of ["/shuffle", "/", ":wave", ":DD"]) assert.equal(isCommand(t), true, t);
});

test("commands", async () => {
  const quit = [["menu_action", { id: "quit" }]];
  assert.deepEqual(await did("/quit"), quit);
  assert.deepEqual(await did("/exit"), quit);
  await refuses("/q");

  const solid = { prefs: { alwaysSolid: true } as Ctx["prefs"] };
  assert.deepEqual(await did("/ghost"), [["update", { alwaysSolid: true }]]);
  assert.deepEqual(await did("/ghost", solid), [["update", { alwaysSolid: false }]]);
  assert.deepEqual(await did("/ghost on", solid), [["update", { alwaysSolid: false }]]);

  assert.deepEqual(await did("/size 125"), [["resize", 1.25]]);
  assert.deepEqual(await did("/size 125%"), [["resize", 1.25]]);
  await refuses("/size 20");
  await refuses("/size abc");

  assert.deepEqual(await did("/equip party hat"), [["update", { equipped: { hat: 3, skin: 2 } }]]);
  assert.deepEqual(await did("/unequip hat"), [["update", { equipped: { skin: 2 } }]]);

  await refuses("/join");
  assert.deepEqual(await did("/join AbC12"), [["lobby_join", { code: "AbC12" }]]);
  assert.deepEqual(await did("/join @Some Friend"), [["lobby_friends", undefined], ["lobby_join_id", { id: "123" }]]);
  await refuses("/leave");
  await refuses("/leave now", inLobby);

  assert.deepEqual(await did(":snowball ann", inLobby), [["emote", SNOWBALL, { cat: "765" }]]);
  await refuses(":snowball", inLobby);
  await refuses(":rocket");
  assert.deepEqual(await did(":wave"), [["emote", 4, undefined]]);
});

test("suggestions", () => {
  const { c } = fake();
  const first = (t: string) => suggest(t, c)[0]?.text;
  assert.equal(first("/q"), "/quit");
  assert.equal(first("/eq"), "/equip ");
  assert.equal(first(":snowball a"), ":snowball Ann");
  assert.deepEqual(suggest("hello", c), []);
});

test("/preset", async () => {
  assert.deepEqual(await did("/preset 1"), [["update", { equipped: { hat: 3 } }]]);
  assert.deepEqual(await did("/preset save"), [["set_preset", { preset: { SkinItemId: 2, HatItemId: 1, BongosItemId: 0 }, keep: true }]]);
  for (const t of ["/preset", "/preset 0", "/preset 2", "/preset x"]) await refuses(t);
});

test("outfit preset: none takes off, unowned leaves the slot, owned is worn", () => {
  const preset = { SkinItemId: -1, HatItemId: 5, BongosItemId: 7 };
  assert.deepEqual(applyPreset(preset, { hat: 1, skin: 2 }, (id) => id === 7), { hat: 1, bongos: 7 });
});

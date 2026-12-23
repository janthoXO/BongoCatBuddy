import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Score = { current: number; lifetime: number };

// One store for the window, so what shows the score updates by itself and a tap renders only that.
let score: Score | null = null;
let started = false;
const subs = new Set<() => void>();
const set = (s: Score | null) => {
  score = s;
  subs.forEach((f) => f());
};
function subscribe(f: () => void) {
  subs.add(f);
  if (!started) {
    started = true;
    void listen<Score>("score", (e) => set(e.payload));
    // an event that came in meanwhile is newer
    invoke<Score | null>("get_score").then((s) => score ?? set(s)).catch(() => {});
  }
  return () => void subs.delete(f);
}

/** What `pick` takes from our score (null until Steam is up); renders only when that changes, so pick no new objects. */
export const useScore = <T>(pick: (s: Score | null) => T) => useSyncExternalStore(subscribe, () => pick(score));

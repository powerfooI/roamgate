import { useSyncExternalStore } from "react";
import {
  onLocalStorageWrite,
  roamgateLocalStorage,
  subscribeLocalStorage,
} from "./browserStorage";
import type { ShortcutId } from "./shortcutBindings";

/*
 * The leader key, Vim's way: a key pressed first, then a letter, runs an
 * action (`<leader>e`: the file finder). One key for every view that has
 * leader bindings; Space unless changed in Preferences > Keyboard
 * shortcuts. Pure but for the stored key: testable without a DOM.
 */

export const LEADER_STORAGE_KEY = "leaderKey.v1";
/** Space, as Neovim setups usually have it. */
export const DEFAULT_LEADER = " ";
/** How long the leader waits for its letter. */
export const LEADER_TIMEOUT_MS = 1500;

/** A letter after the leader, and the action it runs. */
export type LeaderBinding = { key: string; id: ShortcutId; label: string };

/** The Files viewer's leader bindings (`<leader>e`, `<leader>b`). */
export const FILES_LEADER_BINDINGS: readonly LeaderBinding[] = [
  { key: "e", id: "files.finder", label: "find a file (fuzzy finder)" },
  { key: "b", id: "files.buffers", label: "switch among the open files" },
];

/** Keys a leader can't be: they start other things or can't be typed. */
const RESERVED = new Set([
  "Escape",
  "Enter",
  "Tab",
  "Backspace",
  ":",
  "?",
  "/",
]);

/** A stored or typed leader, or the default when it is none of the allowed. */
export function normalizeLeader(value: unknown): string {
  if (typeof value !== "string") return DEFAULT_LEADER;
  if (value === "Space") return " ";
  if ([...value].length !== 1 && !/^F\d{1,2}$/.test(value))
    return DEFAULT_LEADER;
  return RESERVED.has(value) ? DEFAULT_LEADER : value;
}

export function readLeader(storage: Storage = roamgateLocalStorage): string {
  try {
    return normalizeLeader(storage.getItem(LEADER_STORAGE_KEY));
  } catch {
    return DEFAULT_LEADER;
  }
}

export function writeLeader(
  value: string,
  storage: Storage = roamgateLocalStorage,
): void {
  const leader = normalizeLeader(value);
  if (leader === DEFAULT_LEADER) storage.removeItem(LEADER_STORAGE_KEY);
  else storage.setItem(LEADER_STORAGE_KEY, leader);
}

/** The leader key, live: changing it in Preferences applies at once. */
export function useLeaderKey(): string {
  return useSyncExternalStore(
    (notify) => {
      const changed = (key: string | null) => {
        if (key === null || key === LEADER_STORAGE_KEY) notify();
      };
      // Another tab's change, and this page's own (no storage event here).
      const otherTabs = subscribeLocalStorage(changed);
      const thisPage = onLocalStorageWrite(changed);
      return () => {
        otherTabs();
        thisPage();
      };
    },
    () => readLeader(),
    () => DEFAULT_LEADER,
  );
}

/** The leader as a key cap: "Space", else the key itself. */
export function leaderLabel(leader: string): string {
  return leader === " " ? "Space" : leader;
}

type LeaderEvent = Pick<
  KeyboardEvent,
  "key" | "ctrlKey" | "metaKey" | "altKey"
>;

/**
 * A leader sequence as keys come: `press` answers "leader" for the leader
 * itself (wait for the letter), the binding its letter names, or null (the
 * key is not the sequence's: it goes on as usual, and a pending leader is
 * dropped). A letter later than LEADER_TIMEOUT_MS is a new key.
 */
export function leaderSequence(
  bindings: readonly LeaderBinding[],
  now: () => number = Date.now,
) {
  let pendingSince: number | null = null;
  return {
    get pending() {
      return pendingSince !== null && now() - pendingSince <= LEADER_TIMEOUT_MS;
    },
    cancel() {
      pendingSince = null;
    },
    press(event: LeaderEvent, leader: string): "leader" | LeaderBinding | null {
      const plain = !event.ctrlKey && !event.metaKey && !event.altKey;
      const waiting =
        pendingSince !== null && now() - pendingSince <= LEADER_TIMEOUT_MS;
      pendingSince = null;
      if (!plain) return null;
      if (waiting) {
        const binding = bindings.find((each) => each.key === event.key);
        if (binding) return binding;
        // The leader twice: still waiting for a letter.
        if (event.key !== leader) return null;
      } else if (event.key !== leader) return null;
      pendingSince = now();
      return "leader";
    },
  };
}

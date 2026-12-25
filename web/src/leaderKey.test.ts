import { describe, expect, test } from "bun:test";
import {
  DEFAULT_LEADER,
  FILES_LEADER_BINDINGS,
  LEADER_STORAGE_KEY,
  LEADER_TIMEOUT_MS,
  leaderLabel,
  leaderSequence,
  normalizeLeader,
  readLeader,
  writeLeader,
} from "./leaderKey";

const key = (key: string, mods: Partial<KeyboardEvent> = {}) => ({
  key,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  ...mods,
});

function memoryStorage(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear: () => map.clear(),
    getItem: (k) => map.get(k) ?? null,
    key: (i) => [...map.keys()][i] ?? null,
    removeItem: (k) => void map.delete(k),
    setItem: (k, v) => void map.set(k, v),
  };
}

describe("leader key", () => {
  test("defaults to Space and refuses keys that start other things", () => {
    expect(DEFAULT_LEADER).toBe(" ");
    expect(normalizeLeader(undefined)).toBe(" ");
    expect(normalizeLeader("Space")).toBe(" ");
    expect(normalizeLeader(",")).toBe(",");
    expect(normalizeLeader("\\")).toBe("\\");
    expect(normalizeLeader(":")).toBe(" ");
    expect(normalizeLeader("Escape")).toBe(" ");
    expect(normalizeLeader("ab")).toBe(" ");
    expect(leaderLabel(" ")).toBe("Space");
    expect(leaderLabel(",")).toBe(",");
  });

  test("is stored only when it is not the default", () => {
    const storage = memoryStorage();
    writeLeader(",", storage);
    expect(storage.getItem(LEADER_STORAGE_KEY)).toBe(",");
    expect(readLeader(storage)).toBe(",");
    writeLeader(" ", storage);
    expect(storage.getItem(LEADER_STORAGE_KEY)).toBeNull();
    expect(readLeader(storage)).toBe(" ");
  });

  test("the leader then a letter runs its binding", () => {
    const now = 0;
    const sequence = leaderSequence(FILES_LEADER_BINDINGS, () => now);
    expect(sequence.press(key(" "), " ")).toBe("leader");
    expect(sequence.pending).toBe(true);
    const bound = sequence.press(key("e"), " ");
    expect(bound).toMatchObject({ id: "files.finder" });
    expect(sequence.pending).toBe(false);
    expect(sequence.press(key(" "), " ")).toBe("leader");
    expect(sequence.press(key("b"), " ")).toMatchObject({
      id: "files.buffers",
    });
  });

  test("another key, a modifier or a late letter is not the sequence's", () => {
    let now = 0;
    const sequence = leaderSequence(FILES_LEADER_BINDINGS, () => now);
    expect(sequence.press(key("e"), " ")).toBeNull();
    expect(sequence.press(key(" "), " ")).toBe("leader");
    expect(sequence.press(key("z"), " ")).toBeNull();
    expect(sequence.pending).toBe(false);
    expect(sequence.press(key(" ", { ctrlKey: true }), " ")).toBeNull();
    expect(sequence.press(key(" "), " ")).toBe("leader");
    now += LEADER_TIMEOUT_MS + 1;
    expect(sequence.press(key("e"), " ")).toBeNull();
  });

  test("another leader key works the same", () => {
    const sequence = leaderSequence(FILES_LEADER_BINDINGS, () => 0);
    expect(sequence.press(key(" "), ",")).toBeNull();
    expect(sequence.press(key(","), ",")).toBe("leader");
    expect(sequence.press(key("e"), ",")).toMatchObject({
      id: "files.finder",
    });
  });
});

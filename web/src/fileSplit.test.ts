import { describe, expect, test } from "bun:test";
import {
  CLOSED_FILE_SPLIT,
  closeFileSplit,
  fileSplitStorageKey,
  openFileSplit,
  parseFileSplit,
  readFileSplit,
  writeFileSplit,
} from "./fileSplit";
import type { ResourceScope } from "./workspaceResource";

const scope = {
  kind: "workspace",
  connectionId: "local",
  workspaceId: "w1",
} as ResourceScope;

function memoryStorage() {
  const values = new Map<string, string>();
  return {
    values,
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
    removeItem: (key: string) => void values.delete(key),
  };
}

describe("the Files view's split", () => {
  test("is closed when nothing (or something broken) is stored", () => {
    expect(parseFileSplit(null)).toEqual(CLOSED_FILE_SPLIT);
    expect(parseFileSplit("{")).toEqual(CLOSED_FILE_SPLIT);
    expect(parseFileSplit("3")).toEqual(CLOSED_FILE_SPLIT);
  });

  test("reads back what was stored, its ratio kept in bounds", () => {
    expect(
      parseFileSplit(
        JSON.stringify({
          open: true,
          orientation: "rows",
          path: "src/a.ts",
          line: 12,
          ratio: 0.95,
          focus: "secondary",
        }),
      ),
    ).toEqual({
      open: true,
      orientation: "rows",
      path: "src/a.ts",
      line: 12,
      ratio: 0.8,
      focus: "secondary",
    });
    expect(
      parseFileSplit(
        JSON.stringify({ open: true, orientation: "diagonal", line: -1 }),
      ),
    ).toEqual({ ...CLOSED_FILE_SPLIT, open: true });
  });

  test("is kept per workspace, and forgotten when closed at its defaults", () => {
    const storage = memoryStorage();
    const open = openFileSplit(CLOSED_FILE_SPLIT, { path: "b.md" });
    writeFileSplit(storage, scope, open);
    expect(readFileSplit(storage, scope)).toEqual(open);
    expect(
      readFileSplit(storage, { ...scope, workspaceId: "w2" } as ResourceScope),
    ).toEqual(CLOSED_FILE_SPLIT);
    writeFileSplit(storage, scope, closeFileSplit(open));
    expect(storage.values.has(fileSplitStorageKey(scope))).toBe(false);
    // A closed split remembers its size and direction.
    const resized = closeFileSplit({
      ...open,
      ratio: 0.3,
      orientation: "rows",
    });
    writeFileSplit(storage, scope, resized);
    expect(readFileSplit(storage, scope)).toEqual(resized);
  });

  test("opens on a file at a place, or keeps its own place", () => {
    const at = openFileSplit(CLOSED_FILE_SPLIT, {
      path: "b.md",
      fragment: "usage",
      orientation: "rows",
    });
    expect(at).toMatchObject({
      open: true,
      path: "b.md",
      fragment: "usage",
      orientation: "rows",
    });
    // Turned only: same file, same place.
    expect(openFileSplit(at, { orientation: "columns" })).toMatchObject({
      path: "b.md",
      fragment: "usage",
      orientation: "columns",
    });
    // Another file: the place was the other file's.
    expect(openFileSplit(at, { path: "c.md" }).fragment).toBeUndefined();
    expect(closeFileSplit(at)).toEqual({
      open: false,
      orientation: "rows",
      path: null,
      ratio: 0.5,
      focus: "primary",
    });
  });
});

import { describe, expect, test } from "bun:test";
import { finderKey, rankFiles, splitPath } from "./fileFinder";

const key = (key: string, mods: Partial<KeyboardEvent> = {}) => ({
  key,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  shiftKey: false,
  ...mods,
});

describe("rankFiles", () => {
  const paths = [
    "web/src/components/FilePreviewContent.tsx",
    "web/src/fileFinder.ts",
    "web/src/fuzzyMatch.ts",
    "crates/roamgate-workspace/src/files.rs",
    "README.md",
  ];

  test("an empty query lists the open files first, then the rest by name", () => {
    const rows = rankFiles(paths, "", ["web/src/fuzzyMatch.ts"]);
    expect(rows.map((row) => row.path)).toEqual([
      "web/src/fuzzyMatch.ts",
      "crates/roamgate-workspace/src/files.rs",
      "README.md",
      "web/src/components/FilePreviewContent.tsx",
      "web/src/fileFinder.ts",
    ]);
    expect(rows[0]!.open).toBe(true);
    expect(rows[1]!.open).toBe(false);
  });

  test("fuzzy letters match the name before the folders", () => {
    const rows = rankFiles(paths, "ffnd");
    expect(rows[0]!.path).toBe("web/src/fileFinder.ts");
    const rest = rankFiles(paths, "fpc");
    expect(rest[0]!.path).toBe("web/src/components/FilePreviewContent.tsx");
  });

  test("words in any order must all match, folders included", () => {
    const rows = rankFiles(paths, "workspace files");
    expect(rows.map((row) => row.path)).toEqual([
      "crates/roamgate-workspace/src/files.rs",
    ]);
  });

  test("highlights land on the whole path's characters", () => {
    const [row] = rankFiles(["web/src/fileFinder.ts"], "finder");
    expect(row!.positions.map((at) => row!.path[at]).join("")).toBe("Finder");
  });

  test("an open file wins a tie", () => {
    const rows = rankFiles(["a/notes.md", "b/notes.md"], "notes", [
      "b/notes.md",
    ]);
    expect(rows[0]!.path).toBe("b/notes.md");
  });

  test("no match, no row; the limit cuts", () => {
    expect(rankFiles(paths, "zzzq")).toEqual([]);
    expect(rankFiles(paths, "", [], 2)).toHaveLength(2);
  });

  test("splitPath", () => {
    expect(splitPath("a/b/c.ts")).toEqual({ name: "c.ts", directory: "a/b" });
    expect(splitPath("c.ts")).toEqual({ name: "c.ts", directory: "" });
  });
});

describe("finderKey", () => {
  test("moves, opens, closes", () => {
    expect(finderKey(key("ArrowDown"))).toEqual({ move: 1 });
    expect(finderKey(key("n", { ctrlKey: true }))).toEqual({ move: 1 });
    expect(finderKey(key("k", { ctrlKey: true }))).toEqual({ move: -1 });
    expect(finderKey(key("p", { ctrlKey: true }))).toEqual({ move: -1 });
    expect(finderKey(key("Enter"))).toEqual({ open: "here" });
    expect(finderKey(key("v", { ctrlKey: true }))).toEqual({
      open: "columns",
    });
    expect(finderKey(key("s", { ctrlKey: true }))).toEqual({ open: "rows" });
    expect(finderKey(key("Escape"))).toBe("close");
  });

  test("typing is not the finder's", () => {
    expect(finderKey(key("a"))).toBeNull();
    expect(finderKey(key("v"))).toBeNull();
    expect(finderKey(key("v", { metaKey: true }))).toBeNull();
  });
});

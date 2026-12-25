import { expect, test } from "bun:test";
import { getSingularPatch } from "@pierre/diffs";
import { diffCursorModel } from "./diffCursor";
import {
  diffRowPosition,
  REMOVED_NOT_KNOWN,
  reviewHistoryPlace,
  reviewLineOf,
  reviewLspNote,
  sameCommit,
  wordUnder,
} from "./reviewLsp";
import type { GitDiffEntry } from "./types";

const model = (patch: string) =>
  diffCursorModel([
    { key: "unstaged:a.rs", path: "a.rs", diff: getSingularPatch(patch) },
  ]);

const PATCH = [
  "diff --git a/a.rs b/a.rs",
  "--- a/a.rs",
  "+++ b/a.rs",
  "@@ -1,4 +1,4 @@",
  " fn main() {",
  "-    gone();",
  "+    helper();",
  "-    same();",
  " }",
  "+    same();",
  "",
].join("\n");

test("an added or unchanged line is its new line with its text; a removed one only where the new side has its text", () => {
  const rows = model(PATCH);
  const at = (text: string, kind: string) =>
    rows.rows.findIndex((row) => row.text === text && row.kind === kind);
  expect(diffRowPosition(rows, at("fn main() {", " "), 3)).toEqual({
    line: 0,
    character: 3,
    text: "fn main() {",
  });
  expect(diffRowPosition(rows, at("    helper();", "+"), 4)).toEqual({
    line: 1,
    character: 4,
    text: "    helper();",
  });
  // Facing another text: not there.
  expect(diffRowPosition(rows, at("    gone();", "-"), 4)).toBe(
    REMOVED_NOT_KNOWN,
  );
  expect(diffRowPosition(rows, 99, 0)).toBeNull();
});

test("a removed line whose text is at its place in the new side is asked there", () => {
  const rows = model(
    [
      "diff --git a/a.rs b/a.rs",
      "--- a/a.rs",
      "+++ b/a.rs",
      "@@ -1,3 +1,2 @@",
      "-x();",
      " x();",
      " y();",
      "",
    ].join("\n"),
  );
  expect(diffRowPosition(rows, 0, 1)).toEqual({
    line: 0,
    character: 1,
    text: "x();",
  });
});

test("the word under a column is on it, never the next one", () => {
  expect(wordUnder("    helper();", 6)).toEqual({
    start: 4,
    end: 10,
    word: "helper",
  });
  expect(wordUnder("    helper();", 2)).toBeNull();
  expect(wordUnder("a.b_c", 3)).toEqual({ start: 2, end: 5, word: "b_c" });
  expect(wordUnder("x", 4)).toBeNull();
});

test("commits are one when a sha begins the other", () => {
  expect(sameCommit("abcdef1234", "abcdef1")).toBe(true);
  expect(sameCommit("abcdef1", "abcdef2")).toBe(false);
  expect(sameCommit("abc", "abcdef1")).toBe(false);
});

test("the note says when the checkout is not the version shown", () => {
  const entry = (kind: GitDiffEntry["kind"]): GitDiffEntry => ({
    path: "a.rs",
    kind,
    status: "M",
  });
  const note = (
    kind: GitDiffEntry["kind"],
    more: Partial<Parameters<typeof reviewLspNote>[0]> = {},
  ) => reviewLspNote({ kind, path: "a.rs", entries: [], ...more });
  expect(note("unstaged")).toBeUndefined();
  expect(note("combined")).toBeUndefined();
  expect(note("staged", { entries: [entry("staged")] })).toBeUndefined();
  expect(
    note("staged", { entries: [entry("staged"), entry("unstaged")] }),
  ).toContain("unstaged changes");
  expect(
    note("branch", { shown: "a".repeat(40), head: "a".repeat(40) }),
  ).toBeUndefined();
  expect(note("branch", { shown: "a".repeat(40), head: "b".repeat(40) })).toBe(
    "the review shows aaaaaaaa; the checkout is at bbbbbbbb",
  );
  expect(note("branch")).toBe(
    "the review shows the branch's committed version",
  );
  expect(note("last-step")).toBe("the review shows the last step's version");
});

test("a line of the review goes through the jump list and back", () => {
  const line = { key: "unstaged:src/a.rs", side: "new" as const, line: 12 };
  expect(reviewLineOf(reviewHistoryPlace(line))).toEqual(line);
  expect(reviewLineOf({ path: "a.rs", fragment: "L3" })).toBeNull();
});

import { expect, test } from "bun:test";
import { canReactTo, reactionsByEntry } from "./chatReactions";

test("reactions are grouped by message, oldest first, each emoji once", () => {
  const byEntry = reactionsByEntry([
    { entry_id: "a1", emoji: "👍" },
    { entry_id: "u1", emoji: "❤️" },
    { entry_id: "a1", emoji: "🎉" },
    { entry_id: "a1", emoji: "👍" },
  ]);
  expect(byEntry.get("a1")).toEqual(["👍", "🎉"]);
  expect(byEntry.get("u1")).toEqual(["❤️"]);
  expect(reactionsByEntry(undefined).size).toBe(0);
});

test("only a message the transcript keeps takes a reaction", () => {
  expect(canReactTo({ id: "a1", kind: "message" })).toBe(true);
  expect(canReactTo({ id: "live:m:0", kind: "message" })).toBe(false);
  expect(canReactTo({ id: "q1", kind: "message", queued: true })).toBe(false);
  expect(canReactTo({ id: "t1", kind: "tool_call" })).toBe(false);
});

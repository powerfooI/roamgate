import { expect, test } from "bun:test";
import type { ReviewSnapshot } from "../../shared/review";
import {
  followedPin,
  livePins,
  pinHolds,
  pinTime,
  pinTimeValue,
  reviewPinKey,
  withLatest,
} from "./reviewPins";

function snap(id: string, workspaceId?: string): ReviewSnapshot {
  return {
    session: {
      id,
      connectionId: "desktop",
      workspaceId,
      root: "/r",
      title: id,
      target: { kind: "range", base: "main", head: "HEAD" },
      gitlab: false,
      summary: "",
      agent: {},
      createdAt: "2026-10-30",
      updatedAt: "2026-10-30",
    },
    threads: [],
  };
}

test("a pin holds only while its review is still of that workspace", () => {
  const here = reviewPinKey("desktop", "w1R");
  expect(pinHolds(here, snap("a", "w1R"))).toBe(true);
  // Opened again from another workspace, the review moved there.
  expect(pinHolds(here, snap("a", "w24"))).toBe(false);
  // One without a workspace stays where it was pinned.
  expect(pinHolds(here, snap("a"))).toBe(true);
  expect(pinHolds(reviewPinKey("laptop", "w1R"), snap("a", "w1R"))).toBe(false);
});

test("pins of reviews that moved are dropped, unknown ones kept", () => {
  const sessions = new Map([
    ["moved", snap("moved", "w24")],
    ["mine", snap("mine", "w2")],
  ]);
  const pins = {
    [reviewPinKey("desktop", "w1R")]: "moved",
    [reviewPinKey("desktop", "w2")]: "mine",
    [reviewPinKey("desktop", "w3")]: "not-loaded-yet",
  };
  expect(livePins(pins, sessions, new Set())).toEqual({
    [reviewPinKey("desktop", "w2")]: "mine",
    [reviewPinKey("desktop", "w3")]: "not-loaded-yet",
  });
  const live = { [reviewPinKey("desktop", "w2")]: "mine" };
  // Nothing to drop: the same object, so the state does not change.
  expect(livePins(live, sessions, new Set(["desktop"]))).toBe(live);
});

test("pins of reviews gone from a loaded connection are dropped", () => {
  const sessions = new Map([["mine", snap("mine", "w2")]]);
  const pins = {
    [reviewPinKey("desktop", "w2")]: "mine",
    [reviewPinKey("desktop", "w3")]: "removed",
    [reviewPinKey("laptop", "w1")]: "laptop-review",
  };
  // The desktop's list loaded without "removed"; the laptop's did not load.
  expect(livePins(pins, sessions, new Set(["desktop"]))).toEqual({
    [reviewPinKey("desktop", "w2")]: "mine",
    [reviewPinKey("laptop", "w1")]: "laptop-review",
  });
  expect(livePins(pins, sessions, new Set(["desktop", "laptop"]))).toEqual({
    [reviewPinKey("desktop", "w2")]: "mine",
  });
});

test("remembered workspaces keep the latest ones only", () => {
  let last: Record<string, string> = {};
  for (let i = 0; i < 60; i++) last = withLatest(last, `w${i}`, `s${i}`, 50);
  expect(Object.keys(last).length).toBe(50);
  expect(last.w9).toBeUndefined();
  expect(last.w10).toBe("s10");
  // Set again, a workspace becomes the latest.
  last = withLatest(last, "w10", "again", 50);
  last = withLatest(last, "new", "s", 50);
  expect(last.w10).toBe("again");
  expect(last.w11).toBeUndefined();
});

function at(
  id: string,
  workspaceId: string,
  updatedAt: string,
  target: ReviewSnapshot["session"]["target"] = {
    kind: "range",
    base: "origin/main",
    head: "HEAD",
  },
): ReviewSnapshot {
  const each = snap(id, workspaceId);
  return { ...each, session: { ...each.session, updatedAt, target } };
}

test("the pin follows the workspace's review active since (the gst case)", () => {
  const gst = reviewPinKey("desktop", "wM");
  const mr = at("f859400c", "wM", "2026-12-14T12:21:30.523Z", {
    kind: "mr",
    url: "https://gitlab.example/group/project/-/merge_requests/13215",
  });
  const branch = at("8d4d57e0", "wM", "2026-12-17T11:39:43.559Z");
  const sessions = new Map([
    [mr.session.id, mr],
    [branch.session.id, branch],
  ]);
  // A merge request pinned days ago, no pin time (a pin from before): the
  // branch review an agent answered on today shows.
  expect(followedPin(gst, "f859400c", undefined, sessions)).toBe("8d4d57e0");
  // Pinned by the user after that activity, the merge request stays.
  expect(
    followedPin(gst, "f859400c", "2026-12-17T12:00:00.000Z", sessions),
  ).toBe("f859400c");
  // Until the branch review is active again.
  const later = at("8d4d57e0", "wM", "2026-12-17T12:30:00.000Z");
  sessions.set("8d4d57e0", later);
  expect(
    followedPin(gst, "f859400c", "2026-12-17T12:00:00.000Z", sessions),
  ).toBe("8d4d57e0");
});

test("the pin follows only this workspace's code reviews", () => {
  const key = reviewPinKey("desktop", "w1");
  const pinned = at("pinned", "w1", "2026-12-10T00:00:00.000Z");
  const sessions = new Map([
    ["pinned", pinned],
    // Another workspace's, a chat's, a work item's, a rendered file's.
    ["other", at("other", "w2", "2026-12-17T00:00:00.000Z")],
    [
      "chat",
      at("chat", "w1", "2026-12-17T00:00:00.000Z", { kind: "chat", chat: "c" }),
    ],
    [
      "work",
      at("work", "w1", "2026-12-17T00:00:00.000Z", { kind: "work", item: "i" }),
    ],
  ]);
  expect(followedPin(key, "pinned", undefined, sessions)).toBe("pinned");
  // No pin, or one that no longer holds: nothing to follow.
  expect(followedPin(key, undefined, undefined, sessions)).toBeNull();
  expect(followedPin(key, "other", undefined, sessions)).toBeNull();
});

test("a pin's time is kept for that review only", () => {
  const key = reviewPinKey("desktop", "w1");
  const times = { [key]: pinTimeValue("a", "2026-12-17T10:00:00.000Z") };
  expect(pinTime(times, key, "a")).toBe("2026-12-17T10:00:00.000Z");
  expect(pinTime(times, key, "b")).toBeUndefined();
  expect(pinTime({}, key, "a")).toBeUndefined();
});

import { expect, test } from "bun:test";
import { type WorkItem, type WorkLink, workRelations } from "../../shared/work";
import {
  laneKeys,
  needArrows,
  needCandidates,
  nestedColumn,
  stepShares,
  workLanes,
} from "./workRelations";

const item = (
  id: string,
  state: WorkItem["state"],
  links: WorkLink[] = [],
): WorkItem => ({
  id,
  project: "gst2",
  title: `Item ${id}`,
  state,
  tags: [],
  links,
  createdAt: "2026-12-10T10:00:00.000Z",
  updatedAt: "2026-12-10T10:00:00.000Z",
  by: "agent",
});

const part = (id: string): WorkLink => ({ kind: "part", id });
const needs = (id: string): WorkLink => ({ kind: "item", id });

// "Demux" (doing) has four steps: one doing, one for you, one open, one
// done; "Audio" needs it; "Other" is on its own.
const items = [
  item("demux", "doing"),
  item("s-doing", "doing", [part("demux")]),
  item("s-you", "you", [part("demux")]),
  item("s-open", "open", [part("demux")]),
  item("s-done", "done", [part("demux")]),
  item("audio", "open", [needs("demux")]),
  item("other", "verify"),
];
const relations = workRelations(items);
const shown = new Map(items.map((each) => [each.id, each]));

test("a step in its feature's column folds into its card; elsewhere a dimmed copy, but For you", () => {
  const column = (state: WorkItem["state"]) =>
    nestedColumn(
      state,
      items.filter((each) => each.state === state),
      relations,
      shown,
    ).map((place) => `${place.item.id}${place.dimmed ? " (dimmed)" : ""}`);
  expect(column("doing")).toEqual(["demux"]);
  expect(column("you")).toEqual(["s-you"]);
  expect(column("open")).toEqual(["s-open (dimmed)", "audio"]);
  expect(column("done")).toEqual(["s-done (dimmed)"]);
  expect(column("verify")).toEqual(["other"]);
  // Its feature filtered out: the step is a card of its own.
  const alone = new Map(shown);
  alone.delete("demux");
  expect(
    nestedColumn("doing", [shown.get("s-doing")!], relations, alone),
  ).toEqual([{ item: shown.get("s-doing")!, dimmed: false }]);
});

test("By feature: a row per feature with its steps by state, Other last", () => {
  const lanes = workLanes(items, relations);
  expect(
    lanes.map((lane) => ({
      feature: lane.feature?.id ?? null,
      count: lane.count,
      you: lane.byState.you.map((each) => each.id),
      doing: lane.byState.doing.map((each) => each.id),
      done: lane.byState.done.map((each) => each.id),
      open: lane.byState.open.map((each) => each.id),
      verify: lane.byState.verify.map((each) => each.id),
    })),
  ).toEqual([
    {
      feature: "demux",
      count: 4,
      you: ["s-you"],
      doing: ["s-doing"],
      done: ["s-done"],
      open: ["s-open"],
      verify: [],
    },
    {
      feature: null,
      count: 2,
      you: [],
      doing: [],
      done: [],
      open: ["audio"],
      verify: ["other"],
    },
  ]);
  // The keys walk the features and steps of each state, lane after lane.
  expect(laneKeys(lanes)).toEqual([
    ["s-you"],
    ["demux", "s-doing"],
    ["other"],
    ["s-open", "audio"],
    ["s-done"],
  ]);
});

test("a done feature's row comes after the live ones", () => {
  const board = [
    item("old", "done"),
    item("old-step", "done", [part("old")]),
    item("new", "open"),
    item("new-step", "open", [part("new")]),
  ];
  expect(
    workLanes(board, workRelations(board)).map((lane) => lane.feature?.id),
  ).toEqual(["new", "old"]);
});

test("the Needs arrows go from the item needed to the one that needs it", () => {
  expect(needArrows(items, relations)).toEqual([
    { from: "demux", to: "audio", done: false },
  ]);
  // Not shown: no arrow.
  expect(
    needArrows(
      items.filter((each) => each.id !== "demux"),
      relations,
    ),
  ).toEqual([]);
});

test("Needs... offers the other items not needed yet, live first, by words", () => {
  const audio = shown.get("audio")!;
  expect(needCandidates(items, audio, "").map((each) => each.id)).toEqual([
    "s-doing",
    "s-you",
    "s-open",
    "other",
    "s-done",
  ]);
  expect(
    needCandidates(items, audio, "item s-y").map((each) => each.id),
  ).toEqual(["s-you"]);
  expect(needCandidates(items, audio, "oth").map((each) => each.id)).toEqual([
    "other",
  ]);
});

test("the progress bar: the steps' share of each state, done first", () => {
  expect(stepShares(items.slice(1, 5))).toEqual([
    { state: "done", count: 1 },
    { state: "doing", count: 1 },
    { state: "you", count: 1 },
    { state: "open", count: 1 },
  ]);
});

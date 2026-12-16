import {
  compareWorkOrder,
  WORK_STATES,
  workRelations,
  type WorkBoard,
  type WorkItem,
  type WorkRelations,
  type WorkState,
} from "../../shared/work";
import { roamgateLocalStorage } from "./browserStorage";

/**
 * The board's relations between items as the page draws them: a feature's
 * steps (`part` links) folded in its card or in its swimlane, and what an
 * item needs (`item` links) on its card and as arrows.
 */

export type WorkRelationMap = Record<string, WorkRelations>;

const NO_RELATIONS: WorkRelations = {};

/** The board's relations: the server's, else worked out here. */
export function boardRelations(board: WorkBoard | null): WorkRelationMap {
  if (board?.relations) return board.relations;
  // A board not read yet, or a page's stand-in without items.
  return Array.isArray(board?.items) ? workRelations(board.items) : {};
}

export function relationsOf(map: WorkRelationMap, id: string): WorkRelations {
  return map[id] ?? NO_RELATIONS;
}

/** A card as a column draws it: dimmed when it is a copy of a step. */
export type WorkCardPlace = { item: WorkItem; dimmed: boolean };

/**
 * A column of the Nested view: a step whose feature (one of them) is in
 * the same column shows only folded in that feature's card; a step whose
 * features are all elsewhere shows here too, dimmed, but in For you (the
 * user's to-do list), where it keeps full strength. `shown` is every item
 * the board draws (its filter's), by id.
 */
export function nestedColumn(
  state: WorkState,
  items: readonly WorkItem[],
  relations: WorkRelationMap,
  shown: ReadonlyMap<string, WorkItem>,
): WorkCardPlace[] {
  return items.flatMap((item) => {
    const features = (relations[item.id]?.partOf ?? [])
      .map((id) => shown.get(id))
      .filter((each): each is WorkItem => !!each);
    if (!features.length) return [{ item, dimmed: false }];
    if (features.some((feature) => feature.state === state)) return [];
    return [{ item, dimmed: state !== "you" }];
  });
}

/** A swimlane of By feature: a feature and its steps by state. */
export type WorkLane = {
  /** null: the last row, "Other": items neither features nor steps. */
  feature: WorkItem | null;
  byState: Record<WorkState, WorkItem[]>;
  count: number;
};

function emptyStates(): Record<WorkState, WorkItem[]> {
  return { you: [], doing: [], verify: [], open: [], done: [] };
}

/**
 * The By feature view: a row per feature shown (an item with steps among
 * those shown), live features first, each with its steps across the
 * states in the feature's order; then "Other", the items shown that are
 * neither a feature nor a step of one, in the columns' order. A step of
 * two features is in both rows.
 */
export function workLanes(
  items: readonly WorkItem[],
  relations: WorkRelationMap,
): WorkLane[] {
  const shown = new Map(items.map((item) => [item.id, item]));
  const features = items.filter((item) =>
    relations[item.id]?.steps?.some((id) => shown.has(id)),
  );
  const ordered = [
    ...features.filter((feature) => feature.state !== "done"),
    ...features.filter((feature) => feature.state === "done"),
  ];
  const placed = new Set<string>(ordered.map((feature) => feature.id));
  const lanes: WorkLane[] = ordered.map((feature) => {
    const byState = emptyStates();
    let count = 0;
    for (const id of relations[feature.id]?.steps ?? []) {
      const step = shown.get(id);
      if (!step) continue;
      byState[step.state].push(step);
      placed.add(id);
      count++;
    }
    return { feature, byState, count };
  });
  const other = emptyStates();
  let count = 0;
  for (const item of items) {
    if (placed.has(item.id)) continue;
    other[item.state].push(item);
    count++;
  }
  // Other's live states in the user's order, as the columns.
  for (const state of WORK_STATES)
    if (state !== "done") other[state].sort(compareWorkOrder);
  if (count) lanes.push({ feature: null, byState: other, count });
  return lanes;
}

/** The keys' columns of the By feature view: lane after lane, per state. */
export function laneKeys(lanes: readonly WorkLane[]): string[][] {
  return WORK_STATES.map((state) => {
    const seen = new Set<string>();
    for (const lane of lanes) {
      if (lane.feature && lane.feature.state === state)
        seen.add(lane.feature.id);
      for (const item of lane.byState[state]) seen.add(item.id);
    }
    return [...seen];
  });
}

/** A Needs arrow: from the item needed to the one that needs it. */
export type WorkNeedArrow = { from: string; to: string; done: boolean };

/** The Needs arrows between the items shown. */
export function needArrows(
  items: readonly WorkItem[],
  relations: WorkRelationMap,
): WorkNeedArrow[] {
  const shown = new Map(items.map((item) => [item.id, item]));
  return items.flatMap((item) =>
    (relations[item.id]?.needs ?? []).flatMap((id) => {
      const needed = shown.get(id);
      return needed
        ? [{ from: id, to: item.id, done: needed.state === "done" }]
        : [];
    }),
  );
}

/** The steps' share of each state, for a feature's progress bar. */
export function stepShares(
  steps: readonly WorkItem[],
): { state: WorkState; count: number }[] {
  const order: WorkState[] = ["done", "verify", "doing", "you", "open"];
  return order
    .map((state) => ({
      state,
      count: steps.filter((step) => step.state === state).length,
    }))
    .filter((share) => share.count > 0);
}

/**
 * The items a "Needs..." picker offers: the board's others, not the item
 * itself nor those it needs already, matching the words (title or id),
 * live ones first.
 */
export function needCandidates(
  items: readonly WorkItem[],
  item: WorkItem,
  words: string,
  limit = 8,
): WorkItem[] {
  const taken = new Set(
    item.links.flatMap((link) => (link.kind === "item" ? [link.id] : [])),
  );
  const query = words.trim().toLowerCase();
  const found = items.filter(
    (each) =>
      each.id !== item.id &&
      !taken.has(each.id) &&
      (!query ||
        each.title.toLowerCase().includes(query) ||
        each.id.startsWith(query)),
  );
  return [
    ...found.filter((each) => each.state !== "done"),
    ...found.filter((each) => each.state === "done"),
  ].slice(0, limit);
}

export type WorkBoardLayout = "nested" | "lanes";

const LAYOUT_KEY = "workBoardLayout";
const LINKS_KEY = "workBoardShowLinks";

export function storedWorkLayout(): WorkBoardLayout {
  try {
    return roamgateLocalStorage.getItem(LAYOUT_KEY) === "lanes"
      ? "lanes"
      : "nested";
  } catch {
    return "nested";
  }
}

export function keepWorkLayout(layout: WorkBoardLayout) {
  try {
    roamgateLocalStorage.setItem(LAYOUT_KEY, layout);
  } catch {
    // Not kept: the page's storage is off.
  }
}

export function storedShowLinks(): boolean {
  try {
    return roamgateLocalStorage.getItem(LINKS_KEY) === "1";
  } catch {
    return false;
  }
}

export function keepShowLinks(on: boolean) {
  try {
    if (on) roamgateLocalStorage.setItem(LINKS_KEY, "1");
    else roamgateLocalStorage.removeItem(LINKS_KEY);
  } catch {
    // Not kept.
  }
}

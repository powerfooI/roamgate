import { connectionStorageKey } from "./connectionStorage";
import { type ResourceScope, resourceOwnerKey } from "./workspaceResource";

/**
 * The Files view split in two: the file shown (the primary side, with its
 * tabs) and a second side beside it (columns) or under it (rows), with its
 * own file, place and selection. Kept per checkout or workspace, like the
 * file tabs, so a reload shows it again.
 */
export type FileSplitOrientation = "columns" | "rows";
export type FileSplitSide = "primary" | "secondary";

export type FileSplitState = {
  open: boolean;
  orientation: FileSplitOrientation;
  /** The second side's file; null: the primary side's file. */
  path: string | null;
  fragment?: string;
  line?: number;
  /** The primary side's share of the room, 0.2 to 0.8. */
  ratio: number;
  /** The side the keys and `:` work on. */
  focus: FileSplitSide;
};

export const FILE_SPLIT_PREFIX = "roamgate.fileSplit.v1:";
export const DEFAULT_FILE_SPLIT_RATIO = 0.5;
export const FILE_SPLIT_MIN_RATIO = 0.2;
export const FILE_SPLIT_MAX_RATIO = 0.8;

export const CLOSED_FILE_SPLIT: FileSplitState = {
  open: false,
  orientation: "columns",
  path: null,
  ratio: DEFAULT_FILE_SPLIT_RATIO,
  focus: "primary",
};

export function clampFileSplitRatio(ratio: number): number {
  if (!Number.isFinite(ratio)) return DEFAULT_FILE_SPLIT_RATIO;
  return Math.min(FILE_SPLIT_MAX_RATIO, Math.max(FILE_SPLIT_MIN_RATIO, ratio));
}

export function fileSplitStorageKey(scope: ResourceScope): string {
  return connectionStorageKey(
    scope.connectionId,
    `${FILE_SPLIT_PREFIX}${resourceOwnerKey(scope)}`,
  );
}

/** The stored split, or a closed one when none (or a broken one) is. */
export function parseFileSplit(raw: string | null): FileSplitState {
  if (!raw) return CLOSED_FILE_SPLIT;
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return CLOSED_FILE_SPLIT;
  }
  if (!value || typeof value !== "object") return CLOSED_FILE_SPLIT;
  const input = value as Partial<Record<keyof FileSplitState, unknown>>;
  return {
    open: input.open === true,
    orientation: input.orientation === "rows" ? "rows" : "columns",
    path: typeof input.path === "string" && input.path ? input.path : null,
    ...(typeof input.fragment === "string" && input.fragment
      ? { fragment: input.fragment }
      : {}),
    ...(typeof input.line === "number" &&
    Number.isInteger(input.line) &&
    input.line > 0
      ? { line: input.line }
      : {}),
    ratio:
      typeof input.ratio === "number"
        ? clampFileSplitRatio(input.ratio)
        : DEFAULT_FILE_SPLIT_RATIO,
    focus: input.focus === "secondary" ? "secondary" : "primary",
  };
}

export function readFileSplit(
  storage: Pick<Storage, "getItem">,
  scope: ResourceScope,
): FileSplitState {
  try {
    return parseFileSplit(storage.getItem(fileSplitStorageKey(scope)));
  } catch {
    return CLOSED_FILE_SPLIT;
  }
}

export function writeFileSplit(
  storage: Pick<Storage, "setItem" | "removeItem">,
  scope: ResourceScope,
  state: FileSplitState,
) {
  try {
    const key = fileSplitStorageKey(scope);
    // A closed split at its defaults is nothing to keep.
    if (
      !state.open &&
      state.ratio === DEFAULT_FILE_SPLIT_RATIO &&
      state.orientation === "columns"
    )
      storage.removeItem(key);
    else storage.setItem(key, JSON.stringify(state));
  } catch {
    // Without storage the split lasts for this page.
  }
}

/** The split opened on `path` (none: the same file), `orientation` kept. */
export function openFileSplit(
  state: FileSplitState,
  target: {
    path?: string | null;
    fragment?: string;
    line?: number;
    orientation?: FileSplitOrientation;
    focus?: FileSplitSide;
  } = {},
): FileSplitState {
  const path = target.path === undefined ? state.path : target.path;
  const samePlace = target.path === undefined;
  return {
    open: true,
    orientation: target.orientation ?? state.orientation,
    path,
    ...(samePlace
      ? {
          ...(state.fragment ? { fragment: state.fragment } : {}),
          ...(state.line ? { line: state.line } : {}),
        }
      : {
          ...(target.fragment ? { fragment: target.fragment } : {}),
          ...(target.line ? { line: target.line } : {}),
        }),
    ratio: state.ratio,
    focus: target.focus ?? state.focus,
  };
}

/** Back to one side: the place on the second side forgotten. */
export function closeFileSplit(state: FileSplitState): FileSplitState {
  return {
    open: false,
    orientation: state.orientation,
    path: null,
    ratio: state.ratio,
    focus: "primary",
  };
}

export function otherFileSplitSide(side: FileSplitSide): FileSplitSide {
  return side === "primary" ? "secondary" : "primary";
}

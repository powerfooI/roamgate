import {
  compareSearchMatches,
  matchSearch,
  searchTokens,
  type SearchMatch,
} from "./fuzzyMatch";

/*
 * The Files viewer's fuzzy finder (`<leader>e`, `:findfile`) and its open
 * files' switcher (`<leader>b`, `:buffers`): which paths it lists for what
 * is typed, best first. fzf's matching (fuzzyMatch.ts), the file's name
 * weighing above its folders; the open and recent files first when the
 * query is empty, and ahead of equal matches. Pure: testable without a DOM.
 */

/** How many rows the finder draws: past that, a longer query narrows. */
export const FINDER_ROW_LIMIT = 200;

export type FinderRow = {
  path: string;
  /** The last segment of the path. */
  name: string;
  /** The folders before it, "" at the root. */
  directory: string;
  /** The matched characters of the path, for SearchHighlight. */
  positions: number[];
  /** Open in a tab, or opened lately. */
  open: boolean;
};

export function splitPath(path: string): { name: string; directory: string } {
  const slash = path.lastIndexOf("/");
  return slash < 0
    ? { name: path, directory: "" }
    : { name: path.slice(slash + 1), directory: path.slice(0, slash) };
}

/**
 * The finder's rows for `query` among `paths`. `first`: the open and recent
 * files, most recent first; they lead an empty query's list and win ties.
 */
export function rankFiles(
  paths: readonly string[],
  query: string,
  first: readonly string[] = [],
  limit = FINDER_ROW_LIMIT,
): FinderRow[] {
  const rank = new Map<string, number>();
  first.forEach((path, index) => {
    if (!rank.has(path)) rank.set(path, index);
  });
  const all = [...new Set([...first, ...paths])];
  const row = (path: string, positions: number[] = []): FinderRow => ({
    path,
    ...splitPath(path),
    positions,
    open: rank.has(path),
  });
  const tokens = searchTokens(query);
  if (!tokens.length) {
    const known = all.filter((path) => rank.has(path));
    const rest = all
      .filter((path) => !rank.has(path))
      .sort((left, right) => left.localeCompare(right));
    return [...known, ...rest].slice(0, limit).map((path) => row(path));
  }
  const matched: { path: string; match: SearchMatch; order: number }[] = [];
  for (const path of all) {
    const { name } = splitPath(path);
    // The name first: a word that matches it weighs more than in a folder.
    const match = matchSearch(tokens, [name, path]);
    if (match)
      matched.push({
        path,
        match,
        order: rank.get(path) ?? Number.MAX_SAFE_INTEGER,
      });
  }
  matched.sort(
    (left, right) =>
      compareSearchMatches(left.match, right.match) ||
      left.order - right.order ||
      left.path.length - right.path.length ||
      left.path.localeCompare(right.path),
  );
  return matched.slice(0, limit).map(({ path, match }) => {
    const { directory } = splitPath(path);
    const offset = directory ? directory.length + 1 : 0;
    // The name's highlights are on the name: move them to the whole path.
    const positions = [
      ...(match.highlights[0] ?? []).map((at) => at + offset),
      ...(match.highlights[1] ?? []),
    ];
    return row(
      path,
      [...new Set(positions)].sort((a, b) => a - b),
    );
  });
}

/** Where Enter, Ctrl+V and Ctrl+S open the row: here, beside, under. */
export type FinderOpen = "here" | "columns" | "rows";

type FinderKey = Pick<
  KeyboardEvent,
  "key" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey"
>;

/**
 * What a key does in the finder's box: move the selection, open the row
 * (here, beside, under), close, or nothing of the finder's (typing).
 */
export function finderKey(
  event: FinderKey,
):
  | { move: number }
  | { move: "first" | "last" }
  | { open: FinderOpen }
  | "close"
  | null {
  const ctrl = event.ctrlKey && !event.metaKey && !event.altKey;
  if (event.key === "Escape") return "close";
  if (event.key === "Enter" && !event.ctrlKey && !event.metaKey)
    return { open: "here" };
  if (event.key === "ArrowDown") return { move: 1 };
  if (event.key === "ArrowUp") return { move: -1 };
  if (event.key === "PageDown") return { move: 10 };
  if (event.key === "PageUp") return { move: -10 };
  if (!ctrl) return null;
  switch (event.key.toLowerCase()) {
    case "n":
    case "j":
      return { move: 1 };
    case "p":
    case "k":
      return { move: -1 };
    case "v":
      return { open: "columns" };
    case "s":
    case "x":
      return { open: "rows" };
    case "c":
    case "[":
      return "close";
    default:
      return null;
  }
}

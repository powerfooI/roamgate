import type { DiffCursorModel } from "./diffCursor";
import type { LspPosition } from "./lsp";
import type { PreviewPlace } from "./previewHistory";
import type { GitDiffEntry } from "./types";

/*
 * The review's language server, as data: where a line of the diff is in
 * the file the server reads (the new side's line, with its text for the
 * server to check), and what the review says when the checkout it asks in
 * holds another version than the one shown. Pure: no DOM, no React.
 */

/** Why a removed line is not asked about. */
export const REMOVED_NOT_KNOWN =
  "This removed line is not in the checkout's file at its place: nothing to ask the language server";

/**
 * The server's position for a row of the diff at a column: an added or
 * unchanged line is its new line, with its text (the server answers only
 * where its file has that text there); a removed line is the new line at
 * its place, when the diff's new side has its text there (or does not
 * show that line); else why there is none.
 */
export function diffRowPosition(
  model: DiffCursorModel,
  index: number,
  column: number,
): LspPosition | string | null {
  const row = model.rows[index];
  if (!row) return null;
  const character = Math.max(0, column);
  if (row.new !== null) return { line: row.new - 1, character, text: row.text };
  // The line facing it side by side, else the first new line after it.
  const pair = model.splitLines.find((line) => line.left === index);
  let place =
    pair && pair.right !== null ? (model.rows[pair.right]?.new ?? null) : null;
  for (
    let next = index + 1;
    place === null && next < model.rows.length;
    next++
  ) {
    const after = model.rows[next]!;
    if (after.key !== row.key) break;
    place = after.new;
  }
  if (place === null) return REMOVED_NOT_KNOWN;
  const shown = model.newLinesByPath.get(row.path)?.get(place);
  if (shown !== undefined && shown !== row.text) return REMOVED_NOT_KNOWN;
  return { line: place - 1, character, text: row.text };
}

/** The word at a column of a line (on it, not before it), or null. */
export function wordUnder(
  text: string,
  column: number,
): { start: number; end: number; word: string } | null {
  const pattern = /[\p{L}\p{N}_$]+/gu;
  for (let match = pattern.exec(text); match; match = pattern.exec(text)) {
    const start = match.index;
    const end = start + match[0].length;
    if (column < start) return null;
    if (column < end) return { start, end, word: match[0] };
  }
  return null;
}

/** Two commits are one when one sha begins the other (7 at least). */
export function sameCommit(a: string, b: string): boolean {
  if (a.length < 7 || b.length < 7) return a === b;
  return a.startsWith(b) || b.startsWith(a);
}

/**
 * What the review says beside the server's answers when the checkout it
 * asks in is not the version it shows (`definitions from the working
 * tree`, its details); undefined when it is:
 * - the working changes (unstaged, untracked, combined) are the working
 *   tree's: none;
 * - the staged version: only when the file has unstaged changes too;
 * - a commit, a branch or a merge request (its head `shown`): none when
 *   the checkout is at that commit (`head`, the server's), else said;
 * - the agent's last step: its version, said.
 */
export function reviewLspNote({
  kind,
  path,
  entries,
  shown,
  head,
}: {
  kind: GitDiffEntry["kind"];
  path: string;
  entries: readonly GitDiffEntry[];
  /** The commit the diff's new side is, when known. */
  shown?: string | null;
  /** The checkout's HEAD, as the server read it. */
  head?: string;
}): string | undefined {
  switch (kind) {
    case "staged": {
      const unstaged = entries.some(
        (entry) =>
          entry.path === path &&
          (entry.kind === "unstaged" ||
            !!entry.parts?.some((part) => part.kind === "unstaged")),
      );
      return unstaged
        ? "the review shows the staged version; the working tree's file has unstaged changes"
        : undefined;
    }
    case "branch": {
      if (shown && head && sameCommit(shown, head)) return undefined;
      if (shown && head)
        return `the review shows ${shown.slice(0, 8)}; the checkout is at ${head.slice(0, 8)}`;
      return "the review shows the branch's committed version";
    }
    case "last-step":
      return "the review shows the last step's version";
    default:
      return undefined;
  }
}

/** A line of the review: its file's section, side and line number. */
export type ReviewLine = { key: string; side: "old" | "new"; line: number };

/** A line of the review as its jump list (previewHistory) keeps it. */
export function reviewHistoryPlace(
  at: ReviewLine,
): Omit<PreviewPlace, "scroll"> {
  return { path: `${at.side}\n${at.key}`, fragment: `L${at.line}` };
}

/** The review's line a place of its jump list is. */
export function reviewLineOf(
  place: Pick<PreviewPlace, "path" | "fragment">,
): ReviewLine | null {
  const cut = place.path.indexOf("\n");
  const side = place.path.slice(0, cut);
  const line = Number(/^L(\d+)$/.exec(place.fragment ?? "")?.[1] ?? 0);
  if (cut < 0 || (side !== "old" && side !== "new") || !line) return null;
  return { key: place.path.slice(cut + 1), side, line };
}

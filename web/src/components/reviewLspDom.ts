/*
 * Where the pointer is in the review's diff, as the language server needs
 * it: the file's section, the line Pierre draws (its number and side) and
 * the column in its text. Pierre draws each file in a shadow root: a code
 * line is an element with `data-line` (its number on its side) and
 * `data-line-type`, inside a `data-deletions` or `data-additions` column
 * side by side (one column, unified: a removed line is a change-deletion).
 */

/** A code line of the diff under the pointer. */
export type DiffPoint = {
  /** The file's section (`data-diff-entry-key`). */
  key: string;
  /** Its number on its side, as Pierre draws it. */
  line: number;
  side: "deletions" | "additions";
  /** The line's element (its text is the line's). */
  cell: HTMLElement;
};

/** The code line an event happened on, from its composed path. */
export function diffPointOf(event: Event): DiffPoint | null {
  const path = event.composedPath();
  let cell: HTMLElement | null = null;
  let deletions = false;
  let key: string | null = null;
  for (const target of path) {
    if (!(target instanceof HTMLElement)) continue;
    if (!cell && target.hasAttribute("data-line")) {
      // The gutter's numbers are not lines (data-column-number).
      if (target.hasAttribute("data-column-number")) return null;
      cell = target;
      continue;
    }
    if (cell && target.hasAttribute("data-deletions")) deletions = true;
    const entry = target.getAttribute("data-diff-entry-key");
    if (entry !== null) {
      key = entry;
      break;
    }
  }
  if (!cell || key === null) return null;
  const line = Number(cell.getAttribute("data-line"));
  if (!Number.isInteger(line) || line < 1) return null;
  const type = cell.getAttribute("data-line-type") ?? "";
  const side =
    type === "change-deletion" || (deletions && type !== "change-addition")
      ? "deletions"
      : "additions";
  return { key, line, side, cell };
}

/** The text nodes of an element, in order. */
function textNodes(element: Node): Text[] {
  const nodes: Text[] = [];
  const walk = (node: Node) => {
    for (const child of node.childNodes) {
      if (child.nodeType === 3) nodes.push(child as Text);
      else walk(child);
    }
  };
  walk(element);
  return nodes;
}

/** The offset in `cell`'s text of a point in one of its text nodes. */
function offsetIn(cell: HTMLElement, node: Node, offset: number): number {
  let before = 0;
  for (const text of textNodes(cell)) {
    if (text === node) return before + offset;
    before += text.data.length;
  }
  return -1;
}

type CaretPosition = { offsetNode: Node; offset: number };
type CaretDocument = Document & {
  caretPositionFromPoint?: (
    x: number,
    y: number,
    options?: { shadowRoots?: ShadowRoot[] },
  ) => CaretPosition | null;
  caretRangeFromPoint?: (x: number, y: number) => Range | null;
};

/** A rectangle holds a point. */
const holds = (rect: DOMRect, x: number, y: number) =>
  x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom;

/**
 * The column (UTF-16, as the line's text counts) the point is over in a
 * code line, or null off its text: the browser's caret at the point, else
 * measured character by character.
 */
export function columnAtPoint(
  cell: HTMLElement,
  x: number,
  y: number,
): number | null {
  const doc = cell.ownerDocument as CaretDocument;
  const root = cell.getRootNode();
  const shadowRoots = root instanceof ShadowRoot ? [root] : [];
  try {
    const caret = doc.caretPositionFromPoint?.(x, y, { shadowRoots });
    if (caret && cell.contains(caret.offsetNode)) {
      const at = offsetIn(cell, caret.offsetNode, caret.offset);
      if (at >= 0) return measuredOver(cell, at, x, y);
    }
    const range = doc.caretRangeFromPoint?.(x, y);
    if (range && cell.contains(range.startContainer)) {
      const at = offsetIn(cell, range.startContainer, range.startOffset);
      if (at >= 0) return measuredOver(cell, at, x, y);
    }
  } catch {
    // An engine without them: measured below.
  }
  return measured(cell, x, y);
}

/**
 * The caret is between characters: the character the point is over is
 * the one before it when the point is in its left half.
 */
function measuredOver(
  cell: HTMLElement,
  caret: number,
  x: number,
  y: number,
): number {
  const before = caret > 0 ? charRect(cell, caret - 1) : null;
  return before && holds(before, x, y) ? caret - 1 : caret;
}

/** The rectangle of the character at an offset of the cell's text. */
function charRect(cell: HTMLElement, at: number): DOMRect | null {
  let before = 0;
  for (const text of textNodes(cell)) {
    if (at < before + text.data.length) {
      const range = cell.ownerDocument.createRange();
      range.setStart(text, at - before);
      range.setEnd(text, at - before + 1);
      return range.getBoundingClientRect();
    }
    before += text.data.length;
  }
  return null;
}

function measured(cell: HTMLElement, x: number, y: number): number | null {
  const length = textNodes(cell).reduce(
    (sum, text) => sum + text.data.length,
    0,
  );
  for (let at = 0; at < length; at++) {
    const rect = charRect(cell, at);
    if (rect && holds(rect, x, y)) return at;
  }
  return null;
}

/** The rectangle of a span of a code line's text (a word). */
export function spanRect(
  cell: HTMLElement,
  start: number,
  end: number,
): DOMRect | null {
  const first = charRect(cell, start);
  const last = end > start ? charRect(cell, end - 1) : first;
  if (!first || !last) return null;
  const left = Math.min(first.left, last.left);
  const top = Math.min(first.top, last.top);
  return new DOMRect(
    left,
    top,
    Math.max(first.right, last.right) - left,
    Math.max(first.bottom, last.bottom) - top,
  );
}

/** The elements of a file's section, its shadow roots' too. */
function deepAll(root: ParentNode, selector: string): HTMLElement[] {
  const found = [...root.querySelectorAll<HTMLElement>(selector)];
  for (const element of root.querySelectorAll<HTMLElement>("*"))
    if (element.shadowRoot)
      found.push(...deepAll(element.shadowRoot, selector));
  return found;
}

/** The cursor's line drawn in a file's section (Pierre's active line). */
export function cursorLineCell(
  section: ParentNode | null,
  key: string,
): HTMLElement | null {
  if (!section) return null;
  const file = section.querySelector(
    `[data-diff-entry-key="${CSS.escape(key)}"]`,
  );
  if (!file) return null;
  return deepAll(file, "[data-line][data-editor-active-line]")[0] ?? null;
}

/**
 * The place a continuous diff keeps while what is above it changes (a
 * file's lines arriving, a thread opening, Pierre measuring its rows):
 * the file at the top of the screen, and where the screen was on it.
 *
 * The scroll position moves only by the reader's input. The place is
 * taken again on every scroll event, whoever scrolled (the reader's
 * wheel, a key, Pierre keeping its own line in place); content that
 * moves the file afterwards is compensated, nothing else. No clock
 * decides whether a scroll was the reader's: a slow frame between a
 * wheel and its scroll never turns the reader's scroll into one to undo.
 */
export type DiffScrollAnchor = {
  /** The file's entry key. */
  key: string;
  /**
   * The first of the file's drawn lines or threads starting on the
   * screen (a Pierre line index, a thread's id), when one is: content
   * grows inside a file too (a thread opening above it). Neither: the
   * file's top.
   */
  line?: string;
  thread?: string;
  /** Its top in the scroller's content when the place was taken. */
  top: number;
  /** The scroller's scrollTop then. */
  scrollTop: number;
};

export type DiffScrollAnchorKeeper = {
  /** The place kept, or null (above the first file, nothing kept). */
  readonly anchor: DiffScrollAnchor | null;
  /** The place, as the screen shows it now (a scroll event). */
  take(anchor: DiffScrollAnchor | null): void;
  /**
   * The reader (or a key, a jump) is about to scroll: a move of the
   * scroller seen before its scroll event is theirs, kept.
   */
  intend(): void;
  /**
   * How far to scroll (added to scrollTop) to keep the place, the file
   * now at `top` and the scroller at `scrollTop`; the place is taken
   * again as it will be. 0 when nothing moved it.
   */
  adjust(top: number, scrollTop: number): number;
};

export function diffScrollAnchorKeeper(): DiffScrollAnchorKeeper {
  let anchor: DiffScrollAnchor | null = null;
  let intended = false;
  return {
    get anchor() {
      return anchor;
    },
    take(next) {
      anchor = next;
      intended = false;
    },
    intend() {
      intended = true;
    },
    adjust(top, scrollTop) {
      if (!anchor) return 0;
      // Where the file moved in the content: what to compensate.
      const shift = top - anchor.top;
      // A move of the scroller since the place was taken (its scroll
      // event not come yet): as far as it went the content's way, it
      // already kept the place (Pierre keeping its line where it was),
      // not done twice; past that, or the other way, it is someone's
      // scroll (the reader's, a key's), never undone.
      const moved = scrollTop - anchor.scrollTop;
      const done =
        intended || Math.sign(moved) !== Math.sign(shift)
          ? 0
          : Math.sign(shift) * Math.min(Math.abs(moved), Math.abs(shift));
      const adjustment = shift - done;
      const next = Math.abs(adjustment) > 0.5 ? adjustment : 0;
      anchor = { ...anchor, top, scrollTop: scrollTop + next };
      intended = false;
      return next;
    },
  };
}

/** Where an element's top is in a scroller's content. */
function contentTop(scroller: HTMLElement, element: Element): number {
  return (
    element.getBoundingClientRect().top -
    scroller.getBoundingClientRect().top +
    scroller.scrollTop
  );
}

function fileOf(scroller: HTMLElement, key: string): HTMLElement | undefined {
  return Array.from(
    scroller.querySelectorAll<HTMLElement>("[data-diff-entry-key]"),
  ).find((article) => article.dataset.diffEntryKey === key);
}

function linesOf(article: HTMLElement, line?: string): HTMLElement[] {
  const root = article.querySelector("diffs-container")?.shadowRoot;
  if (!root) return [];
  return Array.from(
    root.querySelectorAll<HTMLElement>(
      line === undefined
        ? "[data-line][data-line-index]"
        : `[data-line][data-line-index="${CSS.escape(line)}"]`,
    ),
  );
}

function threadsOf(article: HTMLElement, thread?: string): HTMLElement[] {
  return Array.from(
    article.querySelectorAll<HTMLElement>(
      thread === undefined
        ? ".chat-thread[data-thread-id]"
        : `.chat-thread[data-thread-id="${CSS.escape(thread)}"]`,
    ),
  );
}

/**
 * The place a file holds on the screen now: its first line or thread
 * starting at or below the screen's top, else its own top.
 */
export function diffScrollAnchorAt(
  scroller: HTMLElement,
  article: HTMLElement,
): DiffScrollAnchor {
  const key = article.dataset.diffEntryKey ?? "";
  const screenTop = scroller.getBoundingClientRect().top;
  let best: { element: HTMLElement; top: number } | null = null;
  for (const element of [...linesOf(article), ...threadsOf(article)]) {
    const bounds = element.getBoundingClientRect();
    if (!bounds.height || bounds.top < screenTop) continue;
    if (!best || bounds.top < best.top) best = { element, top: bounds.top };
  }
  const scrollTop = scroller.scrollTop;
  if (!best) return { key, top: contentTop(scroller, article), scrollTop };
  const { lineIndex, threadId } = best.element.dataset;
  return {
    key,
    ...(threadId !== undefined && best.element.matches(".chat-thread")
      ? { thread: threadId }
      : { line: lineIndex! }),
    top: contentTop(scroller, best.element),
    scrollTop,
  };
}

/**
 * Where a kept place is in the scroller's content now; null when it is
 * not drawn (its file gone, its line not drawn any more).
 */
export function diffScrollAnchorTop(
  scroller: HTMLElement,
  anchor: DiffScrollAnchor,
): number | null {
  const article = fileOf(scroller, anchor.key);
  if (!article) return null;
  const [element] =
    anchor.thread !== undefined
      ? threadsOf(article, anchor.thread)
      : anchor.line !== undefined
        ? linesOf(article, anchor.line)
        : [article];
  return element ? contentTop(scroller, element) : null;
}

/** A file's top kept at the screen's top. */
export function diffScrollFileTop(
  scroller: HTMLElement,
  key: string,
): DiffScrollAnchor | null {
  const article = fileOf(scroller, key);
  if (!article) return null;
  const top = contentTop(scroller, article);
  return { key, top, scrollTop: top };
}

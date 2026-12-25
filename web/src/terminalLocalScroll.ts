/*
 * Local terminal scrolling. Endpoint frames are the pane's viewport, drawn by
 * Herdr; moving through the history is a `terminal.scroll` round trip. The
 * tail of the history (Herdr's `pane.read`, up to 1,000 rows) is read once,
 * without moving anybody's view, and kept here: a wheel inside it repaints
 * those rows at once, while the same scroll still goes to the server so its
 * view catches up. Frames for other positions are held back until the
 * server's view reaches the local one, so the screen never jumps back.
 */

export interface LocalScrollHistory {
  /** First history row the viewport shows (0 is the oldest kept). */
  top: number;
  /** History rows, the screen's included. */
  total: number;
  cols: number;
  rows: number;
}

export interface LocalScrollDeps {
  /** The tail of the history, coloured: rows separated by newlines. */
  fetch: () => Promise<string | null>;
  /** Draws a full-screen repaint into the terminal. */
  paint: (ansi: string) => void;
  /** The rows the terminal shows now, as plain text. */
  visibleText: () => string[];
  now: () => number;
}

/** A frame for another position than the local one is held this long at most. */
export const LOCAL_SCROLL_HOLD_MS = 1500;
/** How far a read's rows may sit from where the totals put them. */
const ALIGN_SLACK = 4;

// CSI, OSC and single-character escapes.
const ESCAPES =
  // biome-ignore lint/suspicious/noControlCharactersInRegex: terminal escapes
  /\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-Z\\-_]/g;

export function stripAnsi(text: string): string {
  return text.replace(ESCAPES, "");
}

/** Rows of a `pane.read` answer: one per line, the last newline ending the last. */
export function historyRows(text: string): string[] {
  if (!text) return [];
  const rows = text.split("\n").map((row) => row.replace(/\r$/, ""));
  if (rows.length > 1 && rows[rows.length - 1] === "") rows.pop();
  return rows;
}

/** A full-screen repaint of `rows`, each at its own line, nothing wrapping. */
export function paintRows(rows: string[], height: number): string {
  let out = "\x1b[?25l";
  for (let i = 0; i < height; i++) {
    out += `\x1b[${i + 1};1H\x1b[0m\x1b[2K${rows[i] ?? ""}\x1b[0m`;
  }
  return out;
}

/**
 * Where the read's first row sits in the history: its rows are the tail, so
 * `total - rows.length`, checked against the rows on screen (a read may leave
 * out blank rows at the bottom). Null when the screen matches nowhere near.
 */
export function alignHistory(
  rows: string[],
  history: LocalScrollHistory,
  visible: string[],
): number | null {
  const expected = history.total - rows.length;
  const plain = rows.map((row) => stripAnsi(row).trimEnd());
  const screen = visible.slice(0, history.rows).map((row) => row.trimEnd());
  if (!screen.some((row) => row !== "")) return expected;
  for (let slack = 0; slack <= ALIGN_SLACK; slack++) {
    for (const base of slack === 0
      ? [expected]
      : [expected - slack, expected + slack]) {
      let matches = true;
      let compared = 0;
      for (let i = 0; i < screen.length; i++) {
        const index = history.top + i - base;
        if (index < 0 || index >= plain.length) {
          if (screen[i] !== "") matches = false;
          continue;
        }
        compared++;
        if (plain[index] !== screen[i]) {
          matches = false;
          break;
        }
      }
      if (matches && compared > 0) return base;
    }
  }
  return null;
}

export class TerminalLocalScroll {
  private rows: string[] | null = null;
  /** History index of rows[0]. */
  private base = 0;
  private cacheTotal = -1;
  private cacheCols = -1;
  private fetching = false;
  /** The total a read failed to align for: not read again until it changes. */
  private failedTotal = -1;
  private unavailable = false;
  private localTop: number | null = null;
  private localAt = 0;
  private restore?: () => void;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private generation = 0;
  history: LocalScrollHistory | null = null;

  constructor(private deps: LocalScrollDeps) {}

  /** Rows cached now (for tests and logs). */
  get cached(): number {
    return this.rows?.length ?? 0;
  }

  /** Whether the screen shows rows painted here, not the server's frame. */
  get local(): boolean {
    return this.localTop !== null;
  }

  private release(): void {
    clearTimeout(this.timer);
    this.timer = undefined;
    this.localTop = null;
  }

  /** Forgets the cache (detach, resize, another terminal). */
  reset(): void {
    this.generation++;
    this.restore = undefined;
    this.history = null;
    this.fetching = false;
    this.unavailable = false;
    this.rows = null;
    this.cacheTotal = -1;
    this.cacheCols = -1;
    this.release();
    this.failedTotal = -1;
  }

  /**
   * A frame arrived. Returns whether to draw it: frames for another position
   * than the locally shown one are held back while the server catches up.
   */
  frame(
    history: LocalScrollHistory | undefined,
    size: { cols: number; rows: number },
    restore?: () => void,
  ): boolean {
    if (!history) {
      this.reset();
      return true;
    }
    this.restore = restore;
    this.history = history;
    if (
      this.rows &&
      (history.total !== this.cacheTotal || history.cols !== this.cacheCols)
    ) {
      // New output or a reflow moves every row: read again when needed.
      this.rows = null;
      this.release();
    }
    if (this.localTop === null) return true;
    const sizeChanged =
      size.cols !== history.cols || size.rows !== history.rows;
    if (
      history.top === this.localTop ||
      sizeChanged ||
      this.deps.now() - this.localAt > LOCAL_SCROLL_HOLD_MS
    ) {
      this.release();
      return true;
    }
    return false;
  }

  /**
   * A wheel scroll. Paints the new position from the cache and returns true
   * when it holds it; otherwise starts reading the tail and returns false
   * (that scroll goes to the server as before).
   */
  scroll(
    direction: "up" | "down",
    lines: number,
    viewport: { cols: number; rows: number },
  ): boolean {
    const history = this.history;
    if (!history || this.unavailable) return false;
    if (history.cols !== viewport.cols || history.rows !== viewport.rows) {
      return false;
    }
    if (!this.rows) {
      this.load();
      return false;
    }
    const bottom = Math.max(0, history.total - history.rows);
    const from = this.localTop ?? history.top;
    const delta = direction === "up" ? -lines : lines;
    const next = Math.min(bottom, Math.max(0, from + delta));
    if (next === from) return this.localTop !== null;
    const start = next - this.base;
    if (start < 0) {
      // Above the cached tail: the server's view takes over again.
      this.release();
      return false;
    }
    // Rows past the read's end are blank rows it left out.
    this.deps.paint(
      paintRows(this.rows.slice(start, start + history.rows), history.rows),
    );
    this.localTop = next;
    this.localAt = this.deps.now();
    // A clamped or cancelled scroll can leave the shell quiet. The final
    // server frame must win even when no more frames arrive.
    clearTimeout(this.timer);
    if (this.restore) {
      this.timer = setTimeout(() => {
        this.release();
        this.restore?.();
      }, LOCAL_SCROLL_HOLD_MS);
    }
    return true;
  }

  /** Reads the tail now, so the next scroll is local (cheap, read-only). */
  prefetch(): void {
    if (!this.rows) this.load();
  }

  private load(): void {
    const history = this.history;
    if (!history || this.fetching || this.unavailable) return;
    if (this.failedTotal === history.total) return;
    const generation = this.generation;
    this.fetching = true;
    const total = history.total;
    const cols = history.cols;
    this.deps
      .fetch()
      .then((text) => {
        if (generation !== this.generation) return;
        this.fetching = false;
        const now = this.history;
        if (text === null) {
          this.unavailable = true;
          return;
        }
        if (!now || now.total !== total || now.cols !== cols) return;
        const rows = historyRows(text);
        if (!rows.length) return;
        const base = alignHistory(rows, now, this.deps.visibleText());
        if (base === null) {
          this.failedTotal = total;
          return;
        }
        this.rows = rows;
        this.base = base;
        this.cacheTotal = total;
        this.cacheCols = cols;
      })
      .catch(() => {
        if (generation !== this.generation) return;
        this.fetching = false;
        this.failedTotal = total;
      });
  }
}

import { describe, expect, jest, test } from "bun:test";
import {
  alignHistory,
  historyRows,
  LOCAL_SCROLL_HOLD_MS,
  type LocalScrollHistory,
  paintRows,
  stripAnsi,
  TerminalLocalScroll,
} from "./terminalLocalScroll";

const rowsOf = (n: number) =>
  Array.from({ length: n }, (_, i) => `\x1b[38;5;4mline ${i}\x1b[0m`);

function harness(history: LocalScrollHistory, tail: string[] | null) {
  let now = 0;
  const painted: string[] = [];
  let fetches = 0;
  const plain = tail?.map(stripAnsi) ?? [];
  const base = history.total - (tail?.length ?? 0);
  let resolve: (() => void) | null = null;
  const local = new TerminalLocalScroll({
    fetch: () => {
      fetches++;
      return new Promise((r) => {
        resolve = () => r(tail === null ? null : `${tail.join("\n")}\n`);
      });
    },
    paint: (ansi) => painted.push(ansi),
    visibleText: () =>
      Array.from(
        { length: history.rows },
        (_, i) => plain[history.top + i - base] ?? "",
      ),
    now: () => now,
  });
  local.frame(history, { cols: history.cols, rows: history.rows });
  return {
    local,
    painted,
    fetches: () => fetches,
    settle: async () => {
      resolve?.();
      await Promise.resolve();
      await Promise.resolve();
    },
    advance: (ms: number) => {
      now += ms;
    },
  };
}

const bottom: LocalScrollHistory = {
  top: 990,
  total: 1000,
  cols: 80,
  rows: 10,
};

describe("historyRows and paintRows", () => {
  test("rows split on newlines, the final one ending the last", () => {
    expect(historyRows("a\nb\n")).toEqual(["a", "b"]);
    expect(historyRows("a\r\nb")).toEqual(["a", "b"]);
    expect(historyRows("")).toEqual([]);
  });

  test("a repaint puts every row at its own line and hides the cursor", () => {
    const out = paintRows(["x", "y"], 3);
    expect(out.startsWith("\x1b[?25l")).toBe(true);
    expect(out).toContain("\x1b[1;1H");
    expect(out).toContain("\x1b[3;1H");
    expect(stripAnsi(out)).toBe("xy");
  });
});

describe("alignHistory", () => {
  test("the tail sits at total minus its length when the screen matches", () => {
    const rows = rowsOf(100);
    const history = { top: 90, total: 100, cols: 80, rows: 10 };
    const visible = rows.slice(90).map(stripAnsi);
    expect(alignHistory(rows, history, visible)).toBe(0);
  });

  test("a read that left out blank bottom rows is found a few rows off", () => {
    const rows = rowsOf(97);
    const history = { top: 90, total: 100, cols: 80, rows: 10 };
    const visible = [...rows.slice(90).map(stripAnsi), "", "", ""];
    expect(alignHistory(rows, history, visible)).toBe(0);
  });

  test("a screen that matches nowhere is refused", () => {
    const rows = rowsOf(100);
    const history = { top: 90, total: 100, cols: 80, rows: 10 };
    expect(alignHistory(rows, history, Array(10).fill("other"))).toBeNull();
  });
});

describe("TerminalLocalScroll", () => {
  test("the first scroll reads the tail; the next ones paint at once", async () => {
    const h = harness(bottom, rowsOf(1000));
    expect(h.local.scroll("up", 3, { cols: 80, rows: 10 })).toBe(false);
    expect(h.fetches()).toBe(1);
    await h.settle();
    expect(h.local.cached).toBe(1000);
    expect(h.local.scroll("up", 3, { cols: 80, rows: 10 })).toBe(true);
    expect(stripAnsi(h.painted[0] ?? "")).toContain("line 987");
    expect(h.local.local).toBe(true);
  });

  test("frames for another position are held until the server catches up", async () => {
    const h = harness(bottom, rowsOf(1000));
    h.local.scroll("up", 3, { cols: 80, rows: 10 });
    await h.settle();
    h.local.scroll("up", 5, { cols: 80, rows: 10 });
    const size = { cols: 80, rows: 10 };
    expect(h.local.frame({ ...bottom, top: 987 }, size)).toBe(false);
    expect(h.local.frame({ ...bottom, top: 985 }, size)).toBe(true);
    expect(h.local.local).toBe(false);
  });

  test("a held frame is drawn after the hold time", async () => {
    const h = harness(bottom, rowsOf(1000));
    h.local.scroll("up", 3, { cols: 80, rows: 10 });
    await h.settle();
    h.local.scroll("up", 5, { cols: 80, rows: 10 });
    h.advance(LOCAL_SCROLL_HOLD_MS + 1);
    expect(h.local.frame({ ...bottom, top: 990 }, { cols: 80, rows: 10 })).toBe(
      true,
    );
  });

  test("a quiet shell restores the latest server frame unless reset", async () => {
    jest.useFakeTimers();
    try {
      const h = harness(bottom, rowsOf(1000));
      h.local.prefetch();
      await h.settle();
      const size = { cols: 80, rows: 10 };
      const shown: number[] = [];
      const frame = (top: number) =>
        h.local.frame({ ...bottom, top }, size, () => shown.push(top));
      frame(990);
      h.local.scroll("up", 5, size);
      expect(frame(989)).toBe(false);
      expect(frame(987)).toBe(false);
      jest.advanceTimersByTime(LOCAL_SCROLL_HOLD_MS - 1);
      expect(shown).toEqual([]);
      jest.advanceTimersByTime(1);
      expect(shown).toEqual([987]);
      expect(h.local.local).toBe(false);
      h.local.scroll("up", 1, size);
      h.local.reset();
      jest.advanceTimersByTime(LOCAL_SCROLL_HOLD_MS);
      expect(shown).toEqual([987]);
    } finally {
      jest.useRealTimers();
    }
  });

  test("new output empties the cache", async () => {
    const h = harness(bottom, rowsOf(1000));
    h.local.prefetch();
    await h.settle();
    expect(h.local.cached).toBe(1000);
    h.local.frame({ ...bottom, total: 1001, top: 991 }, { cols: 80, rows: 10 });
    expect(h.local.cached).toBe(0);
  });

  test("a reflow (other width) empties the cache", async () => {
    const h = harness(bottom, rowsOf(1000));
    h.local.prefetch();
    await h.settle();
    h.local.frame({ ...bottom, cols: 100 }, { cols: 100, rows: 10 });
    expect(h.local.cached).toBe(0);
  });

  test("past the cached tail the server takes over", async () => {
    const history = { top: 4990, total: 5000, cols: 80, rows: 10 };
    const h = harness(history, rowsOf(1000));
    h.local.prefetch();
    await h.settle();
    expect(h.local.scroll("up", 990, { cols: 80, rows: 10 })).toBe(true);
    expect(h.local.scroll("up", 5, { cols: 80, rows: 10 })).toBe(false);
    expect(h.local.local).toBe(false);
  });

  test("a viewer narrower than the pane keeps the server's scroll", async () => {
    const h = harness(bottom, rowsOf(1000));
    h.local.prefetch();
    await h.settle();
    expect(h.local.scroll("up", 3, { cols: 60, rows: 10 })).toBe(false);
  });

  test("a server without history reads stops asking", async () => {
    const h = harness(bottom, null);
    h.local.prefetch();
    await h.settle();
    h.local.prefetch();
    expect(h.fetches()).toBe(1);
  });

  test("no history (a full-screen app) clears everything", async () => {
    const h = harness(bottom, rowsOf(1000));
    h.local.prefetch();
    await h.settle();
    expect(h.local.frame(undefined, { cols: 80, rows: 10 })).toBe(true);
    expect(h.local.scroll("up", 3, { cols: 80, rows: 10 })).toBe(false);
  });
});

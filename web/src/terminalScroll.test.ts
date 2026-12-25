import { describe, expect, test } from "bun:test";
import {
  createWheelScrollBatcher,
  terminalPageScroll,
  terminalWheelScroll,
} from "./terminalScroll";

describe("terminal wheel scrolling", () => {
  test("uses wheel routing instead of keyboard page navigation", () => {
    expect(terminalWheelScroll(-80, 0, 30)).toEqual({
      direction: "up",
      lines: 2,
      source: "wheel",
    });
    expect(terminalWheelScroll(80, 0, 30)).toEqual({
      direction: "down",
      lines: 2,
      source: "wheel",
    });
  });

  test("normalizes line and page deltas", () => {
    expect(terminalWheelScroll(-2.2, 1, 30)?.lines).toBe(3);
    expect(terminalWheelScroll(1, 2, 30)?.lines).toBe(30);
    expect(terminalWheelScroll(0, 0, 30)).toBeNull();
  });

  test("routes full Page Up and Page Down for application-aware page-key handling", () => {
    expect(terminalPageScroll("up", 30)).toEqual({
      direction: "up",
      lines: 28,
      source: "page-key",
    });
    expect(terminalPageScroll("down", 1)).toEqual({
      direction: "down",
      lines: 1,
      source: "page-key",
    });
  });

  test("supports half-page scrollback with a readable overlap", () => {
    const up = terminalPageScroll("up", 30, "half");
    const down = terminalPageScroll("down", 2, "half");
    expect(up.lines).toBe(14);
    expect(down.lines).toBe(1);
    expect(String(up.source)).toBe("history");
    expect(String(down.source)).toBe("history");
  });
});

describe("createWheelScrollBatcher", () => {
  const frames = () => {
    const queue = new Map<number, () => void>();
    let next = 1;
    return {
      request: (callback: () => void) => {
        queue.set(next, callback);
        return next++;
      },
      cancel: (handle: number) => {
        queue.delete(handle);
      },
      run() {
        const callbacks = [...queue.values()];
        queue.clear();
        for (const callback of callbacks) callback();
      },
      size: () => queue.size,
    };
  };
  const wheel = (direction: "up" | "down", lines: number) => ({
    direction,
    lines,
    source: "wheel" as const,
  });

  test("sends one scroll per frame with the frame's lines summed", () => {
    const clock = frames();
    const sent: Array<[string, number, number]> = [];
    const batch = createWheelScrollBatcher<number>(
      (scroll, cell) => sent.push([scroll.direction, scroll.lines, cell]),
      clock,
    );
    batch.add(wheel("down", 1), 1);
    batch.add(wheel("down", 2), 2);
    batch.add(wheel("down", 1), 3);
    expect(sent).toEqual([]);
    expect(clock.size()).toBe(1);
    clock.run();
    expect(sent).toEqual([["down", 4, 3]]);
  });

  test("a change of direction sends what was gathered first", () => {
    const clock = frames();
    const sent: Array<[string, number]> = [];
    const batch = createWheelScrollBatcher<null>(
      (scroll) => sent.push([scroll.direction, scroll.lines]),
      clock,
    );
    batch.add(wheel("down", 3), null);
    batch.add(wheel("up", 1), null);
    expect(sent).toEqual([["down", 3]]);
    clock.run();
    expect(sent).toEqual([
      ["down", 3],
      ["up", 1],
    ]);
  });

  test("cancel drops a gathered scroll", () => {
    const clock = frames();
    const sent: unknown[] = [];
    const batch = createWheelScrollBatcher<null>(
      (scroll) => sent.push(scroll),
      clock,
    );
    batch.add(wheel("up", 2), null);
    batch.cancel();
    clock.run();
    expect(sent).toEqual([]);
  });
});

import { afterEach, beforeEach, expect, test } from "bun:test";
import {
  type BoardInspectorRequest,
  listenForBoardRequests,
  openBoard,
  pendingBoardOpen,
  takeBoardOpen,
  toggleBoard,
} from "./mrReviewsOpen";

const realWindow = (globalThis as { window?: unknown }).window;
beforeEach(() => {
  (globalThis as { window?: unknown }).window = new EventTarget();
});
afterEach(() => {
  takeBoardOpen();
  // A request left unanswered is taken, for the next test.
  listenForBoardRequests({
    ready: () => true,
    answer: () => {},
    changes: () => () => {},
  })();
  (globalThis as { window?: unknown }).window = realWindow;
});

/** A page whose workspaces are read when `ready` is set, then `change()`. */
function page(ready = true) {
  const state = { ready };
  const answered: BoardInspectorRequest[] = [];
  let looks = new Set<() => void>();
  let waits = 0;
  const stop = listenForBoardRequests({
    ready: () => state.ready,
    answer: (request) => answered.push(request),
    changes: (look) => {
      looks.add(look);
      return () => looks.delete(look);
    },
    waiting: () => {
      waits += 1;
    },
  });
  return {
    state,
    answered,
    waits: () => waits,
    change: () => {
      for (const look of looks) look();
    },
    stop: () => {
      stop();
      looks = new Set();
    },
  };
}

test("a request asked for while the page listens is answered at once", () => {
  const listening = page();
  openBoard({ mode: "work", item: "3f75bb1da8df165c" });
  expect(listening.answered).toEqual([{ view: "work", toggle: false }]);
  expect(pendingBoardOpen()?.item).toBe("3f75bb1da8df165c");
  listening.stop();
});

test("a notification's item read before the page listens opens once it does", () => {
  openBoard({ mode: "work", item: "3f75bb1da8df165c" });
  const listening = page();
  expect(listening.answered).toEqual([{ view: "work", toggle: false }]);
  listening.stop();
  // Taken: a page listening again (another connection) does not open it again.
  const again = page();
  expect(again.answered).toEqual([]);
  again.stop();
});

test("a request waits for the workspaces, then opens once, the latest", () => {
  const listening = page(false);
  openBoard({ mode: "mr", owner: "desktop/w1:p1" });
  toggleBoard("work");
  expect(listening.answered).toEqual([]);
  expect(listening.waits()).toBeGreaterThan(0);
  listening.change();
  expect(listening.answered).toEqual([]);
  listening.state.ready = true;
  listening.change();
  listening.change();
  expect(listening.answered).toEqual([{ view: "work", toggle: true }]);
  listening.stop();
});

test("a page that stopped listening hears nothing", () => {
  const listening = page();
  listening.stop();
  openBoard({ mode: "work", item: "3f75bb1da8df165c" });
  expect(listening.answered).toEqual([]);
});

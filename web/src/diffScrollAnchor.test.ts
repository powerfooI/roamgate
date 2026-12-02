import { describe, expect, test } from "bun:test";
import { diffScrollAnchorKeeper } from "./diffScrollAnchor";

/**
 * A scroller over files; the file `a` starts at `top` in its content.
 * `scroll` is a scroll event (whoever scrolled), `restore` what the view
 * does when content changed (Pierre drew rows, a file loaded).
 */
function view(top = 1000) {
  const keeper = diffScrollAnchorKeeper();
  const state = { top, scrollTop: 0 };
  const take = () =>
    keeper.take({ key: "a", top: state.top, scrollTop: state.scrollTop });
  return {
    keeper,
    state,
    scroll(to: number) {
      state.scrollTop = to;
      take();
    },
    restore() {
      const adjustment = keeper.adjust(state.top, state.scrollTop);
      state.scrollTop += adjustment;
      return adjustment;
    },
  };
}

describe("diffScrollAnchorKeeper", () => {
  test("content inserted above keeps the file where the reader sees it", () => {
    const diff = view();
    diff.scroll(1100);
    // A thread opens above: the file moves 240 px down the content.
    diff.state.top += 240;
    expect(diff.restore()).toBe(240);
    expect(diff.state.scrollTop - diff.state.top).toBe(100);
    // Nothing else changed: nothing more.
    expect(diff.restore()).toBe(0);
  });

  test("content removed above moves the screen up by as much", () => {
    const diff = view();
    diff.scroll(1300);
    diff.state.top -= 120;
    expect(diff.restore()).toBe(-120);
    expect(diff.state.scrollTop).toBe(1180);
  });

  test("a scroll is never undone, however late its scroll event", () => {
    const diff = view();
    diff.scroll(1100);
    // The wheel turns; its scroll comes after a long frame (a slow
    // render): still the reader's.
    diff.keeper.intend();
    diff.scroll(1500);
    expect(diff.restore()).toBe(0);
    // A scroll nobody announced (a scrollbar, a find in page) is kept
    // too: taken at its scroll event.
    diff.scroll(900);
    expect(diff.restore()).toBe(0);
    expect(diff.state.scrollTop).toBe(900);
  });

  test("a scroll seen before its event keeps the reader's move and compensates content", () => {
    const diff = view();
    diff.scroll(1100);
    diff.keeper.intend();
    // The wheel moved 60 px and a file loaded above, before the scroll
    // event: both kept.
    diff.state.scrollTop += 60;
    diff.state.top += 300;
    expect(diff.restore()).toBe(300);
    expect(diff.state.scrollTop).toBe(1460);
  });

  test("a move that already kept the place (Pierre's) is not done twice", () => {
    const diff = view();
    diff.scroll(1100);
    // Pierre measured rows above and scrolled by as much itself.
    diff.state.top += 80;
    diff.state.scrollTop += 80;
    expect(diff.restore()).toBe(0);
    // Its scroll event: the place as the screen shows it.
    diff.scroll(diff.state.scrollTop);
    expect(diff.restore()).toBe(0);
  });

  test("a scroll seen before its event, unannounced, is not undone", () => {
    const diff = view();
    diff.scroll(1100);
    // A key's scrollTo, its scroll event not come yet, content still.
    diff.state.scrollTop = 1400;
    expect(diff.restore()).toBe(0);
    expect(diff.state.scrollTop).toBe(1400);
    // Moved against content that grew: the content compensated, the
    // move kept.
    diff.state.scrollTop = 1300;
    diff.state.top += 50;
    expect(diff.restore()).toBe(50);
    expect(diff.state.scrollTop).toBe(1350);
  });

  test("nothing kept, nothing moved", () => {
    const diff = view();
    diff.keeper.take(null);
    diff.state.top += 500;
    expect(diff.restore()).toBe(0);
  });
});

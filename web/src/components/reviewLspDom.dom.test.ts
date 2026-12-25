import { inIsolatedChild } from "../testIsolated";
import { describe, expect, test } from "bun:test";

/*
 * Where the pointer is in the review's diff (reviewLspDom): the code line
 * Pierre draws in its shadow root, its side, and the column under the
 * pointer from the browser's caret.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the review's pointer places in an isolated DOM runtime",
    "ROAMGATE_REVIEW_LSP_POINT_DOM_TEST",
    30_000,
  )
) {
  const { installTestDom } = await import("../testDom");
  installTestDom({ url: "http://localhost/" });
  const { columnAtPoint, cursorLineCell, diffPointOf } = await import(
    "./reviewLspDom"
  );

  /** A file's section with Pierre's columns in a shadow root. */
  const section = () => {
    const article = document.createElement("article");
    article.setAttribute("data-diff-entry-key", "unstaged:src/a.rs");
    const host = document.createElement("diffs-container");
    article.append(host);
    document.body.append(article);
    const root = host.attachShadow({ mode: "open" });
    root.innerHTML = [
      "<code data-deletions>",
      '<div data-column-number="2" data-line-type="change-deletion"><span>2</span></div>',
      '<div data-line="2" data-line-type="change-deletion"><span>    gone</span><span>();</span></div>',
      '<div data-line="3" data-alt-line="3" data-line-type="context"><span>}</span></div>',
      "</code>",
      "<code data-additions>",
      '<div data-line="2" data-line-type="change-addition" data-editor-active-line><span>    hel</span><span>per();</span></div>',
      "</code>",
    ].join("");
    return { article, root };
  };
  /** An event dispatched on an element of the shadow root, as composed. */
  const pointAt = (target: Element) => {
    let point: ReturnType<typeof diffPointOf> = null;
    const listener = (event: Event) => {
      point = diffPointOf(event);
    };
    document.addEventListener("pointermove", listener);
    target.dispatchEvent(
      new Event("pointermove", { bubbles: true, composed: true }),
    );
    document.removeEventListener("pointermove", listener);
    return point as ReturnType<typeof diffPointOf>;
  };

  describe("the review's pointer places", () => {
    test("a code line's number, side and section; the gutter's numbers are none", () => {
      const { article, root } = section();
      try {
        const added = root.querySelector(
          '[data-line-type="change-addition"] span',
        )!;
        expect(pointAt(added)).toMatchObject({
          key: "unstaged:src/a.rs",
          line: 2,
          side: "additions",
        });
        const removed = root.querySelector(
          '[data-line="2"][data-line-type="change-deletion"]',
        )!;
        expect(pointAt(removed)).toMatchObject({ line: 2, side: "deletions" });
        // Unchanged, in the left column: its old number on the old side.
        const context = root.querySelector('[data-line-type="context"]')!;
        expect(pointAt(context)).toMatchObject({ line: 3, side: "deletions" });
        expect(pointAt(root.querySelector("[data-column-number]")!)).toBeNull();
      } finally {
        article.remove();
      }
    });

    test("the column is the caret's offset in the line's text, across its tokens; the cursor's line is found", () => {
      const { article, root } = section();
      const doc = document as unknown as {
        caretPositionFromPoint?: (
          x: number,
          y: number,
        ) => { offsetNode: Node; offset: number };
      };
      const added = root.querySelector<HTMLElement>(
        '[data-line-type="change-addition"]',
      )!;
      const second = added.querySelectorAll("span")[1]!.firstChild!;
      doc.caretPositionFromPoint = () => ({
        offsetNode: second,
        offset: 2,
      });
      try {
        // "    hel" + "pe|r();"
        expect(columnAtPoint(added, 10, 10)).toBe(9);
        expect(cursorLineCell(document, "unstaged:src/a.rs")).toBe(added);
        expect(cursorLineCell(document, "unstaged:other.rs")).toBeNull();
      } finally {
        delete doc.caretPositionFromPoint;
        article.remove();
      }
    });
  });
}

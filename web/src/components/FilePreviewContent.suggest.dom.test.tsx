import { inIsolatedChild } from "../testIsolated";
import { expect, test } from "bun:test";
import { mockReviewStore } from "../reviewState.testkit";

/*
 * A suggestion from the rendered view of a Markdown file: s, :suggest and
 * the Suggest button prefill the part's whole source lines, a selection in
 * a part included, in the review's suggestion format.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the Files preview's rendered suggestions in an isolated DOM runtime",
    "ROAMGATE_PREVIEW_SUGGEST_DOM_TEST",
    30_000,
  )
) {
  const { installTestDom } = await import("../testDom");
  const { previewEntry, previewFile, settlePreview } = await import(
    "./FilePreviewContent.testkit"
  );
  installTestDom();
  const { fileThread } = await import("./FileThreads.testkit");
  const { LEGACY_DEFAULT_CONNECTION_ID } = await import("../connectionStorage");
  const review = {
    session: {
      id: "s1",
      connectionId: LEGACY_DEFAULT_CONNECTION_ID,
      workspaceId: "w1",
      root: "/repo",
      title: "plan.md",
      target: { kind: "rendered", path: "plan.md" },
      gitlab: false,
      summary: "",
      agent: {},
      createdAt: "2026-11-10",
      updatedAt: "2026-11-10",
    },
    threads: [] as unknown[],
  };
  const { mock } = await import("bun:test");
  const real = await import("../review");
  mock.module("../review", () => ({
    ...real,
    reviewCall: async (_connection: string, method: string) =>
      method === "review.get" ? review : {},
    rememberReviewSnapshot: () => {},
    ...mockReviewStore(() => ({
      sessions: new Map<string, unknown>([["s1", review]]),
      openRequest: null,
    })),
  }));
  mock.module("../sitesWeWorkOn", () => ({
    loadSitesWeWorkOn: async () => [],
    saveSitesWeWorkOn: async () => {},
  }));
  const { store } = await import("../store");
  store.notify = (() => {}) as typeof store.notify;
  const { act } = await import("react");
  const { createRoot } = await import("react-dom/client");
  const { FilePreviewContent } = await import("./FilePreviewContent");
  const { EditorView } = await import("@codemirror/view");
  const { setVimKeys, __resetVimKeysForTests } = await import("../vimKeys");

  const settle = settlePreview;
  const markdown = "# Plan\n\nFirst line\nsecond line.\n\n- one\n- two\n";

  async function mount() {
    __resetVimKeysForTests();
    setVimKeys(false);
    const created: Record<string, unknown>[] = [];
    const host = document.createElement("div");
    document.body.append(host);
    const root = createRoot(host);
    await act(async () =>
      root.render(
        <FilePreviewContent
          entry={previewEntry("plan.md")}
          preview={previewFile("plan.md", markdown)}
          loading={false}
          error={null}
          onCreateAnnotation={(annotation) =>
            created.push(annotation as unknown as Record<string, unknown>)
          }
        />,
      ),
    );
    await act(settle);
    const content = host.querySelector<HTMLElement>(
      ".file-preview-file-content",
    )!;
    const keys = async (...names: string[]) => {
      for (const name of names)
        await act(async () => {
          content.dispatchEvent(
            new KeyboardEvent("keydown", {
              key: name,
              bubbles: true,
              cancelable: true,
            }),
          );
          await settle();
        });
    };
    const box = () =>
      document.querySelector<HTMLElement>(
        ".file-draft, .annotation-composer-popover",
      );
    const editor = async () => {
      for (let i = 0; i < 100 && !box()?.querySelector(".cm-content"); i++)
        await act(settle);
      return EditorView.findFromDOM(box()!.querySelector(".cm-content")!)!;
    };
    const button = async (name: string) =>
      act(async () => {
        [...box()!.querySelectorAll("button")]
          .find((button) => button.textContent === name)!
          .click();
        await settle();
      });
    const unmount = async () => {
      await act(async () => root.unmount());
      host.remove();
      __resetVimKeysForTests();
    };
    return { host, content, keys, box, editor, button, created, unmount };
  }

  test("s on a paragraph prefills its source lines; unchanged it is not sent, edited it is", async () => {
    const page = await mount();
    page.content.focus();
    await page.keys("j", "j");
    await page.keys("s");
    const view = await page.editor();
    expect(view.state.doc.toString()).toBe(
      "```suggestion:-1+0\nFirst line\nsecond line.\n```\n",
    );
    // Typing goes at the end of its last line.
    expect(view.state.selection.main.head).toBe(view.state.doc.length - 5);
    expect(
      [...page.box()!.querySelectorAll("button")].some(
        (button) => button.textContent === "Suggest",
      ),
    ).toBe(true);
    await page.button("Add comment");
    expect(page.created).toHaveLength(0);
    await act(async () => {
      const at = view.state.doc.toString().indexOf("second");
      view.dispatch({ changes: { from: at, to: at + 6, insert: "Second" } });
      await settle();
    });
    await page.button("Add comment");
    expect(page.created).toHaveLength(1);
    expect(page.created[0]).toMatchObject({
      anchor: "quote",
      path: "plan.md",
      line: 3,
      endLine: 4,
      comment: "```suggestion:-1+0\nFirst line\nSecond line.\n```",
    });
    await page.unmount();
  });

  test("s on a list item prefills the item's line", async () => {
    const page = await mount();
    page.content.focus();
    await page.keys("j", "j", "j", "j");
    await page.keys("s");
    expect((await page.editor()).state.doc.toString()).toBe(
      "```suggestion:-0+0\n- two\n```\n",
    );
    await page.unmount();
  });

  test("words selected in a paragraph suggest the paragraph's whole lines", async () => {
    const page = await mount();
    const block = page.host.querySelector<HTMLElement>(
      '.md-source-block[data-line="3"]',
    )!;
    const walker = document.createTreeWalker(block, NodeFilter.SHOW_TEXT);
    let words = walker.nextNode() as Text | null;
    while (words && !words.data.includes("second"))
      words = walker.nextNode() as Text | null;
    const range = document.createRange();
    const at = words!.data.indexOf("second");
    range.setStart(words!, at);
    range.setEnd(words!, at + 6);
    const selection = document.getSelection()!;
    selection.removeAllRanges();
    selection.addRange(range);
    // The test DOM lays nothing out: the selection has a box.
    const realBox = Range.prototype.getBoundingClientRect;
    Range.prototype.getBoundingClientRect = () =>
      ({
        left: 10,
        top: 10,
        right: 60,
        bottom: 30,
        width: 50,
        height: 20,
        x: 10,
        y: 10,
      }) as DOMRect;
    await act(async () => {
      page.host
        .querySelector(".file-preview-markdown")!
        .dispatchEvent(new KeyboardEvent("keyup", { bubbles: true }));
      await settle();
    });
    await act(async () => {
      [...document.querySelectorAll("button")]
        .find((button) => button.textContent === "Annotate selection")!
        .click();
      await settle();
    });
    const view = await page.editor();
    expect(view.state.doc.toString()).toBe("");
    await page.button("Suggest");
    // On line 4, the words selected: the block's line 3 above it.
    expect(view.state.doc.toString()).toBe(
      "```suggestion:-1+0\nFirst line\nsecond line.\n```\n",
    );
    await act(async () => {
      view.dispatch({ changes: { from: 19, to: 24, insert: "1st" } });
      await settle();
    });
    await page.button("Add comment");
    expect(page.created).toHaveLength(1);
    expect(page.created[0]).toMatchObject({
      line: 4,
      quote: "second",
      comment: "```suggestion:-1+0\n1st line\nsecond line.\n```",
    });
    selection.removeAllRanges();
    Range.prototype.getBoundingClientRect = realBox;
    await page.unmount();
  });

  test("a suggestion's thread under its block is drawn as a diff of the source lines", async () => {
    const thread = fileThread(
      "t1",
      4,
      false,
      "```suggestion:-1+0\nFirst line\nSecond line.\n```",
    );
    review.threads = [
      {
        ...thread,
        anchor: { path: "plan.md", line: 4, render: { quote: "second" } },
      },
    ];
    const page = await mount();
    const rows = [
      ...page.host.querySelectorAll<HTMLElement>(
        ".md-thread-slot .suggestion .sg-row",
      ),
    ].map(
      (row) => `${row.className.replace("sg-row ", "")} ${row.textContent}`,
    );
    expect(rows).toEqual([
      "sg-del 3-First line",
      "sg-del 4-second line.",
      "sg-add +First line",
      "sg-add +Second line.",
    ]);
    review.threads = [];
    await page.unmount();
  });
}

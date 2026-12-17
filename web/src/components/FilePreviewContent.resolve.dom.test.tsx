import { inIsolatedChild } from "../testIsolated";
import { expect, test } from "bun:test";
import { mockReviewStore } from "../reviewState.testkit";

/*
 * Resolve on a thread drawn in a rendered Markdown file, its card in the
 * part it is on: a click resolves it, in point mode too (pointing only
 * takes the clicks on a graphic), and a resolve that fails says so on the
 * card.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "resolving threads in the rendered Files preview in an isolated DOM runtime",
    "ROAMGATE_PREVIEW_RESOLVE_DOM_TEST",
    60_000,
  )
) {
  const { installTestDom } = await import("../testDom");
  const { previewEntry, previewFile, settlePreview } = await import(
    "./FilePreviewContent.testkit"
  );
  installTestDom();
  const { LEGACY_DEFAULT_CONNECTION_ID } = await import("../connectionStorage");
  const { threadComment } = await import("./FileThreads.testkit");

  const PATH = "docs/note.md";
  const text = [
    "# Note",
    "",
    "A first paragraph.",
    "",
    "```text",
    "video/x-h264, stream-format=avc",
    "```",
    "",
    "A last paragraph.",
    "",
  ].join("\n");
  const freshReview = () => ({
    session: {
      id: "s1",
      connectionId: LEGACY_DEFAULT_CONNECTION_ID,
      workspaceId: "w1",
      root: "/repo",
      title: "work",
      target: { kind: "worktree" },
      gitlab: false,
      summary: "",
      agent: {},
      createdAt: "2026-12-15",
      updatedAt: "2026-12-15",
    },
    threads: [
      {
        id: "t1",
        sessionId: "s1",
        kind: "discussion",
        anchor: { path: PATH, line: 5, text: "```text" },
        comments: [
          threadComment("t1a", "you", "Use mermaid here", 5),
          threadComment("t1b", "claude", "Done, in two commits.", 5),
        ],
        resolved: false,
        createdAt: "2026-12-15T10:00:00Z",
        updatedAt: "2026-12-15T10:00:00Z",
      },
    ],
  });
  let review = freshReview();
  let failWith: string | null = null;
  const writes: { method: string; params: Record<string, unknown> }[] = [];
  const { mock } = await import("bun:test");
  const real = await import("../review");
  mock.module("../review", () => ({
    ...real,
    reviewCall: async (
      _connection: string,
      method: string,
      params: Record<string, unknown> = {},
    ) => {
      if (method === "review.get") return review;
      writes.push({ method, params });
      if (failWith) throw new Error(failWith);
      if (method === "review.resolve")
        review = {
          ...review,
          threads: review.threads.map((each) =>
            each.id === params.comment_id
              ? { ...each, resolved: !each.resolved }
              : each,
          ),
        };
      return {};
    },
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

  const settle = settlePreview;

  async function mount() {
    review = freshReview();
    failWith = null;
    writes.length = 0;
    const host = document.createElement("div");
    document.body.append(host);
    const root = createRoot(host);
    await act(async () =>
      root.render(
        <FilePreviewContent
          entry={previewEntry(PATH)}
          preview={previewFile(PATH, text)}
          loading={false}
          error={null}
          onShowInReview={() => {}}
          onCreateAnnotation={() => {}}
        />,
      ),
    );
    for (
      let i = 0;
      i < 100 && !host.querySelector('.md-thread-slot [data-thread-id="t1"]');
      i++
    )
      await act(settle);
    const card = () =>
      host.querySelector<HTMLElement>(
        '.md-thread-slot .chat-thread[data-thread-id="t1"]',
      );
    expect(card()).not.toBeNull();
    const button = (label: string) =>
      [...(card()?.querySelectorAll("button") ?? [])].find(
        (each) => each.textContent?.trim() === label,
      );
    /** A click as a mouse makes it: pointer and mouse down and up, click. */
    const click = (target: HTMLElement) =>
      act(async () => {
        for (const type of ["pointerdown", "mousedown"])
          target.dispatchEvent(
            new MouseEvent(type, {
              bubbles: true,
              cancelable: true,
              button: 0,
            }),
          );
        for (const type of ["pointerup", "mouseup", "click"])
          target.dispatchEvent(
            new MouseEvent(type, {
              bubbles: true,
              cancelable: true,
              button: 0,
            }),
          );
        await settle();
      });
    const unmount = async () => {
      await act(async () => root.unmount());
      host.remove();
    };
    return { host, card, button, click, unmount };
  }

  test("Resolve on a card in a rendered part resolves its thread", async () => {
    const view = await mount();
    try {
      await view.click(view.button("Resolve")!);
      expect(writes).toEqual([
        {
          method: "review.resolve",
          params: { session_id: "s1", comment_id: "t1", resolved: true },
        },
      ]);
    } finally {
      await view.unmount();
    }
  });

  test("point mode leaves a card's buttons their clicks", async () => {
    const view = await mount();
    try {
      const point = view.host.querySelector<HTMLElement>(
        'button[aria-label="Point"]',
      );
      expect(point).not.toBeNull();
      await view.click(point!);
      expect(point!.getAttribute("aria-pressed")).toBe("true");
      await view.click(view.button("Resolve")!);
      expect(writes.map((each) => each.method)).toEqual(["review.resolve"]);
    } finally {
      await view.unmount();
    }
  });

  test("a resolve that fails says so on the card", async () => {
    const view = await mount();
    try {
      failWith = "thread not found";
      await view.click(view.button("Resolve")!);
      const alert = view.card()?.querySelector('[role="alert"]');
      expect(alert?.textContent).toBe("Could not resolve: thread not found");
      failWith = null;
      await view.click(view.button("Resolve")!);
      expect(view.host.querySelector('[role="alert"]')).toBeNull();
    } finally {
      await view.unmount();
    }
  });
}

import { expect, mock, test } from "bun:test";
import { inIsolatedChild } from "../testIsolated";

/**
 * A node page while the desktop is away (Mac node phase 4): a comment
 * queued for the desktop is drawn in its thread marked "Queued" (and why
 * it was not sent, once refused), in the threads every view draws and in
 * a review's bar; a view drawn from the node's copy says how old it is.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "queued writes and copy ages, in an isolated DOM runtime",
    "ROAMGATE_QUEUED_WRITES_DOM_TEST",
    40_000,
  )
) {
  const { installTestDom } = await import("../testDom");
  installTestDom({ url: "http://localhost/", width: 1280 });
  (HTMLElement.prototype as any).scrollIntoView = () => {};
  const React = await import("react");
  const { act } = React;
  mock.module("./ReviewCommentEditorLazy", () => ({
    ReviewCommentEditorLazy: () => <textarea />,
  }));
  const { createRoot } = await import("react-dom/client");
  const { MessageThread } = await import("./MessageThreads");
  const { PendingStatus } = await import("./ReviewMessageBar");
  const { CopyAge } = await import("./NodeHomeStatus");
  const { bridge } = await import("../api");
  type Scope = Parameters<typeof MessageThread>[0]["scope"];

  const at = "2026-12-03T10:00:00.000Z";
  const thread = {
    id: "a000000000000001",
    sessionId: "r000000000000001",
    kind: "discussion" as const,
    anchor: { work: { item: "1200000000000000" } },
    comments: [
      {
        id: "c1",
        author: "Claude",
        body: "Done.",
        createdAt: at,
        updatedAt: at,
      },
      { id: "q1", author: "you", body: "Thanks", createdAt: at, updatedAt: at },
    ],
    resolved: false,
    createdAt: at,
    updatedAt: at,
  };

  async function draw(node: React.ReactNode) {
    const host = document.createElement("div");
    document.body.appendChild(host);
    const root = createRoot(host);
    await act(async () => root.render(node));
    return {
      host,
      done: async () => {
        await act(async () => root.unmount());
        host.remove();
      },
    };
  }

  function scope(error?: string): Scope {
    return {
      byMessage: new Map(),
      cursor: null,
      setCursor: () => {},
      flipped: new Set(),
      toggleFold: () => {},
      replying: null,
      setReplying: () => {},
      partDraft: null,
      setPartDraft: () => {},
      partAnchor: (part) => ({ message: part }),
      partPlaceholder: "",
      pendingById: new Map([
        [
          "q1",
          {
            id: "q1",
            sessionId: thread.sessionId,
            replyTo: thread.id,
            kind: "discussion",
            anchor: thread.anchor,
            text: "Thanks",
            at,
            queued: true,
            ...(error ? { error } : {}),
          },
        ],
      ]),
      write: async () => true,
      send: async () => true,
      box: () => ({}),
      onLeave: () => {},
    };
  }

  test("a queued reply is marked Queued in its thread, then says why it was not sent", async () => {
    const queued = await draw(
      <MessageThread thread={thread} scope={scope()} />,
    );
    try {
      const mark = queued.host.querySelector(".chat-thread-pending");
      expect(mark?.textContent).toBe("Queued: sent when the desktop is back");
      expect(mark?.classList.contains("is-failed")).toBe(false);
    } finally {
      await queued.done();
    }
    const refused = await draw(
      <MessageThread
        thread={thread}
        scope={scope("The thread was resolved on the desktop meanwhile")}
      />,
    );
    try {
      expect(
        refused.host.querySelector(".chat-thread-pending")?.textContent,
      ).toBe("Not sent: The thread was resolved on the desktop meanwhile");
    } finally {
      await refused.done();
    }
  });

  test("a review's bar says Queued, and Send anyway once refused", async () => {
    const queued = await draw(
      <PendingStatus
        error={undefined}
        queued
        onRetry={() => {}}
        onDiscard={() => {}}
      />,
    );
    try {
      expect(queued.host.textContent).toBe(
        "Queued: sent when the desktop is back",
      );
    } finally {
      await queued.done();
    }
    let retried = 0;
    const refused = await draw(
      <PendingStatus
        error="gone"
        queued
        onRetry={() => retried++}
        onDiscard={() => {}}
      />,
    );
    try {
      expect(refused.host.textContent).toContain("Not sent: gone");
      const send = [...refused.host.querySelectorAll("button")].find(
        (button) => button.textContent === "Send anyway",
      );
      await act(async () => send!.click());
      expect(retried).toBe(1);
    } finally {
      await refused.done();
    }
  });

  test("a view drawn from the node's copy says how old it is, only then", async () => {
    const copyAt = new Date(2026, 11, 3, 14, 2).getTime();
    let state: unknown = {
      home: "https://home.example",
      connectionId: "local",
      reach: "unreachable",
      offline: true,
      copy: {
        copyAt,
        queued: 0,
        attention: 0,
        views: { "bridge.work.board": copyAt },
      },
    };
    Object.defineProperty(bridge, "nodeHome", {
      configurable: true,
      get: () => state,
    });
    const drawn = await draw(
      <>
        <CopyAge methods={["bridge.work.board"]} />
        <CopyAge methods={["review.get"]} />
      </>,
    );
    try {
      const ages = drawn.host.querySelectorAll(".node-copy-age");
      expect(ages).toHaveLength(1);
      expect(ages[0]!.textContent).toBe("Desktop's copy as of 12-03 14:02");
    } finally {
      await drawn.done();
    }
    state = { ...(state as object), offline: false };
    const online = await draw(<CopyAge methods={["bridge.work.board"]} />);
    try {
      expect(online.host.querySelector(".node-copy-age")).toBeNull();
    } finally {
      await online.done();
      delete (bridge as unknown as Record<string, unknown>).nodeHome;
    }
  });
}

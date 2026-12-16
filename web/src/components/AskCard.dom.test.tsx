import { expect, mock, test } from "bun:test";
import { inIsolatedChild } from "../testIsolated";

/**
 * An agent comment's question card (CommentAsk, drawn by every thread):
 * its question and answers as buttons, a tap posted as the user's reply in
 * the thread; answered, the buttons stay off with the one chosen
 * highlighted; the digits tap them from the keys.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "question cards on comments, in an isolated DOM runtime",
    "ROAMGATE_ASK_CARD_DOM_TEST",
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
  const { askAnswerKey, commentAskOf } = await import("./AskCard");
  type Scope = Parameters<typeof MessageThread>[0]["scope"];
  type Thread = Parameters<typeof MessageThread>[0]["thread"];

  const at = "2026-12-01T10:00:00.000Z";
  const comment = (
    id: string,
    author: string,
    body: string,
    extra: Record<string, unknown> = {},
  ) => ({ id, author, body, createdAt: at, updatedAt: at, ...extra });
  const asking = comment("c000000000000002", "Claude", "Two ways to do it.", {
    ask: "Which one?",
    answers: ["Drop the check", "Keep it per call", "Something else"],
  });
  const thread = (comments: ReturnType<typeof comment>[]): Thread => ({
    id: "a000000000000001",
    sessionId: "r000000000000001",
    kind: "discussion",
    anchor: { path: "a.c", line: 3 },
    comments,
    resolved: false,
    createdAt: at,
    updatedAt: at,
  });
  const sends: Record<string, unknown>[] = [];
  let sent = true;
  const scope: Scope = {
    byMessage: new Map(),
    cursor: "m:c000000000000002",
    setCursor: () => {},
    flipped: new Set(),
    toggleFold: () => {},
    replying: null,
    setReplying: () => {},
    partDraft: null,
    setPartDraft: () => {},
    partAnchor: (part) => ({ message: part }),
    partPlaceholder: "Comment...",
    pendingById: new Map(),
    write: async () => true,
    send: async (next) => {
      sends.push(next);
      return sent;
    },
    box: () => ({}),
    onLeave: () => {},
  };
  const host = document.createElement("div");
  document.body.appendChild(host);
  const root = createRoot(host);
  const draw = (shown: Thread) =>
    act(async () =>
      root.render(<MessageThread thread={shown} scope={scope} />),
    );
  const buttons = () => [
    ...host.querySelectorAll<HTMLButtonElement>(".ask-card-answer"),
  ];

  test("the card's state comes from the thread: answered once the user wrote after it, chosen when their reply is an answer", () => {
    const asked = thread([comment("c1", "you", "Too complex"), asking]);
    expect(commentAskOf(asked, 1)).toEqual({
      ask: "Which one?",
      answers: ["Drop the check", "Keep it per call"],
      answered: false,
      chosen: null,
    });
    expect(commentAskOf(asked, 0)).toBeNull();
    const tapped = thread([asking, comment("c3", "you", " keep it per call ")]);
    expect(commentAskOf(tapped, 0)).toMatchObject({
      answered: true,
      chosen: "Keep it per call",
    });
    const written = thread([asking, comment("c3", "you", "Neither")]);
    expect(commentAskOf(written, 0)).toMatchObject({
      answered: true,
      chosen: null,
    });
    // The agent's own next comment does not answer it.
    const again = thread([asking, comment("c3", "Claude", "Also...")]);
    expect(commentAskOf(again, 0)?.answered).toBe(false);
  });

  test("a tap posts the answer as the user's reply in the thread; answered, the buttons stay off with the chosen one highlighted", async () => {
    await draw(thread([comment("c000000000000001", "you", "Hm"), asking]));
    const card = host.querySelector<HTMLElement>(
      '[data-ask-comment="c000000000000002"]',
    )!;
    expect(card.querySelector(".ask-card-text")?.textContent).toBe(
      "Question: Which one?",
    );
    // No "Something else": the thread's Reply is that.
    expect(buttons().map((each) => each.textContent)).toEqual([
      "1Drop the check",
      "2Keep it per call",
    ]);
    // Under the agent's comment, in its message.
    expect(card.closest(".chat-thread-message")?.className).toContain(
      "from-agent",
    );
    await act(async () => buttons()[1]!.click());
    expect(sends).toHaveLength(1);
    expect(sends[0]).toMatchObject({
      replyTo: "a000000000000001",
      kind: "discussion",
      text: "Keep it per call",
    });
    expect(String(sends[0]?.id)).toMatch(/^[0-9a-f]{16}$/);
    await draw(
      thread([
        comment("c000000000000001", "you", "Hm"),
        asking,
        comment("c000000000000003", "you", "Keep it per call"),
      ]),
    );
    expect(buttons().every((each) => each.disabled)).toBe(true);
    expect(
      buttons()
        .filter((each) => each.classList.contains("is-sent"))
        .map((each) => each.textContent),
    ).toEqual(["Keep it per call"]);
    // Answered, the digits are not said any more.
    expect(host.querySelector(".ask-card-key")).toBeNull();
  });

  test("a tap the server refused says so and leaves the answers on", async () => {
    sends.length = 0;
    sent = false;
    await draw(thread([asking]));
    await act(async () => buttons()[0]!.click());
    expect(sends).toHaveLength(1);
    expect(host.querySelector(".ask-card-status")?.textContent).toBe(
      "Not sent: try again",
    );
    expect(buttons().some((each) => each.disabled)).toBe(false);
    sent = true;
  });

  test("a digit where the keys are in the thread taps that answer, not past the answers nor once answered", async () => {
    sends.length = 0;
    await draw(thread([asking]));
    const stop = host.querySelector<HTMLElement>(
      '[data-chat-stop="m:c000000000000002"]',
    );
    expect(askAnswerKey(stop, "3")).toBe(false);
    expect(askAnswerKey(stop, "j")).toBe(false);
    expect(askAnswerKey(null, "1")).toBe(false);
    await act(async () => {
      expect(askAnswerKey(stop, "1")).toBe(true);
    });
    expect(sends.map((each) => each.text)).toEqual(["Drop the check"]);
    await draw(
      thread([asking, comment("c000000000000003", "you", "Drop the check")]),
    );
    expect(
      askAnswerKey(
        host.querySelector('[data-chat-stop="m:c000000000000002"]'),
        "2",
      ),
    ).toBe(false);
  });
}

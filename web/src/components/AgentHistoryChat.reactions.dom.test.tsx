import { expect, test } from "bun:test";
import * as React from "react";

if (process.env.ROAMGATE_CHAT_REACTIONS_DOM_TEST !== "1") {
  test("chat reactions run in an isolated DOM runtime", async () => {
    const child = Bun.spawn([process.execPath, "test", import.meta.path], {
      env: { ...process.env, ROAMGATE_CHAT_REACTIONS_DOM_TEST: "1" },
      stdout: "pipe",
      stderr: "pipe",
    });
    const [stdout, stderr, code] = await Promise.all([
      new Response(child.stdout).text(),
      new Response(child.stderr).text(),
      child.exited,
    ]);
    if (code !== 0) throw new Error(`${stdout}\n${stderr}`);
    expect(code).toBe(0);
  }, 30_000);
} else {
  const { Window } = await import("happy-dom");
  const browser = new Window({ url: "http://localhost/" });
  for (const [key, value] of Object.entries({
    window: browser,
    document: browser.document,
    navigator: browser.navigator,
    HTMLElement: browser.HTMLElement,
    HTMLDialogElement: browser.HTMLDialogElement,
    Element: browser.Element,
    Node: browser.Node,
    DOMParser: browser.DOMParser,
    NodeFilter: browser.NodeFilter,
    ResizeObserver: browser.ResizeObserver,
    Event: browser.Event,
    MouseEvent: browser.MouseEvent,
    PointerEvent: browser.PointerEvent,
    KeyboardEvent: browser.KeyboardEvent,
    matchMedia: () => ({ matches: false }),
    requestAnimationFrame: (callback: FrameRequestCallback) =>
      setTimeout(() => callback(0), 0),
    cancelAnimationFrame: (id: number) => clearTimeout(id),
    IS_REACT_ACT_ENVIRONMENT: true,
  }))
    Object.defineProperty(globalThis, key, {
      value,
      configurable: true,
      writable: true,
    });

  type Entry = import("./agentHistory").HistoryEntry;
  const at = "2026-01-01T00:00:00Z";
  const entries: Entry[] = [
    { id: "u1", role: "user", kind: "message", text: "Fix it", sent_at: at },
    {
      id: "a1",
      role: "assistant",
      kind: "message",
      text: "Fixed the flaky test",
      sent_at: at,
    },
    {
      id: "live:m1:0",
      role: "assistant",
      kind: "message",
      text: "Still writing",
      sent_at: at,
    },
  ];

  async function render(
    reactions: ReadonlyMap<string, readonly string[]>,
    onReact?: (entry: Entry, emoji: string, on: boolean) => void,
  ) {
    const { AgentHistoryChat } = await import("./AgentHistoryChat");
    const { groupHistoryChatItems } = await import("./agentHistoryView");
    const { createRoot } = await import("react-dom/client");
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    await React.act(async () =>
      root.render(
        <AgentHistoryChat
          items={groupHistoryChatItems(entries)}
          listRef={React.createRef<HTMLDivElement>()}
          contentRef={React.createRef<HTMLDivElement>()}
          onOpen={() => {}}
          reactions={reactions}
          onReact={onReact}
        />,
      ),
    );
    const bubble = (id: string) =>
      container.querySelector<HTMLElement>(`[data-entry-id="${id}"]`)!;
    return { container, root, bubble };
  }

  test("a message takes a reaction from its button, and shows it on its corner", async () => {
    const calls: [string, string, boolean][] = [];
    const { bubble, root } = await render(
      new Map([["a1", ["🎉"]]]),
      (e, emoji, on) => calls.push([e.id, emoji, on]),
    );
    // The reaction already on it, as a chip; a tap on it takes it back.
    const chip =
      bubble("a1").querySelector<HTMLButtonElement>(".chat-reaction")!;
    expect(chip.textContent).toBe("🎉");
    await React.act(async () => chip.click());
    expect(calls).toEqual([["a1", "🎉", false]]);
    // The button opens the emojis; picking one puts it on.
    const open = bubble("a1").querySelector<HTMLButtonElement>(
      ".agent-history-chat-react",
    )!;
    await React.act(async () => open.click());
    const picker = bubble("a1").querySelector(".chat-reaction-picker")!;
    expect(picker).not.toBeNull();
    const thumbs = [
      ...picker.querySelectorAll<HTMLButtonElement>(".chat-reaction-pick"),
    ].find((each) => each.textContent === "👍")!;
    await React.act(async () => thumbs.click());
    expect(calls[calls.length - 1]).toEqual(["a1", "👍", true]);
    // Picked, it closes.
    expect(bubble("a1").querySelector(".chat-reaction-picker")).toBeNull();
    // The user's own messages take them too.
    expect(
      bubble("u1").querySelector(".agent-history-chat-react"),
    ).not.toBeNull();
    await React.act(async () => root.unmount());
  });

  test("an emoji already on the message is taken back from the picker, and more are a tap away", async () => {
    const calls: [string, string, boolean][] = [];
    const { bubble, root } = await render(
      new Map([["a1", ["👍"]]]),
      (e, emoji, on) => calls.push([e.id, emoji, on]),
    );
    await React.act(async () =>
      bubble("a1")
        .querySelector<HTMLButtonElement>(".agent-history-chat-react")!
        .click(),
    );
    const picker = bubble("a1").querySelector(".chat-reaction-picker")!;
    const more = picker.querySelector<HTMLButtonElement>(".is-more")!;
    await React.act(async () => more.click());
    expect(picker.querySelector(".chat-reaction-picker-grid")).not.toBeNull();
    const chosen = picker.querySelector<HTMLButtonElement>(
      '.chat-reaction-pick[aria-pressed="true"]',
    )!;
    expect(chosen.textContent).toBe("👍");
    await React.act(async () => chosen.click());
    expect(calls).toEqual([["a1", "👍", false]]);
    await React.act(async () => root.unmount());
  });

  test("a finger resting on a message opens its reactions; a message still written takes none", async () => {
    const { bubble, root } = await render(new Map(), () => {});
    const target = bubble("a1").querySelector<HTMLElement>(
      ".agent-history-chat-bubble",
    )!;
    await React.act(async () => {
      target.dispatchEvent(
        new PointerEvent("pointerdown", {
          bubbles: true,
          pointerType: "touch",
          clientX: 10,
          clientY: 10,
        }),
      );
      await new Promise((resolve) => setTimeout(resolve, 520));
    });
    expect(bubble("a1").querySelector(".chat-reaction-picker")).not.toBeNull();
    // A message still being written keeps no reaction yet.
    expect(
      bubble("live:m1:0").querySelector(".agent-history-chat-react"),
    ).toBeNull();
    await React.act(async () => root.unmount());
  });

  test("without a way to react (not this conversation's owner) the chips show and nothing opens", async () => {
    const { bubble, root } = await render(new Map([["a1", ["❤️"]]]));
    const chip =
      bubble("a1").querySelector<HTMLButtonElement>(".chat-reaction")!;
    expect(chip.disabled).toBe(true);
    expect(bubble("a1").querySelector(".agent-history-chat-react")).toBeNull();
    await React.act(async () => root.unmount());
  });
}

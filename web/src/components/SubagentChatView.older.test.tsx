import { expect, mock, test } from "bun:test";
import * as React from "react";
import type { AgentTask } from "../agentTasks";
import type { Pane } from "../types";

if (process.env.ROAMGATE_SUBAGENT_OLDER_DOM_TEST !== "1") {
  test("loading a subagent's earlier messages in an isolated DOM runtime", async () => {
    const child = Bun.spawn([process.execPath, "test", import.meta.path], {
      env: { ...process.env, ROAMGATE_SUBAGENT_OLDER_DOM_TEST: "1" },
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
  test("scrolling to the top of a subagent's chat reads its earlier messages back to its prompt", async () => {
    const { Window } = await import("happy-dom");
    const browser = new Window({ url: "http://localhost/" });
    for (const [key, value] of Object.entries({
      window: browser,
      document: browser.document,
      navigator: browser.navigator,
      localStorage: browser.localStorage,
      sessionStorage: browser.sessionStorage,
      MutationObserver: browser.MutationObserver,
      HTMLElement: browser.HTMLElement,
      HTMLTextAreaElement: browser.HTMLTextAreaElement,
      Element: browser.Element,
      Node: browser.Node,
      DOMParser: browser.DOMParser,
      NodeFilter: browser.NodeFilter,
      ResizeObserver: browser.ResizeObserver,
      Event: browser.Event,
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
    browser.HTMLElement.prototype.scrollIntoView = () => {};
    const message = (n: number) => ({
      id: `m${n}`,
      role: n % 2 ? "assistant" : "user",
      kind: "message",
      text: n === 0 ? "The task prompt" : `message number ${n}`,
      sent_at: "2026-12-06T00:00:00Z",
    });
    const range = (from: number, to: number) =>
      Array.from({ length: to - from }, (_, index) => message(from + index));
    const calls: Record<string, unknown>[] = [];
    // The subagent's last page, and whether there is more before it.
    let last = { entries: range(100, 120), has_more: true };
    const client = {
      connectionId: "conn-1",
      isCurrent: () => true,
      call: async (method: string, params: Record<string, unknown>) => {
        if (method !== "agent_task.get") return {};
        calls.push(params);
        const task = {
          id: params.task_id,
          kind: "agent",
          title: "Rhythm tests",
          status: "completed",
          agentId: "a1",
        };
        if (params.before_id === undefined) return { task, ...last };
        // m100 is the last page's first entry; m50 the first older page's.
        return params.before_id === "m100"
          ? { task, entries: range(50, 100), has_more: true }
          : { task, entries: range(0, 50), has_more: false };
      },
    };
    mock.module("../useConnectionClient", () => ({
      useConnectionClient: () => client,
      useConnectionReady: () => true,
      connectionClientScopeKey: () => "test",
    }));
    const { initializeLayoutPreferences } = await import(
      "../layoutPreferences"
    );
    initializeLayoutPreferences();
    const { SubagentChatView } = await import("./SubagentChatView");
    const { createRoot } = await import("react-dom/client");
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const pane: Pane = {
      pane_id: "pane-one",
      terminal_id: "term-one",
      workspace_id: "workspace",
      tab_id: "tab",
      agent: "claude",
      agent_status: "idle",
      focused: true,
      revision: 1,
    };
    const task = (id: string): AgentTask => ({
      id,
      kind: "agent",
      title: "Rhythm tests",
      status: "completed",
      agentId: "a1",
    });
    const settle = () =>
      React.act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 20));
      });
    const bubbles = () =>
      [
        ...container.querySelectorAll<HTMLElement>(
          ".agent-history-chat-content > [data-bubble-id]",
        ),
      ].map((bubble) => bubble.dataset.bubbleId);
    const scrollToTop = async () => {
      const list = container.querySelector<HTMLElement>(".agent-history-chat")!;
      Object.defineProperty(list, "clientHeight", {
        configurable: true,
        get: () => 400,
      });
      await React.act(async () => {
        list.scrollTop = 0;
        list.dispatchEvent(new window.Event("scroll"));
      });
      await settle();
    };
    const show = (id: string) =>
      React.act(async () => {
        root.render(
          <SubagentChatView
            pane={pane}
            task={task(id)}
            parentTitle="tk-rhythm"
            mobile
            showHeader={false}
            onClose={() => {}}
          />,
        );
      });
    try {
      await show("toolu_long");
      await settle();
      // It opens fast on the last page; nothing older is read before the
      // reader scrolls up.
      expect(calls).toHaveLength(1);
      expect(calls[0]).toMatchObject({
        pane_id: "pane-one",
        agent: "claude",
        task_id: "toolu_long",
      });
      expect(calls[0]!.before_id).toBeUndefined();
      expect(bubbles()).toEqual(range(100, 120).map((entry) => entry.id));
      expect(container.textContent).not.toContain(
        "Beginning of the conversation",
      );

      await scrollToTop();
      expect(calls).toHaveLength(2);
      expect(calls[1]).toMatchObject({
        task_id: "toolu_long",
        before_id: "m100",
        limit: 50,
      });
      expect(bubbles()).toEqual(range(50, 120).map((entry) => entry.id));
      expect(container.textContent).not.toContain(
        "Beginning of the conversation",
      );

      // The last page back: the task's prompt, and the chat says it starts
      // there.
      await scrollToTop();
      expect(calls).toHaveLength(3);
      expect(calls[2]!.before_id).toBe("m50");
      expect(bubbles()).toEqual(range(0, 120).map((entry) => entry.id));
      expect(container.textContent).toContain("The task prompt");
      expect(container.textContent).toContain("Beginning of the conversation");

      // Nothing more to read: scrolling up again asks nothing.
      await scrollToTop();
      expect(calls).toHaveLength(3);

      // Another subagent, whose whole conversation fits its last page:
      // what was read for the first is gone, and nothing older is asked.
      calls.length = 0;
      last = { entries: range(0, 10), has_more: false };
      await show("toolu_short");
      await settle();
      expect(bubbles()).toEqual(range(0, 10).map((entry) => entry.id));
      expect(container.textContent).toContain("Beginning of the conversation");
      await scrollToTop();
      expect(calls).toHaveLength(1);
    } finally {
      await React.act(async () => root.unmount());
      await browser.happyDOM.close();
    }
  });
}

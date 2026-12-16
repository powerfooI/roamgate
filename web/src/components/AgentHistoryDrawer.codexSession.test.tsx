import { expect, mock, test } from "bun:test";
import * as React from "react";
import type { Pane } from "../types";

// A Codex pane whose session Herdr never got: the chat names what it sent
// in its history reads (the server finds the session by it), and past a
// while says why the message is not seen instead of waiting on.
if (process.env.ROAMGATE_CODEX_SESSION_DOM_TEST !== "1") {
  test("codex session chat in an isolated DOM runtime", async () => {
    const child = Bun.spawn([process.execPath, "test", import.meta.path], {
      env: { ...process.env, ROAMGATE_CODEX_SESSION_DOM_TEST: "1" },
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
  }, 15_000);
} else {
  const { Window } = await import("happy-dom");
  const browser = new Window({ url: "http://localhost/" });
  for (const [key, value] of Object.entries({
    window: browser,
    document: browser.document,
    navigator: browser.navigator,
    localStorage: browser.localStorage,
    sessionStorage: browser.sessionStorage,
    HTMLElement: browser.HTMLElement,
    Element: browser.Element,
    Node: browser.Node,
    DOMParser: browser.DOMParser,
    NodeFilter: browser.NodeFilter,
    ResizeObserver: browser.ResizeObserver,
    MutationObserver: browser.MutationObserver,
    Event: browser.Event,
    matchMedia: () => ({ matches: false }),
    HTMLTextAreaElement: browser.HTMLTextAreaElement,
    KeyboardEvent: browser.KeyboardEvent,
    requestAnimationFrame: (callback: FrameRequestCallback) =>
      setTimeout(() => callback(0), 0),
    IS_REACT_ACT_ENVIRONMENT: true,
  }))
    Object.defineProperty(globalThis, key, {
      value,
      configurable: true,
      writable: true,
    });
  const detail =
    "Herdr has not received this pane's Codex session. Install the Codex integration on the agent's machine and run Codex with --no-daemon so session hooks use this pane's environment.";
  const historyReads: Record<string, unknown>[] = [];
  const typed: unknown[] = [];
  const missing = {
    status: "missing_session",
    detail,
    command: "herdr integration install codex",
    agent: "codex",
    pane_id: "pane-codex",
    session: null,
    file: null,
    path: "",
    updated_at: "1970-01-01T00:00:00.000Z",
  };
  const client = {
    connectionId: "conn",
    generation: 1,
    isCurrent: () => true,
    call: async (method: string, params?: Record<string, unknown>) => {
      if (method === "agent_history.get") {
        historyReads.push(params ?? {});
        return {
          ...missing,
          history_version: 2,
          mode: "snapshot",
          cursor: { epoch: "e", revision: 1 },
          window_limit: 200,
          entries: [],
        };
      }
      if (method === "agent_session.get")
        return {
          ...missing,
          stats: { turns: 0, records: 0, token_usage: null },
          title: null,
          text: null,
          truncated: false,
          trajectory: null,
        };
      if (method === "pane.send_input") {
        typed.push(params);
        return { ok: true };
      }
      if (method.startsWith("agent_")) return {};
      return Promise.reject(new Error(`unexpected ${method}`));
    },
  };
  mock.module("../useConnectionClient", () => ({
    useConnectionClient: () => client,
    useConnectionReady: () => true,
    connectionClientScopeKey: () => "test",
  }));
  browser.localStorage.setItem("vimKeys", "false");
  const { initializeLayoutPreferences } = await import("../layoutPreferences");
  initializeLayoutPreferences();
  const { AgentHistoryDrawer } = await import("./AgentHistoryDrawer");
  const { createRoot } = await import("react-dom/client");
  const pane: Pane = {
    pane_id: "pane-codex",
    terminal_id: "term-codex",
    workspace_id: "workspace",
    tab_id: "tab",
    agent: "codex",
    agent_status: "working",
    focused: true,
    revision: 1,
  };

  test("a message sent to a Codex pane with no known session is named in history reads, then said not seen", async () => {
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const realNow = Date.now;
    let skew = 0;
    Date.now = () => realNow() + skew;
    const render = () =>
      React.act(async () => {
        root.render(
          <AgentHistoryDrawer
            pane={pane}
            open
            embedded
            paneChat={{
              onKeys: () => {},
              onShowTerminal: () => {},
              readScreen: () => [],
            }}
            onOpenChange={() => {}}
          />,
        );
        await new Promise((resolve) => setTimeout(resolve, 20));
      });
    try {
      await render();
      expect(historyReads[historyReads.length - 1]?.awaiting).toBeUndefined();
      const box = container.querySelector("textarea")!;
      await React.act(async () => {
        Object.getOwnPropertyDescriptor(
          browser.HTMLTextAreaElement.prototype,
          "value",
        )!.set!.call(box, "Hello");
        box.dispatchEvent(new window.Event("input", { bubbles: true }));
      });
      await React.act(async () => {
        box.dispatchEvent(
          new window.KeyboardEvent("keydown", {
            key: "Enter",
            bubbles: true,
            cancelable: true,
          }),
        );
        // The read a send asks for, a second later.
        await new Promise((resolve) => setTimeout(resolve, 1200));
      });
      expect(typed).toHaveLength(1);
      const awaiting = historyReads[historyReads.length - 1]?.awaiting as
        | { text: string; sent_at_ms: number }[]
        | undefined;
      expect(awaiting?.map((each) => each.text)).toEqual(["Hello"]);
      expect(typeof awaiting?.[0]?.sent_at_ms).toBe("number");
      // On its way, Codex said working.
      expect(container.textContent).toContain("On its way");
      expect(container.textContent).not.toContain(
        "The agent's session is not known",
      );
      // Still unseen past a while: why, and what to do, instead.
      skew = 25_000;
      await render();
      expect(container.textContent).toContain("Sent, not seen");
      expect(container.textContent).toContain(
        "The agent's session is not known",
      );
      expect(container.textContent).toContain(detail);
      expect(container.textContent).toContain(
        "herdr integration install codex",
      );
      expect(container.textContent).not.toContain("Working...");
    } finally {
      Date.now = realNow;
      await React.act(async () => root.unmount());
      container.remove();
    }
  });
}

import { expect, mock, test } from "bun:test";
import * as React from "react";
import type { Pane } from "../types";
import { inIsolatedChild } from "../testIsolated";

// A phone's chat header row: the session's name, its state, its subagents'
// switcher, the account's 5h % and More; the model, Work and Suspend are
// in More. A desktop's row keeps them all.
if (
  inIsolatedChild(
    import.meta.path,
    "the chat header row on a phone and a desktop, in an isolated DOM runtime",
    "ROAMGATE_CHAT_HEADER_PHONE_DOM_TEST",
    30_000,
  )
) {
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
    MouseEvent: browser.MouseEvent,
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
  const now = Date.now();
  const iso = (offset: number) => new Date(now + offset).toISOString();
  let tasks: Record<string, unknown>[] = [];
  const subagents = [
    ["tricks", "running"],
    ["salute", "running"],
    ["landing", "completed"],
    ["physics", "completed"],
    ["sounds", "completed"],
    ["menus", "failed"],
  ].map(([name, status], index) => ({
    id: `sub-${index}`,
    kind: "agent",
    title: `Subagent ${name}`,
    name,
    status,
    startedAt: iso(-200_000),
    ...(status === "running" ? {} : { endedAt: iso(-60_000) }),
  }));
  const { profileMenuFixture } = await import("../usageViewFixture");
  const { data } = profileMenuFixture(now);
  const profile = {
    ...data,
    session_id: "s1",
    profile: "Claude",
    model: "claude-opus-5-5",
  };
  const client = {
    connectionId: "conn",
    generation: 1,
    serverRuntimeGeneration: 1,
    isCurrent: () => true,
    acceptsServerGeneration: () => true,
    call: async (method: string) => {
      if (method === "agent_tasks.get")
        return { tasks, running_now: [], session: "s1" };
      if (method === "agent_profile.get") return profile;
      if (!method.startsWith("agent_")) throw new Error("no");
      if (method === "agent_session.get")
        return { status: "ok", stats: {}, session: { value: "s1" } };
      return {
        status: "ok",
        agent: "claude",
        pane_id: "pane-one",
        workspace_id: "workspace",
        tab_id: "tab",
        path: "/sessions/s1.jsonl",
        updated_at: "2026-01-01T00:00:00Z",
        history_version: 2,
        mode: "snapshot",
        cursor: { epoch: "e", revision: 1 },
        window_limit: 200,
        session: { title: process.env.TOPBAR_TITLE ?? "Gym trick controls" },
        entries: [
          {
            id: "m1",
            role: "user",
            kind: "message",
            text: "Run the tests",
            sent_at: "2026-01-01T00:00:00Z",
          },
        ],
      };
    },
  };
  mock.module("../useConnectionClient", () => ({
    useConnectionClient: () => client,
    useLiveConnectionClient: () => client,
    useConnectionReady: () => true,
    connectionClientScopeKey: () => "test",
  }));
  const work = await import("../work");
  mock.module("../work", () => ({ ...work, useWorkOwnedCount: () => 11 }));
  const { store } = await import("../store");
  const base = store.get();
  const fake = {
    ...base,
    activeConnectionId: "conn",
    workspaces: [
      {
        workspace_id: "workspace",
        number: 1,
        label: "gym-trick-controls",
        focused: true,
        pane_count: 1,
        tab_count: 1,
      },
    ],
  } as never;
  store.get = () => fake;
  browser.localStorage.setItem("vimKeys", "false");
  const { initializeLayoutPreferences, updateLayoutPreferences } = await import(
    "../layoutPreferences"
  );
  initializeLayoutPreferences();
  const { setSessionAccountsForTest } = await import("../sessionAccounts");
  setSessionAccountsForTest({
    panes: [
      {
        connection_id: "conn",
        pane_id: "pane-one",
        session_id: "s1",
        agent: "claude",
        account: "work",
        via: "clauth",
      },
    ],
  });
  const { resetAccountUsageForTests } = await import("../accountUsage");
  resetAccountUsageForTests(profileMenuFixture(now).board);
  const { AgentHistoryDrawer } = await import("./AgentHistoryDrawer");
  const { createRoot } = await import("react-dom/client");
  const pane: Pane = {
    pane_id: "pane-one",
    terminal_id: "term-one",
    workspace_id: "workspace",
    tab_id: "tab",
    agent: "claude",
    agent_status: "working",
    focused: true,
    revision: 1,
  };

  const render = async (phone: boolean, withSubs: boolean) => {
    tasks = withSubs ? subagents : [];
    await React.act(async () =>
      updateLayoutPreferences({ mode: phone ? "mobile" : "desktop" }),
    );
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    await React.act(async () => {
      root.render(
        <AgentHistoryDrawer
          pane={pane}
          open
          paneChat={{
            onShowTerminal: () => {},
            onSuspend: () => {},
            onKeys: () => {},
            readScreen: () => [],
            modeBound: true,
            conversation: {
              state: {
                pane_id: "pane-one",
                owner: "conversation",
                phase: "conversation",
                session_id: "s1",
                cwd: "/repo",
                status: "running",
                tools_running: false,
                activity: null,
                queue: [],
                interrupted: null,
              },
              live: { items: [], endedAt: null },
              refusal: null,
              handing: null,
              departing: [],
            } as never,
          }}
          onOpenChange={() => {}}
        />,
      );
      await new Promise((resolve) => setTimeout(resolve, 150));
    });
    await React.act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 100));
    });
    const head = container.querySelector<HTMLElement>(
      ".agent-history-drawer-head",
    )!;
    return {
      head,
      done: async () => {
        await React.act(async () => root.unmount());
        container.remove();
      },
    };
  };

  test("a phone's row: name, subagents, 5h %, and More for the rest", async () => {
    const { head, done } = await render(true, true);
    try {
      // The subagents' switcher: the name and "2/6", opening the sheet.
      const switcher = head.querySelector<HTMLButtonElement>(
        ".subagent-switcher.is-parent",
      )!;
      expect(switcher.textContent).toContain("gym-trick-controls");
      expect(
        switcher.querySelector(".subagent-switcher-count")!.textContent,
      ).toBe("2/6");
      await React.act(async () => switcher.click());
      expect(
        document.querySelector('.subagent-sheet[aria-label="Subagents"]'),
      ).not.toBeNull();

      // The account: the gauge and its 5h %, no name.
      const chip = head.querySelector<HTMLButtonElement>(
        ".profile-chip.is-compact",
      )!;
      expect(chip.textContent).toBe("34%");
      expect(
        chip.querySelector(".profile-chip-usage")!.getAttribute("data-level"),
      ).toBe("ok");
      expect(chip.getAttribute("aria-label")).toContain("5h usage 34%");
      expect(chip.querySelector(".profile-chip-account")).toBeNull();

      // Out of the row: the model, Work, search, Suspend and Refresh.
      expect(head.querySelector(".agent-chat-model")).toBeNull();
      expect(head.querySelector(".agent-chat-work-count")).toBeNull();
      for (const label of [
        "Add to Work",
        "Search the conversation",
        "Suspend",
        "Refresh session",
      ])
        expect(head.querySelector(`button[aria-label="${label}"]`)).toBeNull();

      // More has them, with the model in its header.
      const more = head.querySelector<HTMLButtonElement>(".agent-chat-more")!;
      await React.act(async () => more.click());
      const menu = document.querySelector(".context-menu")!;
      expect(menu.querySelector(".context-menu-header")!.textContent).toContain(
        "Model: Opus 5.5",
      );
      const labels = [...menu.querySelectorAll(".context-menu-item")].map(
        (item) => item.textContent,
      );
      expect(labels).toEqual([
        "Search the conversation",
        "Work items this session owns11 not done",
        "Add to Work",
        "Suspend to the shellfg brings it back",
        "Refresh",
      ]);
      await React.act(async () =>
        menu.querySelector<HTMLButtonElement>(".context-menu-item")!.click(),
      );
      expect(document.querySelector(".context-menu")).toBeNull();
    } finally {
      await done();
    }
  });

  test("a phone's row without subagents: the session's name, its state as a dot", async () => {
    const { head, done } = await render(true, false);
    try {
      expect(head.querySelector(".subagent-switcher")).toBeNull();
      expect(head.querySelector(".agent-chat-title")!.textContent).toBe(
        "gym-trick-controls",
      );
      const status = head.querySelector(".agent-history-status")!;
      expect(status.getAttribute("title")).toBeTruthy();
      expect(head.querySelector(".agent-chat-more")).not.toBeNull();
    } finally {
      await done();
    }
  });

  test("a desktop's row keeps the model, Work and its icons", async () => {
    const { head, done } = await render(false, true);
    try {
      expect(head.querySelector(".agent-chat-more")).toBeNull();
      // One chip: the model and the account (Claude left out); the agent,
      // the whole model and who chose the account in its title and menu.
      expect(head.querySelector(".agent-chat-model")).toBeNull();
      const chip = head.querySelector<HTMLButtonElement>(".profile-chip")!;
      expect(chip.querySelector(".profile-chip-account")!.textContent).toBe(
        "Opus 5.5 · work",
      );
      expect(chip.querySelector(".profile-chip-agent")).toBeNull();
      expect(chip.title).toContain("Model: claude-opus-5-5");
      expect(chip.title).toContain("Agent: Claude");
      expect(chip.hasAttribute("data-gives-way")).toBe(true);
      expect(head.querySelector(".agent-chat-work-count")!.textContent).toBe(
        "11 items",
      );
      for (const label of [
        "Add to Work",
        "Search the conversation",
        "Suspend",
        "Refresh session",
      ])
        expect(
          head.querySelector(`button[aria-label="${label}"]`),
        ).not.toBeNull();
    } finally {
      await done();
    }
  });
}

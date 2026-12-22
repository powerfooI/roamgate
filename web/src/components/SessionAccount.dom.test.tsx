import { inIsolatedChild } from "../testIsolated";
import { expect, test } from "bun:test";
import * as React from "react";

if (
  inIsolatedChild(
    import.meta.path,
    "the account a session runs on in an isolated browser runtime",
    "ROAMGATE_SESSION_ACCOUNT_DOM_TEST",
    30_000,
  )
) {
  const { Window } = await import("happy-dom");
  const browser = new Window({ url: "http://localhost/" });
  for (const [key, value] of Object.entries({
    window: browser,
    document: browser.document,
    navigator: browser.navigator,
    HTMLElement: browser.HTMLElement,
    Element: browser.Element,
    Node: browser.Node,
    Event: browser.Event,
    MouseEvent: browser.MouseEvent,
    KeyboardEvent: browser.KeyboardEvent,
    localStorage: browser.localStorage,
    sessionStorage: browser.sessionStorage,
    ResizeObserver: class {
      observe() {}
      disconnect() {}
    },
    requestAnimationFrame: (callback: FrameRequestCallback) =>
      setTimeout(() => callback(Date.now()), 0),
    cancelAnimationFrame: (id: number) => clearTimeout(id),
    IS_REACT_ACT_ENVIRONMENT: true,
  }))
    Object.defineProperty(globalThis, key, {
      value,
      configurable: true,
      writable: true,
    });
  const { ProfileChip, profileMenu } = await import("./ProfileChip");
  const { AgentRow } = await import("./WorkspaceAgentRows");
  const { profileMenuFixture } = await import("../usageViewFixture");
  const { setSessionAccountsForTest, sessionAccountOf, parseSessionAccounts } =
    await import("../sessionAccounts");
  const { createRoot } = await import("react-dom/client");

  const SESSION = "11111111-2222-4333-8444-555555555555";
  const accounts = {
    panes: [
      {
        connection_id: "local",
        pane_id: "p1",
        session_id: SESSION,
        agent: "claude",
        account: "work",
        via: "clauth",
      },
    ],
  };
  const { data } = profileMenuFixture(Date.parse("2026-11-27T12:00:00Z"));
  // A session that chose nothing: Claude, on the normal configuration.
  const plain = { ...data, profile: "Claude" };
  const client = {
    connectionId: "local",
    generation: 1,
    serverRuntimeGeneration: 1,
    isCurrent: () => true,
    acceptsServerGeneration: () => true,
    call: async () => plain,
  } as unknown as Parameters<typeof ProfileChip>[0]["client"];

  const render = async (node: React.ReactNode) => {
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    await React.act(async () => {
      root.render(node);
    });
    return { container, root };
  };

  test("the chip, the menu header and the agent list say the account the session runs on", async () => {
    await React.act(async () => setSessionAccountsForTest(accounts));
    // The chip: "work", Claude left out (the agent and who chose the
    // account are in its title and the menu).
    const chip = await render(
      <ProfileChip client={client} paneId="p1" enabled agentStatus="idle" />,
    );
    try {
      await React.act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 10));
      });
      const button = chip.container.querySelector(".profile-chip")!;
      expect(button.querySelector(".profile-chip-account")!.textContent).toBe(
        "work",
      );
      expect(button.querySelector(".profile-chip-agent")).toBeNull();
      expect(button.getAttribute("title")).toContain("Agent: Claude");
      expect(button.getAttribute("title")).toContain(
        "Runs on your normal configuration, which clauth runs on work now",
      );
    } finally {
      await React.act(async () => chip.root.unmount());
      chip.container.remove();
    }

    // The menu header: "Claude Code on work (chosen by clauth)", with work's bars.
    const board = profileMenuFixture(Date.parse("2026-11-27T12:00:00Z")).board;
    const { header } = profileMenu({
      data: plain,
      current: "Claude",
      usage: "",
      account: sessionAccountOf(parseSessionAccounts(accounts), "local", "p1"),
      limitResets: null,
      switching: false,
      board,
      close: () => {},
      actions: {
        retry: () => {},
        run: () => {},
        pin: () => {},
        move: () => {},
        openUsage: () => {},
        signIn: () => {},
      },
      now: new Date("2026-11-27T12:00:00Z"),
    });
    expect(header.title).toBe("Running now");
    expect(header.subtitle).toBe("Claude Code on work (chosen by clauth)");
    expect(header.extra).toBeTruthy();

    // An agent list row: a small tag with the account.
    const row = await render(
      <AgentRow
        pane={
          {
            pane_id: "p1",
            workspace_id: "w1",
            tab_id: "t1",
            agent: "claude",
            agent_status: "idle",
            cwd: "/work",
          } as never
        }
        selected={false}
        showPaneId={false}
        variant="standalone"
        connectionId="local"
      />,
    );
    try {
      const tag = row.container.querySelector(".agent-account-tag")!;
      expect(tag.textContent).toBe("work (clauth)");
      expect(tag.getAttribute("title")).toContain("clauth runs on work now");
    } finally {
      await React.act(async () => row.root.unmount());
      row.container.remove();
    }
  });

  const chipAndHeader = async (
    entry: Record<string, unknown>,
    session: Record<string, unknown>,
  ) => {
    const board = profileMenuFixture(Date.parse("2026-11-27T12:00:00Z")).board;
    const panes = {
      panes: [
        { connection_id: "local", pane_id: "p9", session_id: "s9", ...entry },
      ],
    };
    await React.act(async () => setSessionAccountsForTest(panes));
    const sessionClient = {
      ...(client as object),
      call: async () => session,
    } as unknown as typeof client;
    const chip = await render(
      <ProfileChip
        client={sessionClient}
        paneId="p9"
        enabled
        agentStatus="idle"
      />,
    );
    await React.act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 10));
    });
    const text =
      chip.container.querySelector(".profile-chip-account")?.textContent ?? "";
    await React.act(async () => chip.root.unmount());
    chip.container.remove();
    const { header } = profileMenu({
      data: session as never,
      current: (session.profile as string) ?? "Claude",
      usage: "",
      account: sessionAccountOf(parseSessionAccounts(panes), "local", "p9"),
      limitResets: null,
      switching: false,
      board,
      close: () => {},
      actions: {
        retry: () => {},
        run: () => {},
        pin: () => {},
        move: () => {},
        openUsage: () => {},
        signIn: () => {},
      },
      now: new Date("2026-11-27T12:00:00Z"),
    });
    return { chip: text, header };
  };

  test("the chip and the header say the agent the pane runs, never the profile's", async () => {
    // The user's own agy: just "Agy".
    const agy = await chipAndHeader(
      { agent: "agy", account: "Agy" },
      { ...data, profile: "Claude" },
    );
    expect(agy.chip).toBe("Agy");
    expect(agy.header.subtitle).toBe("Agy");

    // Codex on its account.
    const codex = await chipAndHeader(
      { agent: "codex", account: "codex" },
      { ...data, profile: "codex" },
    );
    expect(codex.chip).toBe("Codex");
    expect(codex.header.subtitle).toBe("Codex");
    const codexWork = await chipAndHeader(
      { agent: "codex", account: "codex-work" },
      { ...data, profile: "Claude" },
    );
    expect(codexWork.chip).toBe("Codex | codex-work");

    // Claude on its account, with its bars.
    const work = await chipAndHeader(
      { agent: "claude", account: "work" },
      { ...data, profile: "work" },
    );
    expect(work.chip).toBe("work");
    expect(work.header.subtitle).toBe("Claude Code on work");
    expect(work.header.extra).toBeTruthy();

    // A Claude session moved to agy (switch_agent): its profile is still
    // work, but it runs agy: "Agy", and no Claude account's bars.
    const moved = await chipAndHeader(
      { agent: "agy", account: "Agy" },
      { ...data, profile: "work", label: "Claude" },
    );
    expect(moved.chip).toBe("Agy");
    expect(moved.header.subtitle).toBe("Agy");
    expect(moved.header.extra).toBeUndefined();
  });
}

import { expect, mock, test } from "bun:test";
import * as React from "react";
import type { AgentTask } from "../agentTasks";
import type { Pane } from "../types";
import type { HistoryEntry } from "./agentHistory";

if (process.env.ROAMGATE_SUBAGENT_VIEW_DOM_TEST !== "1") {
  test("subagent strip and virtual chat view in an isolated DOM runtime", async () => {
    const child = Bun.spawn([process.execPath, "test", import.meta.path], {
      env: { ...process.env, ROAMGATE_SUBAGENT_VIEW_DOM_TEST: "1" },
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
  }, 20_000);
} else {
  async function setupDom() {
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
      KeyboardEvent: browser.KeyboardEvent,
      HTMLInputElement: browser.HTMLInputElement,
      HTMLTextAreaElement: browser.HTMLTextAreaElement,
      DOMParser: browser.DOMParser,
      NodeFilter: browser.NodeFilter,
      ResizeObserver: browser.ResizeObserver,
      localStorage: browser.localStorage,
      sessionStorage: browser.sessionStorage,
      requestAnimationFrame: (callback: () => void) => setTimeout(callback, 0),
      cancelAnimationFrame: (id: number) => clearTimeout(id),
      IS_REACT_ACT_ENVIRONMENT: true,
    })) {
      Object.defineProperty(globalThis, key, {
        value,
        configurable: true,
        writable: true,
      });
    }
    browser.HTMLElement.prototype.scrollIntoView = () => {};
    return browser;
  }

  function setTextareaValue(textarea: HTMLTextAreaElement, value: string) {
    const setter = Object.getOwnPropertyDescriptor(
      HTMLTextAreaElement.prototype,
      "value",
    )?.set;
    setter?.call(textarea, value);
    textarea.dispatchEvent(new Event("input", { bubbles: true }));
  }

  const settle = () =>
    React.act(() => new Promise((resolve) => setTimeout(resolve, 40)));

  test("SubagentStrip, SubagentChatView (AGY), and SubagentChatView (Claude)", async () => {
    await setupDom();

    type CallRecord = { method: string; params: Record<string, unknown> };
    const calls: CallRecord[] = [];
    let taskEntries: HistoryEntry[] = [
      {
        id: "e1",
        role: "user",
        kind: "message",
        text: "Audit the auth handler",
        sent_at: "2026-12-05T00:00:00Z",
      },
      {
        id: "e2",
        role: "assistant",
        kind: "message",
        text: "Inspecting auth middleware now.",
        sent_at: "2026-12-05T00:00:05Z",
      },
    ];
    const taskStateReply: Record<string, unknown> = {
      ok: true,
      active: true,
      running: true,
      queued: 1,
      error: null,
    };
    let sendReply: Record<string, unknown> = {
      ok: true,
      queued: true,
      running: true,
      queued_count: 2,
    };
    const stopReply: Record<string, unknown> = { ok: true };

    const client = {
      connectionId: "conn-1",
      isCurrent: () => true,
      call: async (method: string, params: Record<string, unknown>) => {
        calls.push({ method, params });
        if (method === "agent_task.get") {
          return {
            task: {
              id: params.task_id,
              kind: "agent",
              title: "Security Reviewer",
              status: "running",
            },
            entries: taskEntries,
          };
        }
        if (method === "agent_chat.task.state") {
          return taskStateReply;
        }
        if (method === "agent_chat.task.send") {
          return sendReply;
        }
        if (method === "agent_chat.task.stop") {
          return stopReply;
        }
        return {};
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

    const { SubagentStrip } = await import("./SubagentStrip");
    const { SubagentChatView } = await import("./SubagentChatView");
    const { createRoot } = await import("react-dom/client");

    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);

    // 1. SubagentStrip: running & completed chips, select, dismiss, no dismiss on running, collapse > 4.
    const nowIso = new Date().toISOString();
    const expiredIso = new Date(Date.now() - 25 * 60 * 60 * 1000).toISOString();
    const stripTasks: AgentTask[] = [
      {
        id: "cmd-1",
        kind: "command",
        title: "cargo test",
        status: "running",
      },
      {
        id: "sub-run",
        kind: "agent",
        title: "Backend Worker",
        status: "running",
        startedAt: nowIso,
      },
      {
        id: "sub-done",
        kind: "agent",
        title: "Schema Checker",
        status: "completed",
        startedAt: nowIso,
        endedAt: nowIso,
      },
      {
        id: "sub-old",
        kind: "agent",
        title: "Ancient Subagent",
        status: "completed",
        endedAt: expiredIso,
      },
    ];
    let selectedId: string | null = null;
    const onSelect = mock((id: string | null) => {
      selectedId = id;
    });

    await React.act(async () => {
      root.render(
        <SubagentStrip
          tasks={stripTasks}
          activeId={selectedId}
          onSelect={onSelect}
        />,
      );
    });

    // Only running + recent finished subagents show (no command, no >24h finished).
    const chips = () =>
      [...container.querySelectorAll<HTMLElement>(".subagent-strip-chip")].map(
        (el) => el.getAttribute("data-subagent-id"),
      );
    expect(chips()).toEqual(["sub-run", "sub-done"]);

    // Running chip has no dismiss button; completed chip does.
    const runChip = container.querySelector<HTMLElement>(
      '[data-subagent-id="sub-run"]',
    )!;
    const doneChip = container.querySelector<HTMLElement>(
      '[data-subagent-id="sub-done"]',
    )!;
    expect(runChip.querySelector(".subagent-strip-chip-dismiss")).toBeNull();
    const dismissBtn = doneChip.querySelector<HTMLButtonElement>(
      ".subagent-strip-chip-dismiss",
    )!;
    expect(dismissBtn).not.toBeNull();

    // Clicking a chip selects it.
    await React.act(async () => {
      runChip
        .querySelector<HTMLButtonElement>(".subagent-strip-chip-main")!
        .click();
    });
    expect(onSelect).toHaveBeenCalledWith("sub-run");

    // Re-render with activeId="sub-run": chip gets is-active and clicking again closes it.
    await React.act(async () => {
      root.render(
        <SubagentStrip
          tasks={stripTasks}
          activeId="sub-run"
          onSelect={onSelect}
        />,
      );
    });
    expect(
      container
        .querySelector('[data-subagent-id="sub-run"]')
        ?.classList.contains("is-active"),
    ).toBe(true);
    await React.act(async () => {
      container
        .querySelector<HTMLButtonElement>(
          '[data-subagent-id="sub-run"] .subagent-strip-chip-main',
        )!
        .click();
    });
    expect(onSelect).toHaveBeenLastCalledWith(null);

    // Dismissing the completed subagent hides it without triggering selection.
    const selectCallsBeforeDismiss = onSelect.mock.calls.length;
    await React.act(async () => {
      container
        .querySelector<HTMLButtonElement>(
          '[data-subagent-id="sub-done"] .subagent-strip-chip-dismiss',
        )!
        .click();
    });
    expect(chips()).toEqual(["sub-run"]);
    expect(onSelect.mock.calls.length).toBe(selectCallsBeforeDismiss);

    // Collapsing when > 4 subagents.
    const manyTasks: AgentTask[] = Array.from({ length: 6 }, (_, index) => ({
      id: `many-${index + 1}`,
      kind: "agent" as const,
      title: `Worker ${index + 1}`,
      status: index === 0 ? ("running" as const) : ("completed" as const),
    }));
    await React.act(async () => {
      root.render(
        <SubagentStrip
          scopeKey="many"
          tasks={manyTasks}
          activeId={null}
          onSelect={onSelect}
        />,
      );
    });
    expect(chips().length).toBe(4);
    const toggleBtn = container.querySelector<HTMLButtonElement>(
      ".subagent-strip-toggle",
    )!;
    expect(toggleBtn.textContent).toBe("+2 more");
    await React.act(async () => {
      toggleBtn.click();
    });
    expect(chips().length).toBe(6);

    // 2. SubagentChatView (AGY): entries, breadcrumb, split toggle, send, queued, stop.
    calls.length = 0;
    const agyPane: Pane = {
      pane_id: "pane-agy",
      terminal_id: "term-agy",
      workspace_id: "ws-1",
      tab_id: "tab-1",
      agent: "agy",
      agent_status: "working",
      focused: true,
      revision: 1,
    };
    const agyTask: AgentTask = {
      id: "call-1",
      kind: "agent",
      title: "Security Reviewer",
      detail: "research",
      status: "running",
      agentId: "conv-sub-1",
      startedAt: nowIso,
    };
    const onToggleSplit = mock(() => {});
    const onClose = mock(() => {});

    await React.act(async () => {
      root.render(
        <SubagentChatView
          pane={agyPane}
          task={agyTask}
          parentTitle="Main Coordinator"
          mobile={false}
          split={false}
          onToggleSplit={onToggleSplit}
          onClose={onClose}
        />,
      );
    });
    await settle();

    // Fetched agent_task.get and agent_chat.task.state.
    expect(calls.some((call) => call.method === "agent_task.get")).toBe(true);
    expect(
      calls.some(
        (call) =>
          call.method === "agent_chat.task.state" &&
          call.params.agent_id === "conv-sub-1",
      ),
    ).toBe(true);

    // Breadcrumb, detail, entries, queued badge, and desktop split button render.
    expect(container.textContent).toContain("Main Coordinator");
    expect(container.textContent).toContain("Security Reviewer");
    expect(container.textContent).toContain("research");
    expect(container.textContent).toContain("Audit the auth handler");
    expect(container.textContent).toContain("Inspecting auth middleware now.");
    expect(container.textContent).toContain("1 queued");

    const splitBtn = container.querySelector<HTMLButtonElement>(
      'button[aria-label="Split beside parent"]',
    )!;
    expect(splitBtn).not.toBeNull();
    expect(splitBtn.getAttribute("aria-pressed")).toBe("false");
    await React.act(async () => {
      splitBtn.click();
    });
    expect(onToggleSplit).toHaveBeenCalledTimes(1);

    // Mobile hides split toggle, and showHeader={false} omits the duplicate header bar.
    await React.act(async () => {
      root.render(
        <SubagentChatView
          pane={agyPane}
          task={agyTask}
          parentTitle="Main Coordinator"
          mobile={true}
          split={false}
          showHeader={false}
          onToggleSplit={onToggleSplit}
          onClose={onClose}
        />,
      );
    });
    expect(container.querySelector(".subagent-chat-head")).toBeNull();
    expect(
      container.querySelector('button[aria-label="Split beside parent"]'),
    ).toBeNull();

    // Back to desktop for send + stop checks.
    await React.act(async () => {
      root.render(
        <SubagentChatView
          pane={agyPane}
          task={agyTask}
          parentTitle="Main Coordinator"
          mobile={false}
          split={true}
          onToggleSplit={onToggleSplit}
          onClose={onClose}
        />,
      );
    });

    const textarea = container.querySelector<HTMLTextAreaElement>(
      ".subagent-chat-composer textarea",
    )!;
    expect(textarea).not.toBeNull();
    expect(textarea.placeholder).toBe("Message Security Reviewer...");

    const sendBtn = container.querySelector<HTMLButtonElement>(
      'button[aria-label="Send message"]',
    )!;
    expect(sendBtn.disabled).toBe(true);

    // Send via Enter key.
    await React.act(async () => {
      setTextareaValue(textarea, "Check CSRF tokens too");
    });
    expect(sendBtn.disabled).toBe(false);

    // Shift+Enter does NOT send.
    await React.act(async () => {
      textarea.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          shiftKey: true,
          bubbles: true,
          cancelable: true,
        }),
      );
    });
    expect(
      calls.filter((call) => call.method === "agent_chat.task.send").length,
    ).toBe(0);

    // Plain Enter sends via agent_chat.task.send.
    await React.act(async () => {
      textarea.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          bubbles: true,
          cancelable: true,
        }),
      );
    });
    await settle();

    const sendCalls = calls.filter(
      (call) => call.method === "agent_chat.task.send",
    );
    expect(sendCalls.length).toBe(1);
    expect(sendCalls[0]?.params).toEqual({
      pane_id: "pane-agy",
      agent_id: "conv-sub-1",
      text: "Check CSRF tokens too",
    });
    expect(container.textContent).toContain("Check CSRF tokens too");

    // Send via Send button click and verify error surfacing when ok=false.
    sendReply = { ok: false, error: "Subagent queue full" };
    await React.act(async () => {
      setTextareaValue(textarea, "Second follow-up");
    });
    await React.act(async () => {
      sendBtn.click();
    });
    await settle();
    expect(container.textContent).toContain("Subagent queue full");

    // Stop button calls agent_chat.task.stop with task.agentId.
    const stopBtn = container.querySelector<HTMLButtonElement>(
      'button[aria-label="Stop subagent"]',
    )!;
    expect(stopBtn).not.toBeNull();
    await React.act(async () => {
      stopBtn.click();
    });
    await settle();
    const stopCalls = calls.filter(
      (call) => call.method === "agent_chat.task.stop",
    );
    expect(stopCalls.length).toBe(1);
    expect(stopCalls[0]?.params).toEqual({
      pane_id: "pane-agy",
      task_id: "conv-sub-1",
    });

    // 3. SubagentChatView (Claude): renders entries and read-only banner with no textarea.
    calls.length = 0;
    taskEntries = [
      {
        id: "c1",
        role: "assistant",
        kind: "message",
        text: "Claude subagent findings here.",
        sent_at: "2026-12-05T00:05:00Z",
      },
    ];
    const claudePane: Pane = {
      pane_id: "pane-claude",
      terminal_id: "term-claude",
      workspace_id: "ws-1",
      tab_id: "tab-1",
      agent: "claude",
      agent_status: "idle",
      focused: true,
      revision: 1,
    };
    const claudeTask: AgentTask = {
      id: "claude-call-1",
      kind: "agent",
      title: "Code Explorer",
      detail: "Explore",
      status: "completed",
      agentId: "a123",
    };

    await React.act(async () => {
      root.render(
        <SubagentChatView
          pane={claudePane}
          task={claudeTask}
          parentTitle="Claude Session"
          mobile={false}
          onClose={onClose}
        />,
      );
    });
    await settle();

    expect(container.textContent).toContain("Claude subagent findings here.");
    expect(container.textContent).toContain(
      "Read-only subagent view (direct messaging is available for AGY subagents)",
    );
    expect(container.querySelector("textarea")).toBeNull();
    expect(calls.some((call) => call.method === "agent_chat.task.state")).toBe(
      false,
    );

    // Clean unmount stops any active timers.
    await React.act(async () => {
      root.unmount();
    });
  });
}

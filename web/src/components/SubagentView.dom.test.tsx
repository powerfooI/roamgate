import { expect, mock, test } from "bun:test";
import * as React from "react";
import type { AgentTask } from "../agentTasks";
import type { Pane } from "../types";
import type { HistoryEntry } from "./agentHistory";

if (process.env.ROAMGATE_SUBAGENT_VIEW_DOM_TEST !== "1") {
  test("subagent tree and virtual chat view in an isolated DOM runtime", async () => {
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
      PointerEvent: browser.PointerEvent,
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

  test("Subagent tree, SubagentChatView (AGY), and SubagentChatView (Claude)", async () => {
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

    const {
      SubagentHeaderSwitcher,
      SubagentSegments,
      SubagentSheet,
      SubagentSwipeArea,
      useSubagentList,
    } = await import("./SubagentTree");
    const { SubagentChatView } = await import("./SubagentChatView");
    const { createRoot } = await import("react-dom/client");

    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);

    // 1. The subagent tree: desktop segments, phone header + sheet, swipe.
    const nowIso = new Date().toISOString();
    const startedIso = new Date(Date.now() - 94_000).toISOString();
    const doneStartIso = new Date(Date.now() - 300_000).toISOString();
    const doneEndIso = new Date(Date.now() - 60_000).toISOString();
    const expiredIso = new Date(Date.now() - 25 * 60 * 60 * 1000).toISOString();
    const treeTasks: AgentTask[] = [
      {
        id: "cmd-1",
        kind: "command",
        title: "cargo test",
        status: "running",
      },
      {
        id: "sub-run",
        kind: "agent",
        title: "Trick controls and half turns",
        name: "tricks",
        status: "running",
        agentId: "a-tricks",
        startedAt: startedIso,
      },
      {
        id: "sub-done",
        kind: "agent",
        title: "Salute standing pose",
        name: "salute",
        status: "completed",
        startedAt: doneStartIso,
        endedAt: doneEndIso,
      },
      {
        id: "sub-fail",
        kind: "agent",
        title: "Landing physics check",
        name: "landing",
        status: "failed",
        startedAt: doneStartIso,
        endedAt: doneEndIso,
      },
      {
        id: "sub-nested",
        kind: "agent",
        title: "Spin sub-check",
        status: "completed",
        parentAgentId: "a-tricks",
        startedAt: doneStartIso,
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

    const selections: (string | null)[] = [];
    function TreeHarness({
      tasks,
      mobile,
      initial = null,
    }: {
      tasks: AgentTask[];
      mobile: boolean;
      initial?: string | null;
    }) {
      const [activeId, setActiveId] = React.useState<string | null>(initial);
      const [sheetOpen, setSheetOpen] = React.useState(false);
      const list = useSubagentList(tasks, activeId, "scope");
      const select = (id: string | null) => {
        selections.push(id);
        setActiveId(id);
      };
      return (
        <div>
          <header>
            {mobile ? (
              <SubagentHeaderSwitcher
                list={list}
                activeId={activeId}
                parentLabel="gym"
                onSelect={select}
                onOpenSheet={() => setSheetOpen(true)}
              />
            ) : null}
            {mobile && sheetOpen ? (
              <SubagentSheet
                list={list}
                activeId={activeId}
                parentLabel="gym"
                onSelect={select}
                onClose={() => setSheetOpen(false)}
              />
            ) : null}
          </header>
          {!mobile ? (
            <SubagentSegments
              list={list}
              activeId={activeId}
              parentLabel="gym"
              onSelect={select}
              onToggleSplit={() => {}}
            />
          ) : null}
          <SubagentSwipeArea
            enabled={mobile}
            order={[null, ...list.items.map((task) => task.id)]}
            activeId={activeId}
            onSelect={select}
          >
            <div className="chat-body" data-active={activeId ?? "parent"}>
              chat
            </div>
          </SubagentSwipeArea>
        </div>
      );
    }

    // Desktop: ◉ gym ─┬─[ ⑂ tricks ◌ 1m 34s │ ⑂ salute ✓ 4m │ ... ]
    await React.act(async () => {
      root.render(<TreeHarness tasks={treeTasks} mobile={false} />);
    });
    const segments = () =>
      [
        ...container.querySelectorAll<HTMLElement>(".subagent-tree-segment"),
      ].map((el) => el.getAttribute("data-subagent-id"));
    // Running first, then finished in the last day; no command, no old one.
    expect(segments()).toEqual([
      "sub-run",
      "sub-done",
      "sub-fail",
      "sub-nested",
    ]);
    const parentTab = container.querySelector<HTMLElement>(
      ".subagent-tree-parent",
    )!;
    expect(parentTab.textContent).toBe("gym");
    expect(parentTab.classList.contains("is-active")).toBe(true);
    expect(container.querySelector(".subagent-tree-branch")).not.toBeNull();
    const segment = (id: string) =>
      container.querySelector<HTMLElement>(`[data-subagent-id="${id}"]`)!;
    // Running: fork glyph, name, spinner and elapsed time; no close.
    const running = segment("sub-run");
    expect(running.querySelector(".subagent-tree-fork")).not.toBeNull();
    expect(running.querySelector(".subagent-tree-name")?.textContent).toBe(
      "tricks",
    );
    expect(running.querySelector(".subagent-tree-spinner")).not.toBeNull();
    expect(running.querySelector(".subagent-tree-time")?.textContent).toBe(
      "1m 34s",
    );
    expect(running.querySelector(".subagent-tree-close")).toBeNull();
    expect(running.classList.contains("is-done")).toBe(false);
    // Done: check and total time, dimmed, closable.
    const done = segment("sub-done");
    expect(
      done.querySelector(".subagent-tree-icon.is-completed"),
    ).not.toBeNull();
    expect(done.querySelector(".subagent-tree-time")?.textContent).toBe(
      "4m 00s",
    );
    expect(done.classList.contains("is-done")).toBe(true);
    expect(done.querySelector(".subagent-tree-close")).not.toBeNull();
    // Failed: ! and "failed".
    const failed = segment("sub-fail");
    expect(
      failed.querySelector(".subagent-tree-icon.is-failed"),
    ).not.toBeNull();
    expect(failed.textContent).toContain("failed");

    // A click switches the chat to it; the active one is filled.
    await React.act(async () => {
      running
        .querySelector<HTMLButtonElement>(".subagent-tree-segment-main")!
        .click();
    });
    expect(selections[selections.length - 1]).toBe("sub-run");
    expect(segment("sub-run").classList.contains("is-active")).toBe(true);
    expect(
      segment("sub-run")
        .querySelector('[role="tab"]')
        ?.getAttribute("aria-selected"),
    ).toBe("true");
    expect(parentTab.classList.contains("is-active")).toBe(false);
    // Clicking it again keeps it; the parent tab goes back.
    await React.act(async () => {
      segment("sub-run")
        .querySelector<HTMLButtonElement>(".subagent-tree-segment-main")!
        .click();
    });
    expect(selections[selections.length - 1]).toBe("sub-run");
    await React.act(async () => {
      parentTab.click();
    });
    expect(selections[selections.length - 1]).toBe(null);

    // Closing a finished one hides it without switching.
    const selectionsBeforeClose = selections.length;
    await React.act(async () => {
      segment("sub-done")
        .querySelector<HTMLButtonElement>(".subagent-tree-close")!
        .click();
    });
    expect(segments()).toEqual(["sub-run", "sub-fail", "sub-nested"]);
    expect(selections.length).toBe(selectionsBeforeClose);

    // More than four fold behind "+N".
    const manyTasks: AgentTask[] = Array.from({ length: 6 }, (_, index) => ({
      id: `many-${index + 1}`,
      kind: "agent" as const,
      title: `Worker ${index + 1}`,
      status: index === 0 ? ("running" as const) : ("completed" as const),
    }));
    await React.act(async () => {
      root.render(<TreeHarness key="many" tasks={manyTasks} mobile={false} />);
    });
    expect(segments().length).toBe(4);
    const more = container.querySelector<HTMLButtonElement>(
      ".subagent-tree-more",
    )!;
    expect(more.textContent).toBe("+2");
    await React.act(async () => {
      more.click();
    });
    expect(segments().length).toBe(6);

    // Phone: no tab row; the header reads ◉ gym ─┬─ ⑂ 1/4 ▾.
    await React.act(async () => {
      root.render(<TreeHarness key="phone" tasks={treeTasks} mobile />);
    });
    expect(container.querySelector(".subagent-tree")).toBeNull();
    const switcher = container.querySelector<HTMLButtonElement>(
      "button.subagent-switcher.is-parent",
    )!;
    expect(switcher).not.toBeNull();
    expect(switcher.textContent).toContain("gym");
    expect(
      switcher.querySelector(".subagent-switcher-count")?.textContent,
    ).toBe("1/4");
    expect(switcher.classList.contains("is-running")).toBe(true);

    // Tapping it opens the sheet drawing the tree.
    await React.act(async () => {
      switcher.click();
    });
    const sheet = () =>
      document.body.querySelector<HTMLElement>(".subagent-sheet");
    expect(sheet()).not.toBeNull();
    const sheetRow = (id: string) =>
      sheet()!.querySelector<HTMLButtonElement>(
        `.subagent-sheet-row[data-subagent-id="${id}"]`,
      );
    const parentRow = sheet()!.querySelector<HTMLElement>(
      ".subagent-sheet-row.is-parent",
    )!;
    expect(parentRow.textContent).toContain("gym");
    expect(parentRow.textContent).toContain("here");
    const runRow = sheetRow("sub-run")!;
    expect(runRow.textContent).toContain("tricks");
    expect(runRow.textContent).toContain("running");
    expect(runRow.textContent).toContain("1m 34s");
    expect(runRow.textContent).toContain("Trick controls and half turns");
    expect(sheetRow("sub-done")!.textContent).toContain("done");
    expect(sheetRow("sub-done")!.textContent).toContain("4m 00s");
    expect(sheetRow("sub-fail")!.textContent).toContain("failed");
    // A subagent's own subagent nests one step further, under it.
    const nested = sheetRow("sub-nested")!;
    expect(
      nested
        .closest(".subagent-sheet-node")
        ?.parentElement?.closest(".subagent-sheet-node")
        ?.querySelector(".subagent-sheet-row")
        ?.getAttribute("data-subagent-id"),
    ).toBe("sub-run");

    // A tap switches and closes the sheet; the header shows the way back.
    await React.act(async () => {
      runRow.click();
    });
    expect(selections[selections.length - 1]).toBe("sub-run");
    expect(sheet()).toBeNull();
    const child = container.querySelector<HTMLElement>(
      ".subagent-switcher.is-child",
    )!;
    expect(child.textContent).toContain("gym");
    expect(child.textContent).toContain("tricks");
    expect(child.querySelector(".subagent-tree-spinner")).not.toBeNull();
    expect(child.textContent).toContain("1m 34s");
    await React.act(async () => {
      child
        .querySelector<HTMLButtonElement>(".subagent-switcher-back")!
        .click();
    });
    expect(selections[selections.length - 1]).toBe(null);

    // Swipe: left goes to the next one, right to the previous, with dots.
    const swipe = async (fromX: number, toX: number, dy = 0) => {
      const target = container.querySelector<HTMLElement>(".chat-body")!;
      await React.act(async () => {
        target.dispatchEvent(
          new PointerEvent("pointerdown", {
            bubbles: true,
            clientX: fromX,
            clientY: 300,
            pointerType: "touch",
            isPrimary: true,
            button: 0,
          }),
        );
        target.dispatchEvent(
          new PointerEvent("pointerup", {
            bubbles: true,
            clientX: toX,
            clientY: 300 + dy,
            pointerType: "touch",
            isPrimary: true,
            button: 0,
          }),
        );
      });
    };
    const activeChat = () =>
      container.querySelector(".chat-body")?.getAttribute("data-active");
    await swipe(300, 120);
    expect(activeChat()).toBe("sub-run");
    const dots = container.querySelector<HTMLElement>(".subagent-swipe-dots")!;
    expect(dots).not.toBeNull();
    expect(dots.querySelectorAll("span").length).toBe(5);
    expect(dots.getAttribute("aria-label")).toBe("2 of 5");
    await swipe(300, 120);
    expect(activeChat()).toBe("sub-done");
    await swipe(120, 300);
    expect(activeChat()).toBe("sub-run");
    // Too short, or mostly vertical: no switch.
    await swipe(300, 260);
    expect(activeChat()).toBe("sub-run");
    await swipe(300, 200, 160);
    expect(activeChat()).toBe("sub-run");
    await swipe(120, 300);
    expect(activeChat()).toBe("parent");
    // Nothing before the parent.
    await swipe(120, 300);
    expect(activeChat()).toBe("parent");
    // The dots go after a moment.
    await React.act(() => new Promise((resolve) => setTimeout(resolve, 1100)));
    expect(container.querySelector(".subagent-swipe-dots")).toBeNull();

    // Swiping is off on a desktop.
    await React.act(async () => {
      root.render(<TreeHarness key="wide" tasks={treeTasks} mobile={false} />);
    });
    await swipe(300, 120);
    expect(activeChat()).toBe("parent");

    // Older finished ones fold under "Show finished".
    const crowd: AgentTask[] = Array.from({ length: 6 }, (_, index) => ({
      id: `fin-${index + 1}`,
      kind: "agent" as const,
      title: `Finished ${index + 1}`,
      status: "completed" as const,
      endedAt: nowIso,
    }));
    await React.act(async () => {
      root.render(<TreeHarness key="crowd" tasks={crowd} mobile />);
    });
    await React.act(async () => {
      container
        .querySelector<HTMLButtonElement>("button.subagent-switcher")!
        .click();
    });
    const rowIds = () =>
      [
        ...sheet()!.querySelectorAll<HTMLElement>(
          ".subagent-sheet-row[data-subagent-id]",
        ),
      ].map((el) => el.getAttribute("data-subagent-id"));
    expect(rowIds()).toEqual(["fin-1", "fin-2", "fin-3"]);
    const fold = sheet()!.querySelector<HTMLButtonElement>(
      ".subagent-sheet-fold",
    )!;
    expect(fold.textContent).toContain("Show finished (3)");
    await React.act(async () => {
      fold.click();
    });
    expect(rowIds().length).toBe(6);
    // Escape closes it.
    await React.act(async () => {
      window.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
      );
    });
    expect(sheet()).toBeNull();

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

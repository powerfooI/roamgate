import { afterEach, expect, mock, setSystemTime, test } from "bun:test";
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
  afterEach(() => setSystemTime());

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
      MutationObserver: browser.MutationObserver,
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
    let taskStateReply: Record<string, unknown> = {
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
      findSubagentTask,
      SubagentHeaderBar,
      SubagentHeaderSwitcher,
      SubagentPopover,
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
    setSystemTime(new Date("2026-01-01T12:00:00Z"));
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

    // A Work item's owner names a subagent by its task's id or its spawn's
    // agent id, whole or its first characters; never a command.
    expect(findSubagentTask(treeTasks, "sub-run")?.id).toBe("sub-run");
    expect(findSubagentTask(treeTasks, "a-tricks")?.id).toBe("sub-run");
    expect(
      findSubagentTask(
        [{ ...treeTasks[1]!, agentId: "a86f4b66c0ffee12" }],
        "a86f4b66",
      )?.id,
    ).toBe("sub-run");
    expect(findSubagentTask(treeTasks, "cmd-1")).toBeNull();
    expect(findSubagentTask(treeTasks, "a-t")).toBeNull();

    const selections: (string | null)[] = [];
    const splits: number[] = [];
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
      const [anchor, setAnchor] = React.useState<HTMLElement | null>(null);
      const list = useSubagentList(tasks, activeId, "scope");
      const select = (id: string | null) => {
        selections.push(id);
        setActiveId(id);
      };
      const toggle = (next: HTMLElement) =>
        setAnchor((current) => (current ? null : next));
      const close = () => setAnchor(null);
      // As the chat's header draws it.
      return (
        <div>
          <header className="test-header">
            {mobile ? (
              <SubagentHeaderSwitcher
                list={list}
                activeId={activeId}
                parentLabel="gym"
                onSelect={select}
                onOpenSheet={toggle}
                expanded={anchor !== null}
              />
            ) : (
              <SubagentHeaderBar
                list={list}
                activeId={activeId}
                parentLabel="gym"
                onSelect={select}
                onOpenTree={toggle}
                treeOpen={anchor !== null}
                onToggleSplit={() => splits.push(splits.length)}
              />
            )}
            {!mobile ? (
              <span
                className="test-gives-way"
                data-gives-way=""
                style={{ minWidth: 43 }}
              >
                model
              </span>
            ) : null}
            <span className="test-actions">actions</span>
            {anchor && mobile ? (
              <SubagentSheet
                list={list}
                activeId={activeId}
                parentLabel="gym"
                onSelect={select}
                onClose={close}
              />
            ) : null}
            {anchor && !mobile ? (
              <SubagentPopover
                list={list}
                activeId={activeId}
                parentLabel="gym"
                onSelect={select}
                onClose={close}
                anchor={anchor}
              />
            ) : null}
          </header>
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

    // No layout here: the widths the header's parts would take.
    let headerWidth = 300;
    const probeWidths: Record<string, number> = {
      parent: 80,
      branch: 18,
      frame: 2,
      more: 30,
      split: 26,
    };
    Object.defineProperty(HTMLElement.prototype, "offsetWidth", {
      configurable: true,
      get(this: HTMLElement) {
        if (this.dataset.probeSegment) return 150;
        if (this.dataset.probe) return probeWidths[this.dataset.probe] ?? 0;
        if (this.classList.contains("test-actions")) return 100;
        // A pressure-sensitive model chip: the apparent width depends on
        // whether tabs were drawn. Its fixed minimum, not this width, must
        // determine whether the tabs fit.
        if (this.classList.contains("test-gives-way"))
          return container.querySelector(".subagent-tabs-list") ? 90 : 25;
        return 0;
      },
    });
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get(this: HTMLElement) {
        return this.classList.contains("test-header") ? headerWidth : 0;
      },
    });
    const resizeTo = async (width: number) => {
      headerWidth = width;
      await React.act(async () => {
        window.dispatchEvent(new Event("resize"));
      });
    };

    // Desktop, without room for two tabs: no row under the header; the name
    // stays, and ⑂ 1/4 ▾ beside it.
    await React.act(async () => {
      root.render(<TreeHarness tasks={treeTasks} mobile={false} />);
    });
    expect(
      container.querySelector(".subagent-tabs.is-collapsed"),
    ).not.toBeNull();
    expect(container.querySelector(".subagent-tabs-list")).toBeNull();
    expect(container.querySelector(".subagent-tree")).toBeNull();
    expect(container.querySelector(".agent-chat-title")?.textContent).toBe(
      "gym",
    );
    const countButton = () =>
      container.querySelector<HTMLButtonElement>(
        "button.subagent-switcher.is-parent.is-count",
      );
    expect(countButton()).not.toBeNull();
    // Running first, then finished in the last day; no command, no old one.
    expect(countButton()!.textContent).toBe("1/4");
    expect(countButton()!.classList.contains("is-running")).toBe(true);
    expect(countButton()!.getAttribute("aria-expanded")).toBe("false");

    // A click opens the popover under it, drawing the same tree as the sheet.
    await React.act(async () => {
      countButton()!.focus();
      countButton()!.click();
    });
    const popover = () =>
      document.body.querySelector<HTMLElement>(".subagent-popover");
    expect(popover()).not.toBeNull();
    expect(document.body.querySelector(".subagent-sheet")).toBeNull();
    expect(countButton()!.getAttribute("aria-expanded")).toBe("true");
    const popRow = (id: string) =>
      popover()!.querySelector<HTMLButtonElement>(
        `.subagent-sheet-row[data-subagent-id="${id}"]`,
      )!;
    const popParent = popover()!.querySelector<HTMLButtonElement>(
      ".subagent-sheet-row.is-parent",
    )!;
    expect(popParent.textContent).toContain("gym");
    expect(popParent.textContent).toContain("here");
    expect(popRow("sub-run").textContent).toContain("tricks");
    expect(popRow("sub-run").textContent).toContain("1m 34s");
    expect(popRow("sub-run").textContent).toContain(
      "Trick controls and half turns",
    );
    expect(
      popRow("sub-run").querySelector(".subagent-tree-spinner"),
    ).not.toBeNull();
    expect(popRow("sub-done").textContent).toContain("4m 00s");
    expect(
      popRow("sub-done").querySelector(".subagent-tree-icon.is-completed"),
    ).not.toBeNull();
    expect(popRow("sub-fail").textContent).toContain("failed");
    expect(
      popRow("sub-nested")
        .closest(".subagent-sheet-node")
        ?.parentElement?.closest(".subagent-sheet-node")
        ?.querySelector(".subagent-sheet-row")
        ?.getAttribute("data-subagent-id"),
    ).toBe("sub-run");
    expect(popRow("sub-old")).toBeNull();
    // The focus is on the shown one; the arrows walk the rows.
    expect(document.activeElement).toBe(popParent);
    const key = async (target: Element, k: string) => {
      await React.act(async () => {
        target.dispatchEvent(
          new KeyboardEvent("keydown", { key: k, bubbles: true }),
        );
      });
    };
    await key(document.activeElement!, "ArrowDown");
    expect(document.activeElement).toBe(popRow("sub-run"));
    await key(document.activeElement!, "ArrowDown");
    expect(document.activeElement).toBe(popRow("sub-nested"));
    await key(document.activeElement!, "ArrowUp");
    expect(document.activeElement).toBe(popRow("sub-run"));
    await key(document.activeElement!, "End");
    expect(document.activeElement).toBe(popRow("sub-fail"));
    await key(document.activeElement!, "Home");
    expect(document.activeElement).toBe(popParent);
    await key(document.activeElement!, "ArrowDown");
    // Escape closes it and gives the focus back to the button.
    await React.act(async () => {
      window.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
      );
    });
    expect(popover()).toBeNull();
    expect(document.activeElement).toBe(countButton());
    expect(countButton()!.getAttribute("aria-expanded")).toBe("false");
    // A second click on the button closes it again.
    await React.act(async () => {
      countButton()!.click();
    });
    expect(popover()).not.toBeNull();
    await React.act(async () => {
      countButton()!.click();
    });
    expect(popover()).toBeNull();
    // A click outside closes it.
    await React.act(async () => {
      countButton()!.click();
    });
    await React.act(async () => {
      container
        .querySelector(".chat-body")!
        .dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    });
    expect(popover()).toBeNull();

    // Enter on a row switches the chat to it and closes the popover.
    await React.act(async () => {
      countButton()!.click();
    });
    await key(document.activeElement!, "ArrowDown");
    await key(document.activeElement!, "Enter");
    expect(selections[selections.length - 1]).toBe("sub-run");
    expect(popover()).toBeNull();
    expect(
      container.querySelector(".chat-body")?.getAttribute("data-active"),
    ).toBe("sub-run");
    // Inside it: ‹ gym / ⑂ tricks ▾ ◌ 1m 34s, with the split toggle.
    const desktopChild = container.querySelector<HTMLElement>(
      ".subagent-switcher.is-child",
    )!;
    expect(desktopChild.textContent).toContain("gym");
    expect(desktopChild.textContent).toContain("tricks");
    expect(desktopChild.textContent).toContain("1m 34s");
    expect(container.querySelector(".agent-chat-title")).toBeNull();
    const splitButton = desktopChild.querySelector<HTMLButtonElement>(
      ".subagent-switcher-split",
    )!;
    expect(splitButton.getAttribute("aria-label")).toBe("Split beside parent");
    await React.act(async () => {
      splitButton.click();
    });
    expect(splits.length).toBe(1);
    // Its name opens the popover too, with it marked; a click switches.
    await React.act(async () => {
      desktopChild
        .querySelector<HTMLButtonElement>(".subagent-switcher-open")!
        .click();
    });
    expect(popover()).not.toBeNull();
    expect(popRow("sub-run").getAttribute("aria-current")).toBe("true");
    expect(document.activeElement).toBe(popRow("sub-run"));
    await React.act(async () => {
      popRow("sub-fail").click();
    });
    expect(selections[selections.length - 1]).toBe("sub-fail");
    expect(popover()).toBeNull();
    // ‹ gym goes back to the parent.
    await React.act(async () => {
      container
        .querySelector<HTMLButtonElement>(".subagent-switcher-back")!
        .click();
    });
    expect(selections[selections.length - 1]).toBe(null);
    expect(countButton()).not.toBeNull();

    // At the boundary, the model's measured width jumps when tabs appear.
    // Repeated resize and observer passes must not alternate layouts.
    let headerRelayouts = 0;
    const headerObserver = new MutationObserver(() => {
      headerRelayouts++;
    });
    headerObserver.observe(container.querySelector(".test-header")!, {
      childList: true,
      subtree: true,
    });
    await resizeTo(565);
    for (let pass = 0; pass < 5; pass++) {
      await resizeTo(565);
      expect(container.querySelector(".subagent-tabs-list")).toBeNull();
    }
    headerObserver.disconnect();
    expect(headerRelayouts).toBeLessThanOrEqual(1);

    // With room for two: the parent and two tabs inline, the rest behind +2.
    const tabs = () =>
      [
        ...container.querySelectorAll<HTMLElement>(
          ".subagent-tabs-list .subagent-tree-segment",
        ),
      ].map((el) => el.getAttribute("data-subagent-id"));
    const tab = (id: string) =>
      container.querySelector<HTMLElement>(
        `.subagent-tabs-list [data-subagent-id="${id}"]`,
      )!;
    await resizeTo(600);
    expect(container.querySelector(".subagent-tabs.is-collapsed")).toBeNull();
    expect(countButton()).toBeNull();
    expect(container.querySelector(".agent-chat-title")).toBeNull();
    const parentTab = container.querySelector<HTMLElement>(
      ".subagent-tabs-list .subagent-tree-parent",
    )!;
    expect(parentTab.textContent).toBe("gym");
    expect(parentTab.classList.contains("is-active")).toBe(true);
    expect(tabs()).toEqual(["sub-run", "sub-done"]);
    // Running: spinner and time, no close; done: check, time, dimmed, ×.
    expect(
      tab("sub-run").querySelector(".subagent-tree-spinner"),
    ).not.toBeNull();
    expect(
      tab("sub-run").querySelector(".subagent-tree-time")?.textContent,
    ).toBe("1m 34s");
    expect(tab("sub-run").querySelector(".subagent-tree-close")).toBeNull();
    expect(tab("sub-done").classList.contains("is-done")).toBe(true);
    expect(
      tab("sub-done").querySelector(".subagent-tree-close"),
    ).not.toBeNull();
    const more = () =>
      container.querySelector<HTMLButtonElement>(
        ".subagent-tabs-list .subagent-tree-more",
      );
    expect(more()!.textContent).toBe("+2");
    // +2 opens the same tree's popover; a row there switches.
    await React.act(async () => {
      more()!.click();
    });
    expect(popover()).not.toBeNull();
    await React.act(async () => {
      popRow("sub-fail").click();
    });
    expect(selections[selections.length - 1]).toBe("sub-fail");
    expect(popover()).toBeNull();
    // The active one stays in sight, in the accent, in place of the last.
    expect(tabs()).toEqual(["sub-run", "sub-fail"]);
    expect(tab("sub-fail").classList.contains("is-active")).toBe(true);
    expect(
      tab("sub-fail")
        .querySelector('[role="tab"]')
        ?.getAttribute("aria-selected"),
    ).toBe("true");
    expect(parentTab.classList.contains("is-active")).toBe(false);
    // In a subagent, the split toggle is beside the tabs.
    await React.act(async () => {
      container
        .querySelector<HTMLButtonElement>(".subagent-tabs-split")!
        .click();
    });
    expect(splits.length).toBe(2);
    // A tab's click switches; the parent's goes back.
    await React.act(async () => {
      tab("sub-run")
        .querySelector<HTMLButtonElement>(".subagent-tree-segment-main")!
        .click();
    });
    expect(selections[selections.length - 1]).toBe("sub-run");
    await React.act(async () => {
      parentTab.click();
    });
    expect(selections[selections.length - 1]).toBe(null);
    // × hides a finished one without switching.
    const before = selections.length;
    await React.act(async () => {
      tab("sub-done")
        .querySelector<HTMLButtonElement>(".subagent-tree-close")!
        .click();
    });
    expect(selections.length).toBe(before);
    expect(tabs()).toEqual(["sub-run", "sub-fail"]);
    expect(more()!.textContent).toBe("+1");

    // Room for all: no +N.
    await resizeTo(1000);
    expect(tabs()).toEqual(["sub-run", "sub-fail", "sub-nested"]);
    expect(more()).toBeNull();
    // Narrowed again: collapsed to the count.
    await resizeTo(300);
    expect(tabs()).toEqual([]);
    expect(countButton()!.textContent).toBe("1/3");
    await resizeTo(300);

    // All finished: the plain total.
    const allDone: AgentTask[] = treeTasks.filter(
      (task) => task.status !== "running",
    );
    await React.act(async () => {
      root.render(<TreeHarness key="done" tasks={allDone} mobile={false} />);
    });
    expect(countButton()!.textContent).toBe("3");
    expect(countButton()!.classList.contains("is-running")).toBe(false);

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
      "Read-only subagent view (this agent's subagents cannot take direct messages)",
    );
    expect(container.querySelector("textarea")).toBeNull();
    expect(calls.some((call) => call.method === "agent_chat.task.state")).toBe(
      false,
    );

    // 4. SubagentChatView (Maki with task control): its state answers, so
    // the composer sends and stops through the same RPCs.
    calls.length = 0;
    taskStateReply = {
      ok: true,
      active: true,
      running: true,
      queued: 0,
      error: null,
      // Relayed while it runs: shown, unless its transcript has it already.
      entries: [
        {
          id: "live-sub:call_1:1",
          role: "assistant",
          kind: "message",
          text: "Relayed: listing hidden files",
          sent_at: "2026-12-05T00:06:00Z",
        },
        {
          id: "live-sub:call_1:2",
          role: "assistant",
          kind: "message",
          text: "Claude subagent findings here.",
          sent_at: "2026-12-05T00:06:01Z",
        },
      ],
    };
    sendReply = { ok: true, queued: false, running: true, queued_count: 0 };
    const makiPane: Pane = {
      ...claudePane,
      pane_id: "pane-maki",
      terminal_id: "term-maki",
      agent: "maki",
    };
    const makiTask: AgentTask = {
      id: "call_1",
      kind: "agent",
      title: "List files",
      status: "running",
      agentId: "call_1",
      startedAt: nowIso,
    };
    await React.act(async () => {
      root.render(
        <SubagentChatView
          key="maki"
          pane={makiPane}
          task={makiTask}
          parentTitle="Maki Session"
          mobile={false}
          onClose={onClose}
        />,
      );
    });
    await settle();
    expect(
      calls.some(
        (call) =>
          call.method === "agent_chat.task.state" &&
          call.params.pane_id === "pane-maki" &&
          call.params.agent_id === "call_1",
      ),
    ).toBe(true);
    expect(container.querySelector(".subagent-chat-readonly")).toBeNull();
    expect(container.textContent).toContain("Relayed: listing hidden files");
    expect(
      container.textContent?.split("Claude subagent findings here.").length,
    ).toBe(2);
    const makiTextarea = container.querySelector<HTMLTextAreaElement>(
      ".subagent-chat-composer textarea",
    )!;
    expect(makiTextarea).not.toBeNull();
    await React.act(async () => {
      setTextareaValue(makiTextarea, "Also list hidden files");
    });
    await React.act(async () => {
      container
        .querySelector<HTMLButtonElement>('button[aria-label="Send message"]')!
        .click();
    });
    await settle();
    expect(
      calls.find((call) => call.method === "agent_chat.task.send")?.params,
    ).toEqual({
      pane_id: "pane-maki",
      agent_id: "call_1",
      text: "Also list hidden files",
    });
    // A read Maki refuses after it once answered (a subagent it has not
    // heard from yet) keeps the composer.
    taskStateReply = { ok: false, error: "no subagent with task id call_1" };
    await React.act(async () => {
      container
        .querySelector<HTMLButtonElement>('button[aria-label="Stop subagent"]')!
        .click();
    });
    await settle();
    expect(
      calls.find((call) => call.method === "agent_chat.task.stop")?.params,
    ).toEqual({ pane_id: "pane-maki", task_id: "call_1" });
    expect(
      calls.filter((call) => call.method === "agent_chat.task.state").length,
    ).toBeGreaterThan(1);
    expect(container.querySelector(".subagent-chat-readonly")).toBeNull();
    expect(
      container.querySelector(".subagent-chat-composer textarea"),
    ).not.toBeNull();

    // 5. SubagentChatView (Maki without task control): read-only, saying why.
    calls.length = 0;
    taskStateReply = {
      ok: false,
      error:
        "This Maki version cannot take messages for its subagents; update Maki",
    };
    await React.act(async () => {
      root.render(
        <SubagentChatView
          key="maki-old"
          pane={makiPane}
          task={makiTask}
          parentTitle="Maki Session"
          mobile={false}
          onClose={onClose}
        />,
      );
    });
    await settle();
    expect(container.querySelector("textarea")).toBeNull();
    expect(container.textContent).toContain(
      "Read-only subagent view: This Maki version cannot take messages for its subagents; update Maki",
    );

    // Clean unmount stops any active timers.
    await React.act(async () => {
      root.unmount();
    });
  });
}

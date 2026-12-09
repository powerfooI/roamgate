import { expect, test } from "bun:test";
import * as React from "react";
import type { AgentTask } from "../agentTasks";

if (process.env.ROAMGATE_SUBAGENT_KEYS_DOM_TEST !== "1") {
  test("subagent keyboard shortcuts in an isolated DOM runtime", async () => {
    const child = Bun.spawn([process.execPath, "test", import.meta.path], {
      env: { ...process.env, ROAMGATE_SUBAGENT_KEYS_DOM_TEST: "1" },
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

  test("a chat's subagents by keys: previous, next, parent, tree", async () => {
    await setupDom();
    const { initializeLayoutPreferences } = await import(
      "../layoutPreferences"
    );
    initializeLayoutPreferences();
    const {
      SubagentHeaderBar,
      SubagentPopover,
      SubagentSwipeArea,
      subagentTreeAnchor,
      useSubagentKeys,
      useSubagentList,
    } = await import("./SubagentTree");
    const { createRoot } = await import("react-dom/client");

    const started = new Date(Date.now() - 60_000).toISOString();
    const ended = new Date(Date.now() - 30_000).toISOString();
    const tasks: AgentTask[] = [
      { id: "cmd", kind: "command", title: "cargo test", status: "running" },
      {
        id: "sub-done",
        kind: "agent",
        title: "Salute",
        name: "salute",
        status: "completed",
        startedAt: started,
        endedAt: ended,
      },
      {
        id: "sub-run",
        kind: "agent",
        title: "Tricks",
        name: "tricks",
        status: "running",
        startedAt: started,
      },
      {
        id: "sub-fail",
        kind: "agent",
        title: "Landing",
        name: "landing",
        status: "failed",
        startedAt: started,
        endedAt: ended,
      },
    ];

    let enabled = true;
    const selections: (string | null)[] = [];
    function Harness() {
      const [activeId, setActiveId] = React.useState<string | null>(null);
      const [anchor, setAnchor] = React.useState<HTMLElement | null>(null);
      const [steps, setSteps] = React.useState(0);
      const headerRef = React.useRef<HTMLElement>(null);
      const list = useSubagentList(tasks, activeId, "scope");
      const order = [null, ...list.items.map((task) => task.id)];
      const select = (id: string | null) => {
        selections.push(id);
        setActiveId(id);
      };
      const toggle = (next: HTMLElement) =>
        setAnchor((current) => (current ? null : next));
      // As the chat's drawer wires them.
      useSubagentKeys({
        enabled,
        order,
        activeId,
        onSelect: (id) => {
          select(id);
          setAnchor(null);
        },
        onToggleTree: () => {
          const found = subagentTreeAnchor(headerRef.current);
          if (found) toggle(found);
        },
        onStep: () => setSteps((count) => count + 1),
      });
      return (
        <div>
          <header ref={headerRef}>
            <SubagentHeaderBar
              list={list}
              activeId={activeId}
              parentLabel="gym"
              onSelect={select}
              onOpenTree={toggle}
              treeOpen={anchor !== null}
            />
            {anchor ? (
              <SubagentPopover
                list={list}
                activeId={activeId}
                parentLabel="gym"
                onSelect={select}
                onClose={() => setAnchor(null)}
                anchor={anchor}
              />
            ) : null}
          </header>
          <SubagentSwipeArea
            enabled={false}
            order={order}
            activeId={activeId}
            onSelect={select}
            steps={steps}
          >
            <div className="chat-body" data-active={activeId ?? "parent"} />
          </SubagentSwipeArea>
          <div className="agent-history-composer">
            <textarea className="composer-box" />
          </div>
          <input className="other-field" />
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
        return 0;
      },
    });
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get(this: HTMLElement) {
        return this.tagName === "HEADER" ? headerWidth : 0;
      },
    });

    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    await React.act(async () => {
      root.render(<Harness />);
    });

    const shown = () =>
      container.querySelector(".chat-body")!.getAttribute("data-active");
    const dots = () =>
      container
        .querySelector(".subagent-swipe-dots")
        ?.getAttribute("aria-label") ?? null;
    const popover = () =>
      document.body.querySelector<HTMLElement>(".subagent-popover");
    const press = async (
      init: { key: string; code: string; shiftKey?: boolean },
      target: EventTarget = document.body,
    ) => {
      const event = new KeyboardEvent("keydown", {
        ...init,
        altKey: true,
        bubbles: true,
        cancelable: true,
      });
      await React.act(async () => {
        target.dispatchEvent(event);
      });
      return event.defaultPrevented;
    };
    const next = { key: "]", code: "BracketRight" };
    const previous = { key: "[", code: "BracketLeft" };
    const parent = { key: "{", code: "BracketLeft", shiftKey: true };
    const tree = { key: "s", code: "KeyS" };

    // The header's buttons name the keys.
    const countButton = container.querySelector<HTMLElement>(
      "button.subagent-switcher.is-parent",
    )!;
    expect(countButton.title).toContain("(Alt+S)");
    expect(dots()).toBeNull();

    // Alt+] walks the swipe's order: running first, then the finished ones,
    // with the dots saying where; it stops at the end.
    expect(await press(next)).toBe(true);
    expect(shown()).toBe("sub-run");
    expect(dots()).toBe("2 of 4");
    const back = container.querySelector<HTMLElement>(
      ".subagent-switcher-back",
    )!;
    expect(back.title).toBe("Back to gym (Alt+Shift+[)");
    expect(
      container.querySelector<HTMLElement>(".subagent-switcher-open")!.title,
    ).toBe("tricks: all the subagents (Alt+S)");
    await press(next);
    expect(shown()).toBe("sub-done");
    await press(next);
    expect(shown()).toBe("sub-fail");
    expect(dots()).toBe("4 of 4");
    const before = selections.length;
    expect(await press(next)).toBe(true);
    expect(shown()).toBe("sub-fail");
    expect(selections.length).toBe(before);

    // Alt+[ steps back.
    await press(previous);
    expect(shown()).toBe("sub-done");
    expect(dots()).toBe("3 of 4");

    // Alt+Shift+[ goes back to the session; Alt+[ stops there.
    await press(parent);
    expect(shown()).toBe("parent");
    expect(dots()).toBe("1 of 4");
    await press(previous);
    expect(shown()).toBe("parent");

    // Alt+S opens the tree's popover under the count, its shown row
    // focused; the arrows and Enter pick one; Alt+S again closes it.
    await press(tree);
    expect(popover()).not.toBeNull();
    expect(document.activeElement?.className).toContain("is-parent");
    await React.act(async () => {
      document.activeElement!.dispatchEvent(
        new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }),
      );
    });
    await React.act(async () => {
      document.activeElement!.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
      );
    });
    expect(shown()).toBe("sub-run");
    expect(popover()).toBeNull();
    await press(tree);
    expect(popover()).not.toBeNull();
    // From inside the popover, Alt+S closes it.
    await press(tree, document.activeElement!);
    expect(popover()).toBeNull();
    // A step closes an open tree.
    await press(tree);
    expect(popover()).not.toBeNull();
    await press(next, document.activeElement!);
    expect(shown()).toBe("sub-done");
    expect(popover()).toBeNull();

    // From the chat's message box they work too; another field keeps them.
    const box = container.querySelector<HTMLTextAreaElement>(".composer-box")!;
    expect(await press(previous, box)).toBe(true);
    expect(shown()).toBe("sub-run");
    const field = container.querySelector<HTMLInputElement>(".other-field")!;
    expect(await press(previous, field)).toBe(false);
    expect(shown()).toBe("sub-run");

    // Not under a dialog.
    const modal = document.createElement("div");
    modal.className = "modal-backdrop";
    document.body.append(modal);
    expect(await press(parent)).toBe(false);
    expect(shown()).toBe("sub-run");
    modal.remove();

    // Another pane has the focus: the keys are not this chat's.
    enabled = false;
    await React.act(async () => {
      root.render(<Harness />);
    });
    expect(await press(parent)).toBe(false);
    expect(await press(tree)).toBe(false);
    expect(shown()).toBe("sub-run");
    enabled = true;
    await React.act(async () => {
      root.render(<Harness />);
    });
    expect(await press(parent)).toBe(true);
    expect(shown()).toBe("parent");

    // With room for the tabs: the parent's tab names its key, each tab the
    // steps', and Alt+S hangs the tree under the tabs.
    headerWidth = 2000;
    await React.act(async () => {
      window.dispatchEvent(new Event("resize"));
    });
    const parentTab = container.querySelector<HTMLElement>(
      ".subagent-tabs-list .subagent-tree-parent",
    )!;
    expect(parentTab.title).toBe("Main chat: gym (Alt+Shift+[)");
    expect(
      container.querySelector<HTMLElement>(
        '.subagent-tabs-list [data-subagent-id="sub-run"] [role="tab"]',
      )!.title,
    ).toContain("Previous / next: Alt+[ / Alt+]");
    await press(tree);
    expect(popover()).not.toBeNull();
    expect(
      container.querySelector(".subagent-tabs-list")!.contains(parentTab),
    ).toBe(true);
    await press(next, document.activeElement!);
    expect(shown()).toBe("sub-run");
    expect(popover()).toBeNull();
    expect(
      container
        .querySelector('.subagent-tabs-list [data-subagent-id="sub-run"]')!
        .classList.contains("is-active"),
    ).toBe(true);

    await React.act(async () => root.unmount());
  });
}

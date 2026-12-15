import { expect, spyOn, test } from "bun:test";
import { Window } from "happy-dom";
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { __storeTesting, store } from "../store";

// Isolate browser globals and React's module graph from other Bun tests.
if (process.env.ROAMGATE_WORKSPACE_TAB_ROWS_DOM_TEST !== "1") {
  test("workspace tab rows in an isolated runtime", async () => {
    const child = Bun.spawn([process.execPath, "test", import.meta.path], {
      env: { ...process.env, ROAMGATE_WORKSPACE_TAB_ROWS_DOM_TEST: "1" },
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
  test("shows tabs without an agent under their workspace", async () => {
    const browser = new Window({ url: "http://localhost" });
    const originals = new Map<string, PropertyDescriptor | undefined>();
    for (const [key, value] of Object.entries({
      window: browser,
      document: browser.document,
      navigator: browser.navigator,
      HTMLElement: browser.HTMLElement,
      HTMLInputElement: browser.HTMLInputElement,
      Element: browser.Element,
      Node: browser.Node,
      NodeFilter: browser.NodeFilter,
      Event: browser.Event,
      CustomEvent: browser.CustomEvent,
      MutationObserver: browser.MutationObserver,
      ResizeObserver: browser.ResizeObserver,
      getComputedStyle: browser.getComputedStyle.bind(browser),
      requestAnimationFrame: browser.requestAnimationFrame.bind(browser),
      cancelAnimationFrame: browser.cancelAnimationFrame.bind(browser),
      localStorage: browser.localStorage,
      sessionStorage: browser.sessionStorage,
      IS_REACT_ACT_ENVIRONMENT: true,
    })) {
      originals.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
      Object.defineProperty(globalThis, key, {
        value,
        configurable: true,
        writable: true,
      });
    }
    // Radix checks for a document when its portal module is loaded.
    const { WorkspaceTree } = await import("./WorkspaceTree");
    const previousState = store.get();
    const mocks: { mockRestore(): void }[] = [];
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const emit = async (key: string) => {
      await act(async () => {
        browser.dispatchEvent(
          new browser.StorageEvent("storage", {
            key,
            storageArea: browser.localStorage,
          }),
        );
      });
    };
    const write = async (key: string, value: string) => {
      browser.localStorage.setItem(`roamgate:${key}`, value);
      await emit(`roamgate:${key}`);
    };
    const rows = () => [...container.querySelectorAll(".workspace-tab-row")];
    const rowTexts = () => rows().map((row) => row.textContent);
    const viewOptions = () =>
      container.querySelector<HTMLButtonElement>(
        '.panel-head [aria-label="Workspace view options"]',
      )!;
    const option = (value: string) =>
      document.querySelector<HTMLInputElement>(
        `[role="dialog"] input[type="radio"][value="${value}"]`,
      )!;
    try {
      __storeTesting.replaceState({
        ...previousState,
        activeConnectionId: "alpha",
        workspaces: [
          {
            workspace_id: "w1",
            number: 1,
            label: "Workspace",
            focused: true,
            pane_count: 3,
            tab_count: 3,
            agent_status: "working",
          },
        ],
        tabs: [
          ["t1", 1, "1", true],
          ["t2", 2, "2", false],
          ["t3", 3, "logs", false],
        ].map(([id, number, label, focused]) => ({
          tab_id: id as string,
          workspace_id: "w1",
          number: number as number,
          label: label as string,
          focused: focused as boolean,
          pane_count: 1,
          agent_status: "unknown",
        })),
        panes: [
          { id: "p1", tab: "t1", agent: "claude", cwd: undefined },
          { id: "p2", tab: "t2", agent: undefined, cwd: "/srv/app" },
          { id: "p3", tab: "t3", agent: undefined, cwd: undefined },
        ].map(({ id, tab, agent, cwd }) => ({
          pane_id: `w1:${id}`,
          terminal_id: id,
          workspace_id: "w1",
          tab_id: tab,
          focused: tab === "t1",
          agent,
          cwd,
          agent_status: agent ? "working" : "unknown",
          revision: 1,
        })),
      } as never);
      await act(async () =>
        root.render(
          createElement(WorkspaceTree, { onCreateWorkspace: () => {} }),
        ),
      );
      expect(viewOptions().getAttribute("aria-expanded")).toBe("false");
      await act(async () => viewOptions().click());
      expect(option("nested").checked).toBe(true);
      expect(option("Inline").checked).toBe(true);
      expect(rows()).toHaveLength(0);

      await act(async () => option("Expanded").click());
      expect(rowTexts()).toEqual(["Tab 2 · app", "logs"]);
      expect(
        browser.localStorage.getItem("roamgate:workspaceShowAllTabs"),
      ).toBe("true");

      const focusTab = spyOn(store, "focusTab").mockResolvedValue(
        undefined as never,
      );
      mocks.push(focusTab);
      await act(async () => (rows()[0] as HTMLElement).click());
      expect(focusTab).toHaveBeenCalledWith("t2");

      await act(async () => option("compact").click());
      expect(option("Expanded").closest("fieldset")?.disabled).toBe(true);
      expect(option("Inline").checked).toBe(true);
      expect(
        browser.localStorage.getItem("roamgate:workspaceShowAllTabs"),
      ).toBe("true");
      expect(rows()).toHaveLength(0);

      await write("workspaceAgentLayout", "nested");
      expect(option("Expanded").closest("fieldset")?.disabled).toBe(false);
      expect(option("Expanded").checked).toBe(true);
      expect(rowTexts()).toEqual(["Tab 2 · app", "logs"]);
      expect(rows()[0]?.getAttribute("aria-label")).toBe("Tab 2 · app");
      expect(rows()[1]?.getAttribute("aria-label")).toBe("Tab 3, logs");

      const loaded = store.get();
      __storeTesting.replaceState({
        ...loaded,
        tabs: loaded.tabs.map((t) => ({ ...t, focused: t.tab_id === "t2" })),
        panes: loaded.panes.map((p) => ({ ...p, focused: p.tab_id === "t2" })),
        layout: {
          panes: [{ pane_id: "w1:p2" }],
          focused_pane_id: "w1:p2",
        },
        selectedPaneId: "w1:p2",
      } as never);
      await act(async () =>
        root.render(
          createElement(WorkspaceTree, { onCreateWorkspace: () => {} }),
        ),
      );
      const stops = [
        ...container.querySelectorAll('[role="treeitem"][tabindex="0"]'),
      ];
      expect(stops).toHaveLength(1);
      expect(stops[0]).toBe(rows()[0]!);

      await write("workspaceAgentLayout", "separate");
      expect(rowTexts()).toEqual(["Tab 2 · app", "logs"]);
      await act(async () =>
        container
          .querySelector<HTMLElement>(".workspace-group-toggle")!
          .click(),
      );
      expect(rows()).toHaveLength(0);
      await act(async () =>
        container
          .querySelector<HTMLElement>(".workspace-group-toggle")!
          .click(),
      );
      expect(rows()).toHaveLength(2);

      await write("workspaceShowAllTabs", "false");
      expect(option("Inline").checked).toBe(true);
      expect(rows()).toHaveLength(0);
      await act(async () => viewOptions().click());
      expect(viewOptions().getAttribute("aria-expanded")).toBe("false");
    } finally {
      await act(async () => root.unmount());
      for (const mock of mocks) mock.mockRestore();
      container.remove();
      __storeTesting.replaceState(previousState);
      for (const [key, descriptor] of originals) {
        if (descriptor) Object.defineProperty(globalThis, key, descriptor);
        else delete (globalThis as Record<string, unknown>)[key];
      }
      await browser.happyDOM.close();
    }
  });
}

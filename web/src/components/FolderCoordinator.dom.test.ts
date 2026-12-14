import { expect, jest, spyOn, test } from "bun:test";
import { Window } from "happy-dom";
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import {
  applyWorkspaceTreeOp,
  emptyWorkspaceTree,
  type WorkspaceTree,
  type WorkspaceTreeOp,
} from "../../../shared/workspaceTree";
import { bridge } from "../api";
import { __storeTesting, store } from "../store";
import type { Pane, Workspace } from "../types";
import type { ConnectionAgentSessions } from "../useAllServerAgentSessions";
import { AGENT_LIST_SCOPE_STORAGE_KEY } from "../workspaceAgentLayout";
import { __workspaceTreeTesting } from "../workspaceTreeStore";
import { WorkspaceTree as WorkspaceTreeView } from "./WorkspaceTree";

function workspace(
  workspace_id: string,
  label: string,
  path: string,
  number: number,
): Workspace {
  return {
    workspace_id,
    number,
    label,
    focused: false,
    pane_count: 1,
    tab_count: 1,
    agent_status: "idle",
    worktree: {
      repo_key: label,
      repo_name: label,
      repo_root: path,
      checkout_path: path,
      is_linked_worktree: false,
    },
  };
}

function agent(
  workspace_id: string,
  pane_id: string,
  agent_status: string,
): Pane {
  return {
    pane_id,
    terminal_id: `${pane_id}:term`,
    workspace_id,
    tab_id: `${workspace_id}:t1`,
    focused: false,
    agent: "claude",
    agent_status,
    revision: 1,
  };
}

function snapshot(
  connection_id: string,
  workspaces: Workspace[],
  panes: Pane[],
): ConnectionAgentSessions {
  return {
    connection_id,
    connection_generation: 1,
    agents: null,
    workspaces,
    tabs: workspaces.map((each) => ({
      tab_id: `${each.workspace_id}:t1`,
      workspace_id: each.workspace_id,
      number: 1,
      label: "main",
      focused: true,
      pane_count: 1,
      agent_status: "idle",
    })),
    panes,
  };
}

// Isolate browser globals and React's module graph from other Bun tests.
if (process.env.ROAMGATE_FOLDER_COORDINATOR_DOM_TEST !== "1") {
  test("a group's coordinator in an isolated runtime", async () => {
    const child = Bun.spawn([process.execPath, "test", import.meta.path], {
      env: { ...process.env, ROAMGATE_FOLDER_COORDINATOR_DOM_TEST: "1" },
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
  test("shows a group's coordinator on its row, opens it, removes it and starts one", async () => {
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
    const previousState = store.get();
    const mocks: { mockRestore(): void }[] = [];
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const mcpA = workspace("m1", "mcp-a", "/src/mcps/a", 1);
    const mcpB = workspace("m2", "mcp-b", "/src/mcps/b", 2);
    const coordinator = workspace("c1", "mcps coordinator", "/src/mcps", 3);
    let workspaces = [mcpA, mcpB, coordinator];
    let panes = [
      agent("m1", "p1", "working"),
      agent("m2", "p2", "idle"),
      agent("c1", "cp1", "blocked"),
    ];
    let tree: WorkspaceTree = (
      [
        { op: "create_group", id: "g1", label: "mcps", parent: null },
        ...[mcpA, mcpB].map((each) => ({
          op: "move",
          subject: {
            workspace: {
              connection_id: "alpha",
              path: each.worktree!.checkout_path,
              label: each.label,
              workspace_id: each.workspace_id,
            },
          },
          parent: { node: "g1" },
        })),
        {
          op: "set_coordinator",
          node: "g1",
          coordinator: {
            connection_id: "alpha",
            path: "/src/mcps",
            label: "mcps coordinator",
            workspace_id: "c1",
          },
        },
      ] as WorkspaceTreeOp[]
    ).reduce(applyWorkspaceTreeOp, emptyWorkspaceTree());
    const applied: WorkspaceTreeOp[][] = [];
    const calls: { method: string; params: Record<string, unknown> }[] = [];
    const labels = () =>
      [...container.querySelectorAll(".ws-label")].map(
        (each) => each.textContent,
      );
    const groupRow = () =>
      [...container.querySelectorAll<HTMLElement>("[role='treeitem']")].find(
        (each) => each.getAttribute("aria-label") === "Group mcps",
      )!;
    const menuItem = (label: string) =>
      [
        ...document.querySelectorAll<HTMLButtonElement>("[role='menuitem']"),
      ].find((each) => each.textContent === label);
    const button = (label: string) =>
      [...document.querySelectorAll<HTMLButtonElement>("button")].find(
        (each) => each.textContent === label,
      );
    const render = () =>
      act(async () =>
        root.render(
          createElement(WorkspaceTreeView, { onCreateWorkspace: () => {} }),
        ),
      );
    const refresh = async () => {
      __storeTesting.replaceState({
        ...store.get(),
        workspaces,
        tabs: snapshot("alpha", workspaces, []).tabs,
        panes,
      });
      await render();
      await act(async () => {
        jest.advanceTimersByTime(500);
      });
    };
    try {
      jest.useFakeTimers();
      browser.localStorage.setItem(
        `roamgate:${AGENT_LIST_SCOPE_STORAGE_KEY}`,
        "all",
      );
      const call = spyOn(bridge, "call").mockImplementation((async (
        method: string,
        params?: Record<string, unknown>,
      ) => {
        calls.push({ method, params: params ?? {} });
        if (method === "connections.agent_sessions")
          return { connections: [snapshot("alpha", workspaces, panes)] };
        if (method === "bridge.workspace_tree.apply") {
          const ops = params?.ops as WorkspaceTreeOp[];
          applied.push(ops);
          tree = ops.reduce(applyWorkspaceTreeOp, tree);
          return { tree };
        }
        if (method === "bridge.workspace_tree.get") return { tree };
        if (method === "bridge.work.board")
          return {
            projects: [
              {
                id: "mcps",
                name: "mcps",
                roots: [],
                done: { kind: "deployed" },
                coordinator: { session: "alpha/cp1" },
              },
            ],
            items: [],
          };
        if (method === "bridge.work.project.set")
          return { project: { id: "mcps", name: "mcps" } };
        return {};
      }) as never);
      const callConnection = spyOn(bridge, "callConnection").mockImplementation(
        (async (
          connectionId: string,
          method: string,
          params?: Record<string, unknown>,
        ) => {
          calls.push({ method, params: { connectionId, ...params } });
          if (method === "workspace.path")
            return { path: params?.path, error: null, directories: [] };
          if (method === "settings.profiles.get")
            return {
              profiles: [
                { name: "opus", agent: "claude", label: "Claude Opus" },
              ],
              default: "opus",
            };
          if (method === "workspace.create")
            return {
              workspace: { workspace_id: "c2" },
              root_pane: { pane_id: "cp2", workspace_id: "c2" },
            };
          if (method === "agent_profile.launch")
            return { profile: "opus", text: "claude --model opus" };
          return {};
        }) as never,
      );
      const focus = spyOn(store, "focusWorkspaceSource").mockResolvedValue(
        true,
      );
      mocks.push(call, callConnection, focus);
      __workspaceTreeTesting.set(tree);
      __storeTesting.replaceState({
        ...previousState,
        activeConnectionId: "alpha",
        serverRuntimeGeneration: 1,
        status: "connected",
        connectionPaused: false,
        lastRefresh: 1,
        connections: [
          {
            id: "alpha",
            label: "alpha",
            generation: 1,
            source: "test",
            is_default: true,
            state: "ready",
          },
        ],
      });
      await refresh();
      await render();

      // The coordinator is the group's, on its row: not listed, and not
      // counted among the group's workspaces.
      expect(labels()).toContain("mcp-a");
      expect(labels()).not.toContain("mcps coordinator");
      const badge = groupRow().querySelector<HTMLButtonElement>(
        ".workspace-tree-coordinator",
      )!;
      expect(badge.dataset.coordinatorState).toBe("asking");
      expect(badge.getAttribute("aria-label")).toBe(
        "Open coordinator mcps coordinator",
      );
      expect(
        groupRow()
          .querySelector(".workspace-tree-summary")
          ?.getAttribute("aria-label"),
      ).toBe("1 working");

      // The row opens its agent.
      await act(async () => groupRow().click());
      expect(focus).toHaveBeenLastCalledWith(
        expect.objectContaining({
          connectionId: "alpha",
          workspaceId: "c1",
          paneId: "cp1",
        }),
        { fromKnownList: true },
      );
      // The chevron still folds the group.
      await act(async () =>
        groupRow()
          .querySelector<HTMLButtonElement>(".workspace-group-toggle")!
          .click(),
      );
      expect(applied[applied.length - 1]).toEqual([
        { op: "set_collapsed", node: "g1", collapsed: true },
      ]);

      // Deleting the group asks about its coordinator.
      await act(async () => {
        groupRow().dispatchEvent(
          new browser.MouseEvent("contextmenu", {
            bubbles: true,
            clientX: 5,
            clientY: 5,
          }) as unknown as Event,
        );
      });
      expect(menuItem("Open coordinator")).toBeDefined();
      expect(menuItem("Add a coordinator…")).toBeUndefined();
      await act(async () => menuItem("Delete group…")!.click());
      expect(
        document.querySelector("[aria-label='Delete group mcps']"),
      ).not.toBeNull();
      await act(async () => button("Cancel")!.click());
      expect(applied[applied.length - 1]?.[0]?.op).toBe("set_collapsed");

      // Removing it while keeping its workspace: back in the list.
      await act(async () => {
        groupRow().dispatchEvent(
          new browser.MouseEvent("contextmenu", {
            bubbles: true,
            clientX: 5,
            clientY: 5,
          }) as unknown as Event,
        );
      });
      await act(async () => menuItem("Remove coordinator…")!.click());
      await act(async () => button("Keep its workspace")!.click());
      expect(applied[applied.length - 1]).toEqual([
        { op: "set_coordinator", node: "g1", coordinator: null },
      ]);
      expect(calls.some((each) => each.method === "workspace.close")).toBe(
        false,
      );
      await refresh();
      expect(labels()).toContain("mcps coordinator");
      expect(
        groupRow().querySelector(".workspace-tree-coordinator"),
      ).toBeNull();

      // Adding one: its workspace, its agent, the group's link to it, the
      // project it coordinates and its brief.
      await act(async () => {
        groupRow().dispatchEvent(
          new browser.MouseEvent("contextmenu", {
            bubbles: true,
            clientX: 5,
            clientY: 5,
          }) as unknown as Event,
        );
      });
      await act(async () => menuItem("Add a coordinator…")!.click());
      const dialog = document.querySelector<HTMLFormElement>(
        "[aria-label='Add a coordinator']",
      )!;
      expect(dialog).not.toBeNull();
      const inputs = [...dialog.querySelectorAll<HTMLInputElement>("input")];
      expect(inputs.map((each) => each.value)).toEqual([
        "mcps coordinator",
        "/src/mcps",
      ]);
      await act(async () => {
        jest.advanceTimersByTime(300);
      });
      await act(async () => {
        jest.advanceTimersByTime(10);
      });
      expect(dialog.textContent).toContain("Directory: /src/mcps");
      expect(dialog.textContent).toContain("Claude Opus");
      await act(async () => {
        dialog.dispatchEvent(
          new browser.Event("submit", {
            bubbles: true,
            cancelable: true,
          }) as unknown as Event,
        );
      });
      for (let turn = 0; turn < 5; turn++)
        await act(async () => {
          jest.advanceTimersByTime(10);
        });
      const sent = calls.filter((each) =>
        [
          "workspace.create",
          "agent_profile.launch",
          "pane.send_text",
          "bridge.work.project.set",
          "bridge.work.coordinator.brief",
        ].includes(each.method),
      );
      expect(sent.map((each) => each.method)).toEqual([
        "workspace.create",
        "agent_profile.launch",
        "pane.send_text",
        "bridge.work.project.set",
        "bridge.work.coordinator.brief",
      ]);
      expect(sent[0]!.params).toEqual({
        connectionId: "alpha",
        label: "mcps coordinator",
        cwd: "/src/mcps",
        focus: false,
      });
      expect(sent[2]!.params).toEqual({
        connectionId: "alpha",
        pane_id: "cp2",
        text: "claude --model opus\r",
      });
      expect(applied[applied.length - 1]).toEqual([
        {
          op: "set_coordinator",
          node: "g1",
          coordinator: {
            connection_id: "alpha",
            path: "/src/mcps",
            label: "mcps coordinator",
            workspace_id: "c2",
          },
        },
      ]);
      expect(sent[3]!.params).toEqual({
        name: "mcps",
        id: "mcps",
        roots: [
          { connectionId: "alpha", path: "/src/mcps/a" },
          { connectionId: "alpha", path: "/src/mcps/b" },
          { connectionId: "alpha", path: "/src/mcps" },
        ],
        coordinator: { session: "alpha/cp2" },
      });
      const brief = sent[4]!.params;
      expect(brief.connection_id).toBe("alpha");
      expect(brief.pane_id).toBe("cp2");
      expect(String(brief.text)).toContain("- mcp-a (alpha:/src/mcps/a)");
      expect(String(brief.text)).toContain("  - alpha/p1 (claude)");
      expect(focus).toHaveBeenLastCalledWith(
        expect.objectContaining({ workspaceId: "c2", paneId: "cp2" }),
        { fromKnownList: true },
      );
      expect(
        document.querySelector("[aria-label='Add a coordinator']"),
      ).toBeNull();

      // Herdr shows the new workspace: the group's row has it again.
      workspaces = [
        ...workspaces.filter((each) => each.workspace_id !== "c1"),
        workspace("c2", "mcps coordinator", "/src/mcps", 3),
      ];
      panes = [
        ...panes.filter((each) => each.workspace_id !== "c1"),
        agent("c2", "cp2", "working"),
      ];
      await refresh();
      expect(labels()).not.toContain("mcps coordinator");
      expect(
        groupRow().querySelector<HTMLElement>(".workspace-tree-coordinator")
          ?.dataset.coordinatorState,
      ).toBe("working");
      await act(async () => root.unmount());
    } finally {
      jest.useRealTimers();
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

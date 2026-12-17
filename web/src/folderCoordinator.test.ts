import { expect, test } from "bun:test";
import {
  applyWorkspaceTreeOp,
  emptyWorkspaceTree,
  liveWorkspaceKey,
  type WorkspaceTree,
  type WorkspaceTreeOp,
} from "../../shared/workspaceTree";
import {
  coordinatorBrief,
  coordinatorProjectRoots,
  coordinatorState,
  defaultCoordinatorDir,
  folderProject,
  folderSlug,
  resolveGroupCoordinators,
  staleCoordinatorProjects,
} from "./folderCoordinator";
import { EMPTY_TREE_SUMMARY } from "./workspaceTreeView";

function treeWith(ops: WorkspaceTreeOp[]): WorkspaceTree {
  return ops.reduce(applyWorkspaceTreeOp, emptyWorkspaceTree());
}

const mcps = treeWith([
  { op: "create_group", id: "g", label: "mcps", parent: null },
  {
    op: "set_coordinator",
    node: "g",
    coordinator: {
      connection_id: "desk",
      path: "/home/me/devel/mcps",
      label: "mcps coordinator",
      workspace_id: "w9",
    },
  },
]);

test("finds a group's coordinator by its path, past Herdr's new ids, and says so", () => {
  const live = new Map([
    [
      "desk",
      [
        { workspace_id: "w1", label: "mcp-a", path: "/home/me/devel/mcps/a" },
        {
          workspace_id: "w3",
          label: "mcps coordinator",
          path: "/home/me/devel/mcps",
        },
      ],
    ],
  ]);
  const found = resolveGroupCoordinators(mcps, live, new Set());
  expect(found.byGroup.get("g")).toEqual({
    state: "live",
    connectionId: "desk",
    workspaceId: "w3",
  });
  expect(found.byWorkspace.get(liveWorkspaceKey("desk", "w3"))).toBe("g");
  expect(found.refreshes).toEqual([
    {
      op: "set_coordinator",
      node: "g",
      coordinator: {
        connection_id: "desk",
        path: "/home/me/devel/mcps",
        label: "mcps coordinator",
        workspace_id: "w3",
      },
    },
  ]);
});

test("leaves the workspaces the tree holds, and an id alone, to others", () => {
  const live = new Map([
    [
      "desk",
      [
        {
          workspace_id: "w9",
          label: "something else",
          path: "/elsewhere",
        },
        {
          workspace_id: "w4",
          label: "mcps coordinator",
          path: "/home/me/devel/mcps",
        },
      ],
    ],
  ]);
  const taken = new Set([liveWorkspaceKey("desk", "w4")]);
  expect(resolveGroupCoordinators(mcps, live, taken).byGroup.get("g")).toEqual({
    state: "gone",
  });
  expect(
    resolveGroupCoordinators(mcps, new Map(), new Set()).byGroup.get("g"),
  ).toEqual({ state: "offline" });
});

test("says what the coordinator does", () => {
  const live = {
    state: "live" as const,
    connectionId: "desk",
    workspaceId: "w3",
  };
  expect(coordinatorState(live, EMPTY_TREE_SUMMARY)).toBe("idle");
  expect(coordinatorState(live, { ...EMPTY_TREE_SUMMARY, working: 1 })).toBe(
    "working",
  );
  expect(coordinatorState(live, { ...EMPTY_TREE_SUMMARY, waiting: 1 })).toBe(
    "waiting",
  );
  expect(
    coordinatorState(live, { ...EMPTY_TREE_SUMMARY, waiting: 1, blocked: 1 }),
  ).toBe("asking");
  expect(coordinatorState({ state: "gone" }, null)).toBe("gone");
});

test("starts in the group's common directory, else in ~/devel/<group>", () => {
  const on = (path: string, connectionId = "desk") => ({ connectionId, path });
  expect(
    defaultCoordinatorDir("mcps", "desk", [
      on("/home/me/devel/mcps/a"),
      on("/home/me/devel/mcps/b.wt/x"),
    ]),
  ).toBe("/home/me/devel/mcps");
  // One workspace: the directory around it.
  expect(
    defaultCoordinatorDir("mcps", "desk", [on("/home/me/devel/mcps/a")]),
  ).toBe("/home/me/devel/mcps");
  // Across machines, or only a home directory in common.
  expect(
    defaultCoordinatorDir("MCP Servers", "desk", [
      on("/home/me/devel/a"),
      on("/Users/me/b", "mac"),
    ]),
  ).toBe("~/devel/mcp-servers");
  expect(
    defaultCoordinatorDir("mcps", "desk", [on("/home/me/a"), on("/home/me/b")]),
  ).toBe("~/devel/mcps");
  expect(defaultCoordinatorDir("mcps", "desk", [])).toBe("~/devel/mcps");
  expect(folderSlug("  ")).toBe("coordinator");
});

test("briefs the coordinator with its workspaces and sessions", () => {
  const brief = coordinatorBrief({
    folder: "mcps",
    project: "mcps",
    address: "desk/w9:p1",
    members: [
      {
        label: "mcp-a",
        connectionId: "desk",
        connectionLabel: "Desktop",
        path: "/home/me/devel/mcps/a",
        sessions: [{ address: "desk/w1:p1", agent: "claude" }],
      },
      {
        label: "mcp-b",
        connectionId: "mac",
        connectionLabel: "Mac",
        sessions: [],
      },
    ],
  });
  expect(brief).toContain('"mcps" folder');
  expect(brief).toContain("Your session is desk/w9:p1.");
  expect(brief).toContain("- mcp-a (Desktop:/home/me/devel/mcps/a)");
  expect(brief).toContain("  - desk/w1:p1 (claude)");
  expect(brief).toContain("- mcp-b (Mac)\n  - no agent running");
  expect(brief).toContain("agent_sessions");
  expect(brief).toContain("agent_message");
  expect(brief).toContain('work_list (project "mcps")');
});

test("maps the group to its project, and adds the places it spans", () => {
  const project = {
    id: "mcps",
    name: "mcps",
    roots: [
      { connectionId: "desk", path: "/home/me/devel/mcps/a", auto: true },
    ],
    done: { kind: "deployed" as const },
  };
  expect(folderProject([project], "MCPS")).toBe(project);
  expect(folderProject([project], "other")).toBeNull();
  expect(
    coordinatorProjectRoots(project, [
      { connectionId: "desk", path: "/home/me/devel/mcps/a" },
      { connectionId: "mac", path: "/Users/me/b" },
      { connectionId: "mac" },
    ]),
  ).toEqual([
    { connectionId: "desk", path: "/home/me/devel/mcps/a" },
    { connectionId: "mac", path: "/Users/me/b" },
  ]);
});

test("follows a coordinator's new pane, leaving a live or distant one", () => {
  const project = (session?: string) => ({
    id: "mcps",
    name: "mcps",
    roots: [{ connectionId: "desk", path: "/home/me/devel/mcps" }],
    done: { kind: "deployed" as const },
    ...(session ? { coordinator: { session } } : {}),
  });
  const session = {
    folder: "MCPs",
    connectionId: "desk",
    path: "/home/me/devel/mcps",
    address: "desk/w2:p1",
  };
  const stale = (session_?: string, live: string[] = []) =>
    staleCoordinatorProjects([project(session_)], [session], new Set(live)).map(
      (each) => each.address,
    );
  expect(stale("desk/w9:p1")).toEqual(["desk/w2:p1"]);
  expect(stale()).toEqual(["desk/w2:p1"]);
  expect(stale("desk/w2:p1")).toEqual([]);
  expect(stale("desk/w9:p1", ["desk/w9:p1"])).toEqual([]);
  expect(stale("mac/w1:p1")).toEqual([]);
});

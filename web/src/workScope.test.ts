import { expect, test } from "bun:test";
import type { WorkItem, WorkProject } from "../../shared/work";
import {
  projectForWorkspace,
  readWorkScopeMemory,
  rememberWorkScope,
  rememberWorkWide,
  type WorkWorkspace,
  workWorkspaceFilter,
  workScopeFor,
  workTagCounts,
  workspaceScopeKey,
  withPlaceProject,
} from "./workScope";

const projects: WorkProject[] = [
  {
    id: "gst2",
    name: "gst2",
    roots: [
      { connectionId: "desktop", path: "/home/me/gstreamer/2.0/gstreamer" },
      { connectionId: "desktop", path: "/home/me/gstreamer/2.0" },
    ],
    done: {
      kind: "branch",
      root: "/home/me/gstreamer/2.0/gstreamer",
      branch: "main",
    },
  },
  {
    id: "roamgate",
    name: "roamgate",
    roots: [{ connectionId: "desktop", path: "/home/me/misc/roamgate" }],
    done: { kind: "deployed" },
  },
];

function workspace(
  checkoutPath: string,
  repoRoot: string | null = null,
  connectionId = "desktop",
): WorkWorkspace {
  return {
    connectionId,
    workspaceId: "w1",
    label: checkoutPath.split("/").pop() ?? checkoutPath,
    checkoutPath,
    repoRoot,
  };
}

function item(
  id: string,
  project: string,
  tags: string[],
  state: WorkItem["state"] = "open",
): WorkItem {
  return {
    id,
    project,
    title: id,
    state,
    tags,
    links: [],
    createdAt: "2026-11-20T10:00:00.000Z",
    updatedAt: "2026-11-20T10:00:00.000Z",
    by: "user",
  };
}

test("a workspace's project is the one whose root holds its checkout, a linked worktree by its repository", () => {
  expect(
    projectForWorkspace(workspace("/home/me/gstreamer/2.0/gst2-caps"), projects)
      ?.id,
  ).toBe("gst2");
  expect(
    projectForWorkspace(
      workspace(
        "/home/me/misc/roamgate.worktrees/work-view",
        "/home/me/misc/roamgate",
      ),
      projects,
    )?.id,
  ).toBe("roamgate");
  // Not a prefix of the path's words: roamgate.worktrees is not roamgate.
  expect(
    projectForWorkspace(
      workspace("/home/me/misc/roamgate.worktrees/work-view"),
      projects,
    ),
  ).toBeNull();
  // Another connection's same path is another checkout.
  expect(
    projectForWorkspace(
      workspace("/home/me/misc/roamgate", null, "mac"),
      projects,
    ),
  ).toBeNull();
  expect(projectForWorkspace(null, projects)).toBeNull();
});

test("the scope: the item's project, else the workspace's choice, its project, the last choice, all", () => {
  const memory = { byWorkspace: {} };
  const gst = workspace("/home/me/gstreamer/2.0/gst2-caps");
  expect(workScopeFor({ workspace: gst, projects, memory })).toEqual({
    scope: "gst2",
    why: "workspace",
  });
  expect(
    workScopeFor({
      workspace: gst,
      projects,
      memory,
      item: item("i1", "roamgate", []),
    }),
  ).toEqual({ scope: "roamgate", why: "item" });
  const chosenAll = { byWorkspace: { [workspaceScopeKey(gst)]: "all" } };
  expect(workScopeFor({ workspace: gst, projects, memory: chosenAll })).toEqual(
    {
      scope: null,
      why: "chosen",
    },
  );
  const chosenOther = {
    byWorkspace: { [workspaceScopeKey(gst)]: "roamgate" },
  };
  expect(
    workScopeFor({ workspace: gst, projects, memory: chosenOther }),
  ).toEqual({ scope: "roamgate", why: "chosen" });
  // A choice of a project gone since is not one.
  const chosenGone = { byWorkspace: { [workspaceScopeKey(gst)]: "old" } };
  expect(
    workScopeFor({ workspace: gst, projects, memory: chosenGone }),
  ).toEqual({ scope: "gst2", why: "workspace" });
  // A workspace in no project, and no workspace: the last choice, else all.
  const elsewhere = workspace("/home/me/other");
  expect(workScopeFor({ workspace: elsewhere, projects, memory })).toEqual({
    scope: null,
    why: "all",
  });
  expect(
    workScopeFor({
      workspace: elsewhere,
      projects,
      memory: { last: "gst2", byWorkspace: {} },
    }),
  ).toEqual({ scope: "gst2", why: "last" });
  expect(
    workScopeFor({
      workspace: null,
      projects,
      memory: { last: "all", byWorkspace: {} },
    }),
  ).toEqual({ scope: null, why: "last" });
  expect(workScopeFor({ workspace: null, projects, memory })).toEqual({
    scope: null,
    why: "all",
  });
});

test("a choice is remembered for the workspace and as the last one", () => {
  const stored = new Map<string, string>();
  const storage = {
    getItem: (key: string) => stored.get(key) ?? null,
    setItem: (key: string, value: string) => void stored.set(key, value),
  };
  const gst = workspace("/home/me/gstreamer/2.0/gst2-caps");
  let memory = readWorkScopeMemory(storage);
  expect(memory).toEqual({ byWorkspace: {} });
  memory = rememberWorkScope(memory, gst, null, storage);
  memory = rememberWorkScope(memory, null, "roamgate", storage);
  expect(readWorkScopeMemory(storage)).toEqual({
    last: "roamgate",
    byWorkspace: { [workspaceScopeKey(gst)]: "all" },
  });
  expect(workScopeFor({ workspace: gst, projects, memory })).toEqual({
    scope: null,
    why: "chosen",
  });
  expect(workScopeFor({ workspace: null, projects, memory })).toEqual({
    scope: "roamgate",
    why: "last",
  });
  // Garbage in the storage is no memory.
  storage.setItem("roamgate.work.scope", "{not json");
  expect(readWorkScopeMemory(storage)).toEqual({ byWorkspace: {} });
  storage.setItem(
    "roamgate.work.scope",
    '{"last":3,"byWorkspace":{"a":1,"b":"gst2"}}',
  );
  expect(readWorkScopeMemory(storage)).toEqual({ byWorkspace: { b: "gst2" } });
});

test("the tags by count, most used first (the search completes them)", () => {
  const items = [
    item("a", "gst2", ["caps", "pads", "docs"]),
    item("b", "gst2", ["caps", "rfc-0047"]),
    item("c", "gst2", ["caps", "pads"]),
    item("d", "gst2", ["bin"], "done"),
  ];
  expect(workTagCounts(items)).toEqual([
    { tag: "caps", count: 3 },
    { tag: "pads", count: 2 },
    { tag: "bin", count: 1 },
    { tag: "docs", count: 1 },
    { tag: "rfc-0047", count: 1 },
  ]);
});

test("the workspace filter: a worktree's board opens on its tag, a coordinator's on all", () => {
  const family: WorkProject[] = [
    {
      ...projects[0]!,
      parent: "gstreamer",
      coordinator: { session: "desktop/w32:p1" },
    },
    {
      id: "gstreamer",
      name: "gstreamer",
      roots: [{ connectionId: "desktop", path: "/home/me/gstreamer" }],
      done: { kind: "deployed" },
    },
  ];
  const video: WorkWorkspace = {
    connectionId: "desktop",
    workspaceId: "w36",
    label: "gst2-video",
    checkoutPath: null,
    repoRoot: null,
    cwds: ["/home/me/gstreamer/2.0/gst2-video"],
    paneIds: ["w36:p1"],
  };
  // No checkout: its panes' directories place it, the closest root wins.
  expect(projectForWorkspace(video, family)?.id).toBe("gst2");
  const memory = { byWorkspace: {} };
  expect(
    workWorkspaceFilter({
      workspace: video,
      projects: family,
      scope: "gst2",
      memory,
    }),
  ).toEqual({ tag: "ws:gst2-video", label: "gst2-video", on: true });
  // The parent's board narrows the same; another project's does not.
  expect(
    workWorkspaceFilter({
      workspace: video,
      projects: family,
      scope: "gstreamer",
      memory,
    })?.tag,
  ).toBe("ws:gst2-video");
  expect(
    workWorkspaceFilter({
      workspace: video,
      projects: family,
      scope: null,
      memory,
    }),
  ).toBeNull();
  // The coordinator's workspace: everything.
  const coordinator: WorkWorkspace = {
    ...video,
    workspaceId: "w32",
    label: "gst2",
    cwds: ["/home/me/gstreamer/2.0"],
    paneIds: ["w32:p1"],
  };
  expect(projectForWorkspace(coordinator, family)?.id).toBe("gst2");
  expect(
    workWorkspaceFilter({
      workspace: coordinator,
      projects: family,
      scope: "gst2",
      memory,
    }),
  ).toBeNull();
  // Removed there, it stays removed there (and is remembered).
  const saved: Record<string, string> = {};
  const storage = {
    setItem: (key: string, value: string) => {
      saved[key] = value;
    },
    getItem: (key: string) => saved[key] ?? null,
  };
  const wide = rememberWorkWide(memory, video, true, storage);
  expect(
    workWorkspaceFilter({
      workspace: video,
      projects: family,
      scope: "gst2",
      memory: wide,
    })?.on,
  ).toBe(false);
  expect(readWorkScopeMemory(storage).wide).toEqual([workspaceScopeKey(video)]);
  // Choosing a scope keeps it.
  expect(rememberWorkScope(wide, video, "gst2", storage).wide).toEqual(
    wide.wide,
  );
  const back = rememberWorkWide(wide, video, false, storage);
  expect(
    workWorkspaceFilter({
      workspace: video,
      projects: family,
      scope: "gst2",
      memory: back,
    })?.on,
  ).toBe(true);
});

test("a workspace's folder decides its board, whichever pane is focused: its checkout, else its main pane's directory", () => {
  const misc: WorkWorkspace = {
    connectionId: "desktop",
    workspaceId: "w9",
    label: "misc",
    checkoutPath: null,
    repoRoot: null,
    // Its main pane is in a folder no project holds; another in roamgate.
    cwds: ["/home/me/misc", "/home/me/misc/roamgate"],
    paneIds: ["w9:p1", "w9:p2"],
  };
  expect(projectForWorkspace(misc, projects)).toBeNull();
  // Its main pane in roamgate: roamgate's board.
  expect(
    projectForWorkspace(
      { ...misc, cwds: ["/home/me/misc/roamgate/web", "/home/me"] },
      projects,
    )?.id,
  ).toBe("roamgate");
  // A checkout decides over every pane.
  expect(
    projectForWorkspace(
      { ...misc, checkoutPath: "/home/me/elsewhere" },
      projects,
    ),
  ).toBeNull();
});

test("a workspace's own root holds that folder only: a workspace inside it has a board of its own", () => {
  const own: WorkProject[] = [
    ...projects,
    {
      id: "tasks",
      name: "tasks",
      roots: [{ connectionId: "mac", path: "/Users/me/tasks", auto: true }],
      done: { kind: "deployed" },
    },
  ];
  const at = (path: string): WorkWorkspace => ({
    ...workspace(path, null, "mac"),
    checkoutPath: null,
    cwds: [path],
  });
  expect(projectForWorkspace(at("/Users/me/tasks"), own)?.id).toBe("tasks");
  expect(
    projectForWorkspace(at("/Users/me/tasks/subtasks/gim"), own),
  ).toBeNull();
});

test("the server's place for a workspace no project holds: a project to be made is added, a project joined replaces its own", () => {
  const made: WorkProject = {
    id: "gim",
    name: "gim",
    roots: [{ connectionId: "mac", path: "/Users/me/gim", auto: true }],
    done: { kind: "deployed" },
  };
  expect(withPlaceProject(projects, null)).toBe(projects);
  expect(withPlaceProject(projects, made).map((each) => each.id)).toEqual([
    "gst2",
    "roamgate",
    "gim",
  ]);
  const joined: WorkProject = {
    ...projects[1]!,
    roots: [
      ...projects[1]!.roots,
      { connectionId: "mac", path: "/Users/me/roamgate", auto: true },
    ],
  };
  const merged = withPlaceProject(projects, joined);
  expect(merged.map((each) => each.id)).toEqual(["gst2", "roamgate"]);
  expect(
    projectForWorkspace(workspace("/Users/me/roamgate", null, "mac"), merged)
      ?.id,
  ).toBe("roamgate");
});

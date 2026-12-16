import { expect, test } from "bun:test";
import type { WorkItem, WorkProject } from "../../shared/work";
import { workSwitchLine, workWorkspaceOf } from "./workSwitcher";

const projects: WorkProject[] = [
  {
    id: "gstreamer",
    name: "gstreamer",
    roots: [{ connectionId: "desktop", path: "/g/gstreamer" }],
    done: { kind: "deployed" },
  },
  {
    id: "gst2",
    name: "gst2",
    roots: [{ connectionId: "desktop", path: "/g/2.0" }],
    done: { kind: "deployed" },
    parent: "gstreamer",
  },
];

function item(id: string, project: string, state: WorkItem["state"]): WorkItem {
  return {
    id,
    project,
    title: id,
    state,
    tags: [],
    links: [],
    createdAt: "2026-12-01T10:00:00.000Z",
    updatedAt: "2026-12-01T10:00:00.000Z",
    by: "user",
  };
}

const items = [
  item("a", "gstreamer", "you"),
  item("b", "gst2", "open"),
  item("c", "gst2", "you"),
  item("d", "gst2", "done"),
];

test("a workspace's row on the Work board: its board's project and that project's open and For you items, its subprojects' with a parent's", () => {
  const panes = [
    { workspace_id: "w1", pane_id: "w1:p1", cwd: "/g/2.0/caps" },
    { workspace_id: "w2", pane_id: "w2:p1", cwd: "/g/gstreamer" },
  ];
  const caps = workWorkspaceOf(
    "desktop",
    { workspace_id: "w1", label: "gst2-caps" },
    panes,
  );
  expect(caps).toMatchObject({
    checkoutPath: null,
    cwds: ["/g/2.0/caps"],
    paneIds: ["w1:p1"],
  });
  expect(workSwitchLine(caps, { projects, items })).toBe(
    "gst2 · 2 open · 1 for you",
  );
  const gst = workWorkspaceOf(
    "desktop",
    {
      workspace_id: "w2",
      label: "gst",
      worktree: {
        checkout_path: "/g/gstreamer",
        repo_root: "/g/gstreamer",
      } as never,
    },
    panes,
  );
  expect(workSwitchLine(gst, { projects, items })).toBe(
    "gstreamer · 3 open · 2 for you",
  );
});

test("a workspace no project holds yet: its own board, with no item", () => {
  const misc = workWorkspaceOf(
    "desktop",
    { workspace_id: "w3", label: "misc" },
    [{ workspace_id: "w3", pane_id: "w3:p1", cwd: "/home/me" }],
  );
  expect(workSwitchLine(misc, { projects, items })).toBe("misc: no item yet");
});

test("a workspace elsewhere named as a project shows that project's board", () => {
  const gst2 = workWorkspaceOf("mac", { workspace_id: "w4", label: "gst2" }, [
    { workspace_id: "w4", pane_id: "w4:p1", cwd: "/Users/me/gst2" },
  ]);
  expect(workSwitchLine(gst2, { projects, items })).toBe(
    "gst2 · 2 open · 1 for you",
  );
});

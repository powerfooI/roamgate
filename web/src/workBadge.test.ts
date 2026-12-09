import { expect, test } from "bun:test";
import type { WorkBoard, WorkItem, WorkProject } from "../../shared/work";
import { workBadgeCounts, workBadgeTitle } from "./workBadge";
import type { WorkWorkspace } from "./workScope";

const project = (id: string, path: string, parent?: string): WorkProject => ({
  id,
  name: id,
  roots: [{ connectionId: "local", path }],
  done: { kind: "deployed" },
  ...(parent ? { parent } : {}),
});

const item = (id: string, projectId: string, state: string) =>
  ({
    id,
    project: projectId,
    title: id,
    state,
    tags: [],
    links: [],
    createdAt: "2026-12-09T10:00:00.000Z",
    updatedAt: "2026-12-09T10:00:00.000Z",
    by: "agent",
  }) as WorkItem;

const board: WorkBoard = {
  projects: [
    project("gim", "/home/me/gim"),
    project("roamgate", "/home/me/roamgate"),
    project("voice", "/home/me/voice", "roamgate"),
  ],
  items: [
    item("g1", "gim", "you"),
    item("g2", "gim", "done"),
    item("r1", "roamgate", "you"),
    item("r2", "roamgate", "you"),
    item("v1", "voice", "you"),
    item("v2", "voice", "doing"),
  ],
} as WorkBoard;

const workspace = (checkoutPath: string): WorkWorkspace => ({
  connectionId: "local",
  workspaceId: "w1",
  label: checkoutPath.split("/").pop()!,
  checkoutPath,
  repoRoot: null,
});

const memory = { byWorkspace: {} };

test("the badge counts the workspace's board, its subprojects too; the total is every board's", () => {
  expect(workBadgeCounts(board, workspace("/home/me/gim"), { memory })).toEqual(
    { here: 1, all: 4 },
  );
  expect(
    workBadgeCounts(board, workspace("/home/me/roamgate"), { memory }),
  ).toEqual({ here: 3, all: 4 });
  expect(workBadgeTitle({ here: 1, all: 4 })).toBe(
    "1 for you here, 4 on all boards",
  );
  expect(workBadgeTitle({ here: 4, all: 4 })).toBe("4 for you");
  expect(workBadgeTitle({ here: 0, all: 0 })).toBeUndefined();
});

test("the badge follows the scope the board shows: the one picked there, or every project", () => {
  const gim = workspace("/home/me/gim");
  const key = "local:/home/me/gim";
  expect(
    workBadgeCounts(board, gim, {
      memory,
      shown: { key, scope: "roamgate" },
    }).here,
  ).toBe(3);
  expect(
    workBadgeCounts(board, gim, { memory, shown: { key, scope: null } }).here,
  ).toBe(4);
  // Another workspace's board shown: this one's own.
  expect(
    workBadgeCounts(board, gim, {
      memory,
      shown: { key: "local:/home/me/roamgate", scope: "roamgate" },
    }).here,
  ).toBe(1);
  // Chosen there earlier (the board not drawn): that scope.
  expect(
    workBadgeCounts(board, gim, {
      memory: { byWorkspace: { [key]: "roamgate" } },
    }).here,
  ).toBe(3);
  expect(workBadgeCounts(null, gim, { memory })).toEqual({ here: 0, all: 0 });
});

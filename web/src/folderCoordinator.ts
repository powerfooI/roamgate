import type { WorkProject, WorkRoot } from "../../shared/work";
import {
  type LiveWorkspaceIdentity,
  liveWorkspaceKey,
  type WorkspaceRef,
  type WorkspaceTree,
  type WorkspaceTreeOp,
} from "../../shared/workspaceTree";
import type { TreeSummary } from "./workspaceTreeView";

/**
 * A sidebar group's coordinator: an agent in a workspace of its own that
 * coordinates the group's workspaces. The group node names its workspace
 * (`coordinator`); the workspace is not one of the group's and is not
 * listed with the others: the group's row shows it.
 */

export type ResolvedCoordinator =
  | { state: "live"; connectionId: string; workspaceId: string }
  | { state: "offline" }
  | { state: "gone" };

export type ResolvedCoordinators = {
  /** Each group with a coordinator, by its node id. */
  byGroup: Map<string, ResolvedCoordinator>;
  /** `liveWorkspaceKey` of each live coordinator workspace, to its group. */
  byWorkspace: Map<string, string>;
  /** set_coordinator ops for the refs whose id, label or path moved. */
  refreshes: WorkspaceTreeOp[];
};

/**
 * Matches the groups' coordinators with the live workspaces, past those
 * the tree's workspace nodes hold (`taken`). A path or a label must match:
 * an id alone is only a hint after Herdr restarts.
 */
export function resolveGroupCoordinators(
  tree: WorkspaceTree,
  live: ReadonlyMap<string, readonly LiveWorkspaceIdentity[]>,
  taken: ReadonlySet<string>,
): ResolvedCoordinators {
  const byGroup = new Map<string, ResolvedCoordinator>();
  const byWorkspace = new Map<string, string>();
  const refreshes: WorkspaceTreeOp[] = [];
  for (const node of tree.nodes) {
    if (node.kind !== "group" || !node.coordinator) continue;
    const ref = node.coordinator;
    const workspaces = live.get(ref.connection_id);
    if (!workspaces) {
      byGroup.set(node.id, { state: "offline" });
      continue;
    }
    let best: LiveWorkspaceIdentity | null = null;
    let bestScore = 0;
    for (const each of workspaces) {
      const key = liveWorkspaceKey(ref.connection_id, each.workspace_id);
      if (taken.has(key) || byWorkspace.has(key)) continue;
      const path = !!ref.path && each.path === ref.path;
      const label = !!ref.label && each.label === ref.label;
      if (!path && !label) continue;
      const score =
        (path ? 4 : 0) +
        (label ? 2 : 0) +
        (each.workspace_id === ref.workspace_id ? 1 : 0);
      if (score > bestScore) {
        best = each;
        bestScore = score;
      }
    }
    if (!best) {
      byGroup.set(node.id, { state: "gone" });
      continue;
    }
    byGroup.set(node.id, {
      state: "live",
      connectionId: ref.connection_id,
      workspaceId: best.workspace_id,
    });
    byWorkspace.set(
      liveWorkspaceKey(ref.connection_id, best.workspace_id),
      node.id,
    );
    if (
      best.workspace_id !== ref.workspace_id ||
      best.label !== ref.label ||
      (best.path && best.path !== ref.path)
    )
      refreshes.push({
        op: "set_coordinator",
        node: node.id,
        coordinator: {
          connection_id: ref.connection_id,
          ...((best.path ?? ref.path) ? { path: best.path ?? ref.path } : {}),
          ...(best.label ? { label: best.label } : {}),
          workspace_id: best.workspace_id,
        },
      });
  }
  return { byGroup, byWorkspace, refreshes };
}

export type CoordinatorState =
  | "working"
  | "background"
  | "asking"
  | "waiting"
  | "idle"
  | "gone"
  | "offline";

/** What the group's row says of its coordinator. */
export function coordinatorState(
  resolved: ResolvedCoordinator,
  summary: TreeSummary | null,
): CoordinatorState {
  if (resolved.state !== "live") return resolved.state;
  if (!summary) return "idle";
  if (summary.blocked) return "asking";
  if (summary.waiting) return "waiting";
  if (summary.working) return "working";
  if (summary.background) return "background";
  return "idle";
}

export const COORDINATOR_STATE_LABEL: Record<CoordinatorState, string> = {
  working: "working",
  background: "idle, work running in the background",
  asking: "asks you something",
  waiting: "waits on you",
  idle: "idle",
  gone: "its workspace is closed",
  offline: "its server is not connected",
};

/** A group's name as a directory name. */
export function folderSlug(label: string): string {
  const slug = label
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9._-]+/g, "-")
    .replace(/^[-.]+|-+$/g, "");
  return slug || "coordinator";
}

/** A home directory or the root: too wide a place for a coordinator. */
function tooWide(path: string): boolean {
  return (
    path === "/" ||
    /^\/(?:var\/)?home(?:\/[^/]+)?$/.test(path) ||
    /^\/Users(?:\/[^/]+)?$/.test(path) ||
    path === "/root" ||
    /^[A-Za-z]:[/\\]?$/.test(path)
  );
}

function parentOf(path: string): string {
  const trimmed = path.replace(/\/+$/, "");
  const at = trimmed.lastIndexOf("/");
  return at <= 0 ? "/" : trimmed.slice(0, at);
}

/**
 * The directory a group's coordinator starts in by default: the common
 * parent of the group's workspaces when they are all on the connection
 * it runs on, else `~/devel/<group>` there.
 */
export function defaultCoordinatorDir(
  folder: string,
  connectionId: string,
  members: readonly { connectionId: string; path?: string }[],
): string {
  const fallback = `~/devel/${folderSlug(folder)}`;
  const paths = members.map((member) => member.path).filter(Boolean);
  if (
    !paths.length ||
    members.some((member) => member.connectionId !== connectionId) ||
    paths.some((path) => !path!.startsWith("/"))
  )
    return fallback;
  const split = paths.map((path) =>
    path!.replace(/\/+$/, "").split("/").filter(Boolean),
  );
  let common = split[0]!;
  for (const parts of split.slice(1)) {
    let at = 0;
    while (at < common.length && at < parts.length && common[at] === parts[at])
      at++;
    common = common.slice(0, at);
  }
  let dir = `/${common.join("/")}`;
  // One workspace, or all in one checkout: the directory around them.
  if (split.every((parts) => parts.length === common.length))
    dir = parentOf(dir);
  return tooWide(dir) ? fallback : dir;
}

export type CoordinatorMember = {
  label: string;
  connectionId: string;
  connectionLabel: string;
  path?: string;
  /** Its agents: `connection/pane` addresses and what runs there. */
  sessions: { address: string; agent?: string }[];
};

/** The coordinator's first message: what it coordinates, and how. */
export function coordinatorBrief(options: {
  folder: string;
  project: string;
  address: string;
  members: readonly CoordinatorMember[];
}): string {
  const { folder, project, address, members } = options;
  const lines = [
    `You are the coordinator of the "${folder}" folder of Roamgate's sidebar, and of the "${project}" project on the Work board. Your session is ${address}.`,
    "",
    "You coordinate the development across these workspaces (their agents' sessions are what agent_sessions lists and agent_message reaches):",
  ];
  if (!members.length) lines.push("- (none yet: the folder is empty)");
  for (const member of members) {
    const where = [member.connectionLabel, member.path]
      .filter(Boolean)
      .join(":");
    lines.push(`- ${member.label}${where ? ` (${where})` : ""}`);
    for (const session of member.sessions)
      lines.push(
        `  - ${session.address}${session.agent ? ` (${session.agent})` : ""}`,
      );
    if (!member.sessions.length) lines.push("  - no agent running");
  }
  lines.push(
    "",
    `Use agent_sessions to see their state, agent_message to ask or hand work to them, and work_list (project "${project}") for the board: its items nobody owns come to you. Keep the board true as the work moves. Workspaces added to the folder later are yours to coordinate too: agent_sessions shows them.`,
    "",
    "Start by reading the board and the sessions, then say in a few lines where things stand.",
  );
  return lines.join("\n");
}

/**
 * The project's roots once the coordinator joins: the ones it had, the
 * group's workspaces' and the coordinator's directory, at most 20.
 */
export function coordinatorProjectRoots(
  existing: WorkProject | null,
  places: readonly { connectionId: string; path?: string }[],
): { connectionId: string; path: string }[] {
  const out: { connectionId: string; path: string }[] = [];
  const add = (root: { connectionId: string; path?: string }) => {
    if (!root.path) return;
    if (
      out.some(
        (each) =>
          each.connectionId === root.connectionId && each.path === root.path,
      )
    )
      return;
    out.push({ connectionId: root.connectionId, path: root.path });
  };
  for (const root of existing?.roots ?? ([] as WorkRoot[])) add(root);
  for (const place of places) add(place);
  return out.slice(0, 20);
}

/** The project a group maps to: by its name, case aside. */
export function folderProject(
  projects: readonly WorkProject[],
  folder: string,
): WorkProject | null {
  const name = folder.trim().toLowerCase();
  return (
    projects.find(
      (project) => project.name.toLowerCase() === name || project.id === name,
    ) ?? null
  );
}

/** A ref naming the coordinator's workspace in the tree. */
export function coordinatorRef(options: {
  connectionId: string;
  workspaceId: string;
  label: string;
  path?: string;
}): WorkspaceRef {
  return {
    connection_id: options.connectionId,
    ...(options.path ? { path: options.path } : {}),
    ...(options.label ? { label: options.label } : {}),
    workspace_id: options.workspaceId,
  };
}

/** A group's live coordinator, as its project should name it. */
export type CoordinatorSession = {
  folder: string;
  connectionId: string;
  path?: string;
  /** Its agent's session, `connection/pane`. */
  address: string;
};

/**
 * The projects whose coordinator should be a group's coordinator again:
 * the project holding its directory (else named after the group) names a
 * session no longer live, or none.
 */
export function staleCoordinatorProjects(
  projects: readonly WorkProject[],
  sessions: readonly CoordinatorSession[],
  livePanes: ReadonlySet<string>,
): { project: WorkProject; address: string }[] {
  const out: { project: WorkProject; address: string }[] = [];
  for (const session of sessions) {
    const project =
      projects.find((each) =>
        each.roots.some(
          (root) =>
            root.connectionId === session.connectionId &&
            !!session.path &&
            root.path === session.path,
        ),
      ) ?? folderProject(projects, session.folder);
    if (!project) continue;
    const current = project.coordinator?.session;
    if (current === session.address) continue;
    if (current && livePanes.has(current)) continue;
    // Only a coordinator of the same machine is taken over.
    if (current && !current.startsWith(`${session.connectionId}/`)) continue;
    out.push({ project, address: session.address });
  }
  return out;
}

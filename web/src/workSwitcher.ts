import type { WorkBoard } from "../../shared/work";
import type { Pane, Workspace } from "./types";
import {
  projectForWorkspace,
  type WorkWorkspace,
  workCounts,
  workScopeItems,
} from "./workScope";

/**
 * Option-K on the Work board: the switcher lists workspaces, each with
 * its board's project and its open and For you items, and a pick opens
 * that workspace on its Work tab.
 */

/** A workspace of the displayed connection, as the board places it. */
export function workWorkspaceOf(
  connectionId: string,
  workspace: Pick<Workspace, "workspace_id" | "label" | "worktree" | "cwd">,
  panes: readonly Pick<Pane, "workspace_id" | "pane_id" | "cwd">[],
): WorkWorkspace {
  const own = panes.filter(
    (pane) => pane.workspace_id === workspace.workspace_id,
  );
  return {
    connectionId,
    workspaceId: workspace.workspace_id,
    label: workspace.label,
    checkoutPath: workspace.worktree?.checkout_path ?? workspace.cwd ?? null,
    repoRoot: workspace.worktree?.repo_root ?? null,
    cwds: own.map((pane) => pane.cwd ?? "").filter(Boolean),
    paneIds: own.map((pane) => pane.pane_id),
  };
}

/**
 * A switcher row's board: its project's name (the workspace's own when it
 * has none yet: its first item makes it) and the items of that project
 * and its subprojects, open and For you.
 */
export function workSwitchLine(
  workspace: WorkWorkspace,
  board: Pick<WorkBoard, "projects" | "items">,
): string {
  // Held by a root, else joining the project of its name (as the server
  // does with its first item; a repository joined shows once it has one).
  const name = workspace.label.trim().toLowerCase();
  const project =
    projectForWorkspace(workspace, board.projects) ??
    board.projects.find((each) => each.name === name);
  if (!project) return `${workspace.label}: no item yet`;
  const { open, forYou } = workCounts(
    workScopeItems(board.items, board.projects, project.id),
  );
  return [
    project.name,
    `${open} open`,
    ...(forYou ? [`${forYou} for you`] : []),
  ].join(" · ");
}

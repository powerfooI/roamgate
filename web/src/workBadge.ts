import { useMemo, useSyncExternalStore } from "react";
import type { WorkBoard } from "../../shared/work";
import { shallowEqual, type State, useStoreSelector } from "./store";
import {
  latestWorkBoard,
  useWorkBoardCount,
  useWorkPlaceProject,
  workForYouCount,
} from "./work";
import {
  projectForWorkspace,
  readWorkScopeMemory,
  type WorkScope,
  type WorkWorkspace,
  withPlaceProject,
  workCounts,
  workScopeFor,
  workScopeItems,
  workspaceScopeKey,
} from "./workScope";

/**
 * The Work badge (the inspector's Work tab, the phone's Work entry): the
 * For you items of the board the workspace shows, its project and its
 * subprojects as the board counts them, not every board's.
 */

/** The focused workspace, its panes' directories and ids as lines. */
type WorkWorkspaceSelection = Omit<WorkWorkspace, "cwds" | "paneIds"> & {
  cwds: string;
  paneIds: string;
};

function selectWorkWorkspace(state: State): WorkWorkspaceSelection | null {
  const workspace = state.workspaces.find((each) => each.focused);
  if (!workspace) return null;
  const panes = state.panes.filter(
    (pane) => pane.workspace_id === workspace.workspace_id,
  );
  return {
    connectionId: state.activeConnectionId,
    workspaceId: workspace.workspace_id,
    label: workspace.label,
    checkoutPath: workspace.worktree?.checkout_path ?? workspace.cwd ?? null,
    repoRoot: workspace.worktree?.repo_root ?? null,
    cwds: panes
      .map((pane) => pane.cwd ?? "")
      .filter(Boolean)
      .join("\n"),
    paneIds: panes.map((pane) => pane.pane_id).join("\n"),
  };
}

/** The workspace the page shows, as the board scopes by it. */
export function useWorkWorkspace(): WorkWorkspace | null {
  const selected = useStoreSelector(selectWorkWorkspace, shallowEqual);
  return useMemo(
    () =>
      selected
        ? {
            ...selected,
            cwds: selected.cwds ? selected.cwds.split("\n") : [],
            paneIds: selected.paneIds ? selected.paneIds.split("\n") : [],
          }
        : null,
    [selected],
  );
}

/** The scope a drawn board shows, by its workspace's key. */
type ShownScope = { key: string; scope: WorkScope };

let shown: ShownScope | null = null;
const shownListeners = new Set<() => void>();

function subscribeShown(listener: () => void) {
  shownListeners.add(listener);
  return () => shownListeners.delete(listener);
}

function readShown() {
  return shown;
}

/**
 * A board drawn for a workspace says which scope it shows (a project
 * picked, a notification's item's): the badge counts that one. Returns
 * the undo, for when the board goes.
 */
export function showWorkBoardScope(key: string, scope: WorkScope): () => void {
  const mine: ShownScope = { key, scope };
  shown = mine;
  for (const listener of shownListeners) listener();
  return () => {
    if (shown !== mine) return;
    shown = null;
    for (const listener of shownListeners) listener();
  };
}

export type WorkBadge = {
  /** The For you items of the board the workspace shows. */
  here: number;
  /** The For you items on every board. */
  all: number;
};

const NO_BADGE: WorkBadge = { here: 0, all: 0 };

/**
 * The badge's counts from a board: the scope a drawn board shows for the
 * workspace, else the one it would open on (the workspace's own project,
 * or the one chosen there).
 */
export function workBadgeCounts(
  board: WorkBoard | null,
  workspace: WorkWorkspace | null,
  options: {
    shown?: ShownScope | null;
    place?: WorkBoard["projects"][number] | null;
    memory?: ReturnType<typeof readWorkScopeMemory>;
  } = {},
): WorkBadge {
  if (!board) return NO_BADGE;
  const projects = withPlaceProject(board.projects, options.place);
  const key = workspace ? workspaceScopeKey(workspace) : "";
  const scope =
    options.shown && options.shown.key === key
      ? options.shown.scope
      : workScopeFor({
          workspace,
          projects,
          memory: options.memory ?? readWorkScopeMemory(),
        }).scope;
  return {
    here: workCounts(workScopeItems(board.items, projects, scope)).forYou,
    all: workForYouCount(board),
  };
}

/** The badge's counts for the workspace the page shows; off: none read. */
export function useWorkBadge(enabled = true): WorkBadge {
  const workspace = useWorkWorkspace();
  const current = useSyncExternalStore(subscribeShown, readShown, readShown);
  // The board as last read; the counts below draw again on each push.
  const declared = enabled ? latestWorkBoard()?.projects : undefined;
  const held = useMemo(
    () => !!declared && !!projectForWorkspace(workspace, declared),
    [workspace, declared],
  );
  const place = useWorkPlaceProject(
    workspace,
    enabled && !!declared && !held,
    declared,
  );
  return useWorkBoardCount<WorkBadge>(
    (board) => workBadgeCounts(board, workspace, { shown: current, place }),
    enabled,
    true,
    NO_BADGE,
  );
}

/** The badge's tooltip: here, and on every board when that is more. */
export function workBadgeTitle(badge: WorkBadge): string | undefined {
  if (!badge.here && !badge.all) return undefined;
  return badge.all > badge.here
    ? `${badge.here} for you here, ${badge.all} on all boards`
    : `${badge.here} for you`;
}

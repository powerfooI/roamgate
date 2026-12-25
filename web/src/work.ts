import { useEffect, useRef, useState } from "react";
import {
  isAbsoluteWorkPath,
  type WorkBoard,
  type WorkLink,
  type WorkProject,
  type WorkPush,
} from "../../shared/work";
import { bridge, type ConnectionSummary } from "./api";
import type { FileLink } from "./reviewFileLinks";
import { TASK_NOTIFICATION_ACTIVATE_EVENT } from "./taskNotifications";
import { workCounts } from "./workScope";

/**
 * The Work board for the page: `bridge.work.*`, machine-wide. The server
 * pushes every change (`work`), and the page reads the board again then,
 * wherever the change was made (a page, an agent's tool).
 */

export function workCall<T = unknown>(
  method: string,
  params: Record<string, unknown> = {},
  timeoutMs = 30_000,
): Promise<T> {
  return bridge.call(`bridge.work.${method}`, params, timeoutMs, {
    lane: "background",
  });
}

/**
 * A workspace's board when no project holds it yet, as the server says
 * (`bridge.work.place`): the project its first item makes, or the one its
 * repository or name joins. Asked again when the projects change; null
 * while asked, or when the workspace is held (`ask` false).
 */
export function useWorkPlaceProject(
  where: { connectionId: string; workspaceId: string } | null,
  ask: boolean,
  projects: unknown,
): WorkProject | null {
  const [answer, setAnswer] = useState<{
    key: string;
    project: WorkProject | null;
  } | null>(null);
  const key = where && ask ? `${where.connectionId}\n${where.workspaceId}` : "";
  useEffect(() => {
    if (!key || !where) return;
    let live = true;
    workCall<{ project: WorkProject | null }>("place", {
      connectionId: where.connectionId,
      workspaceId: where.workspaceId,
    }).then(
      (reply) => {
        if (live) setAnswer({ key, project: reply.project ?? null });
      },
      () => {
        if (live) setAnswer({ key, project: null });
      },
    );
    return () => {
      live = false;
    };
    // `where` is read through its key; the projects ask again.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, projects]);
  return answer && answer.key === key ? answer.project : null;
}

let latest: WorkBoard | null = null;
const listeners = new Set<(board: WorkBoard) => void>();
const changeListeners = new Set<(push: WorkPush) => void>();
let following = false;
let loading: Promise<WorkBoard> | null = null;

/** The board as last read on this page (the command menu, the badge). */
export function latestWorkBoard(): WorkBoard | null {
  return latest;
}

function publish(board: WorkBoard) {
  latest = board;
  for (const listener of listeners) listener(board);
}

export function loadWorkBoard(): Promise<WorkBoard> {
  if (loading) return loading;
  loading = workCall<WorkBoard>("board")
    .then((board) => {
      publish(board);
      return board;
    })
    .finally(() => {
      loading = null;
    });
  return loading;
}

function follow() {
  if (following) return;
  following = true;
  bridge.onWork((push) => {
    void loadWorkBoard().catch(() => {});
    for (const listener of changeListeners) listener(push);
  });
}

/** What changed on the board, to say so. */
export function onWorkChange(listener: (push: WorkPush) => void): () => void {
  follow();
  changeListeners.add(listener);
  return () => changeListeners.delete(listener);
}

/** The board, read once and kept fresh by the pushes while shown. */
export function useWorkBoard(): {
  board: WorkBoard | null;
  error: string | null;
  reload: () => Promise<void>;
} {
  const [board, setBoard] = useState<WorkBoard | null>(latest);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    follow();
    listeners.add(setBoard);
    void loadWorkBoard().catch((cause) =>
      setError(cause instanceof Error ? cause.message : String(cause)),
    );
    return () => {
      listeners.delete(setBoard);
    };
  }, []);
  return {
    board,
    error,
    reload: () =>
      loadWorkBoard()
        .then(() => setError(null))
        .catch((cause) =>
          setError(cause instanceof Error ? cause.message : String(cause)),
        ),
  };
}

/** The For you items of every board as last read: the badge's tooltip. */
export function workForYouCount(board: WorkBoard | null = latest): number {
  return board ? workCounts(board.items).forYou : 0;
}

/**
 * The board for a badge or a count (the phone menu's Work entry, a
 * chat's items): read once the socket is up, then kept by the pushes,
 * through `select`. Off when not `enabled`: nothing read.
 */
export function useWorkBoardCount<T = number>(
  select: (board: WorkBoard | null) => T,
  enabled: boolean,
  /** Read again when mounted, though read already (the badge: once). */
  fresh: boolean,
  /** What it is when not `enabled`. */
  off: T = 0 as T,
): T {
  const selectRef = useRef(select);
  selectRef.current = select;
  const [, setCount] = useState(() => (enabled ? select(latest) : off));
  useEffect(() => {
    if (!enabled) return;
    follow();
    const listener = (board: WorkBoard) => setCount(selectRef.current(board));
    listeners.add(listener);
    setCount(selectRef.current(latest));
    const load = () => void loadWorkBoard().catch(() => {});
    if (fresh || !latest) load();
    // Before the socket is up the read fails; again once it is, and after
    // a reconnect, whose pushes were missed.
    const offStatus = bridge.onStatus((status) => {
      if (status === "connected") load();
    });
    return () => {
      listeners.delete(listener);
      offStatus();
    };
  }, [enabled, fresh]);
  return enabled ? select(latest) : off;
}

/** The live items a session owns (its subagents' too), by its address. */
export function workOwnedCount(
  address: string,
  board: WorkBoard | null = latest,
): number {
  return board
    ? board.items.filter(
        (item) => item.state !== "done" && item.owner?.session === address,
      ).length
    : 0;
}

/** A chat's count: the live items its session owns. */
export function useWorkOwnedCount(address: string | null): number {
  return useWorkBoardCount(
    (board) => (address ? workOwnedCount(address, board) : 0),
    !!address,
    false,
  );
}

/**
 * What an item is added with (`bridge.work.add`), the one way every add
 * form builds it (the board's, a chat's through the board's): the user's
 * words and images, its project, and for an item added from a session's
 * chat that session as its owner (which sorts it) and the message it
 * came from, and where it was added (its workspace's tag).
 */
export function workAddParams(params: {
  text?: string;
  images?: { token: string; type: string; data: string }[];
  project: string;
  owner?: string;
  links?: WorkLink[];
  /** Where it was added: a workspace, or a pane of it (a chat's). */
  workspace?: { connectionId: string; workspaceId?: string; paneId?: string };
}): Record<string, unknown> {
  const { owner, links, ...rest } = params;
  return {
    ...rest,
    ...(owner ? { owner: { session: owner } } : {}),
    ...(links?.length ? { links } : {}),
  };
}

/** Where a session runs, as the server says (owner_target, session_target). */
export type WorkSessionTarget = {
  connectionId: string;
  runtimeGeneration: number;
  workspaceId: string;
  paneId: string;
  task?: string;
};

/** Why the server knows no pane for a session (session_target). */
export type WorkSessionMiss = "address" | "offline" | "gone";

/** session_target's answer: the session's place, or why there is none. */
export type WorkSessionAnswer = {
  target: WorkSessionTarget | null;
  reason?: WorkSessionMiss;
};

/** A connection as this page knows it, for placing a session on it. */
export type WorkPageConnection = {
  id: string;
  label: string;
  state: string;
  generation: number;
};

/**
 * Where the page shows a session: the server's target on the page's own
 * runtime of that connection (the pane is the place; the page focuses on
 * the runtime it knows), or why it cannot, with the connection's name.
 */
export function placeWorkSession(
  answer: WorkSessionAnswer,
  connections: readonly WorkPageConnection[],
  connectionId: string,
):
  | { target: WorkSessionTarget }
  | { miss: WorkSessionMiss | "unknown" | "elsewhere"; label: string } {
  const connection = connections.find((each) => each.id === connectionId);
  const label = connection?.label || connectionId;
  const { target } = answer;
  if (!target) return { miss: answer.reason ?? "unknown", label };
  const at = connections.find((each) => each.id === target.connectionId);
  if (!at) return { miss: "elsewhere", label: target.connectionId };
  if (at.state !== "ready")
    return { miss: "offline", label: at.label || at.id };
  return { target: { ...target, runtimeGeneration: at.generation } };
}

/** Why a project's coordinator is not shown, in the user's words. */
export function workSessionMissText(
  miss: WorkSessionMiss | "unknown" | "elsewhere" | "failed",
  where: { project: string; session: string; label: string; error?: string },
): string {
  const who = `the ${where.project} coordinator (${where.session})`;
  const board = "only its board shows";
  switch (miss) {
    case "gone":
      return `No pane is open for ${who} on ${where.label} anymore: ${board}.`;
    case "offline":
      return `${where.label} is not connected, so ${who} can't be shown: ${board}.`;
    case "address":
      return `${where.session} is not a session's address, so the ${where.project} coordinator can't be shown: ${board}.`;
    case "elsewhere":
      return `This page has no connection to ${where.label}, where ${who} runs: ${board}.`;
    case "failed":
      return `Could not ask where ${who} runs${where.error ? ` (${where.error})` : ""}: ${board}.`;
    default:
      return `${who[0]!.toUpperCase()}${who.slice(1)} was not found on ${where.label}: ${board}.`;
  }
}

/** Shows a session's pane (its chat), as a notification's link does. */
export function showWorkSession(target: WorkSessionTarget) {
  window.dispatchEvent(
    new CustomEvent(TASK_NOTIFICATION_ACTIVATE_EVENT, {
      detail: {
        connectionId: target.connectionId,
        runtimeGeneration: target.runtimeGeneration,
        workspaceId: target.workspaceId,
        paneId: target.paneId,
      },
    }),
  );
}

/**
 * A chat's message, once drawn (its pane just shown, its chat loading):
 * scrolled to and marked a moment. Given up after `frames`.
 */
export function revealChatEntry(entry: string, frames = 120) {
  let left = frames;
  const step = () => {
    const found = document.querySelector<HTMLElement>(
      `[data-entry-id="${CSS.escape(entry)}"]`,
    );
    if (found && found.getClientRects().length > 0) {
      found.scrollIntoView({ block: "center" });
      found.classList.add("is-work-linked");
      setTimeout(() => found.classList.remove("is-work-linked"), 2400);
      return;
    }
    if (--left > 0) requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}

/**
 * A chat link of an item: the session's chat shown, on the message when
 * the link names one. Answers why it could not, or null.
 */
export async function openWorkChat(
  link: Extract<WorkLink, { kind: "chat" }>,
): Promise<string | null> {
  const { target } = await workCall<{ target: WorkSessionTarget | null }>(
    "session_target",
    { session: link.session },
  );
  if (!target) return `${link.session} is not running in any pane right now`;
  showWorkSession(target);
  if (link.entry) revealChatEntry(link.entry);
  return null;
}

/** Where a file link opens, as the server says (link_target). */
export type WorkFileTarget = {
  connectionId: string | null;
  root: string;
  path: string;
};

/** The workspaces a file link may open in: their ids and checkouts. */
export type WorkFileWorkspace = {
  workspace_id: string;
  focused?: boolean;
  cwd?: string | null;
  worktree?: { checkout_path?: string | null } | null;
};

function pathHolds(root: string, path: string): boolean {
  const base = root.replace(/[\\/]+$/, "");
  return !!base && (path === base || path.startsWith(`${base}/`));
}

/**
 * The workspace whose Files show a file (its absolute path): the focused
 * one when its checkout holds it, else the one whose checkout holds it the
 * most closely, else the focused one (Files read any absolute path).
 */
export function workFileWorkspace(
  workspaces: readonly WorkFileWorkspace[],
  file: string,
): string | null {
  const rootOf = (workspace: WorkFileWorkspace) =>
    workspace.worktree?.checkout_path ?? workspace.cwd ?? null;
  const focused = workspaces.find((workspace) => workspace.focused);
  const focusedRoot = focused ? rootOf(focused) : null;
  if (focused && focusedRoot && pathHolds(focusedRoot, file))
    return focused.workspace_id;
  let best: { id: string; length: number } | null = null;
  for (const workspace of workspaces) {
    const root = rootOf(workspace);
    if (root && pathHolds(root, file) && (!best || root.length > best.length))
      best = { id: workspace.workspace_id, length: root.length };
  }
  return (
    best?.id ?? focused?.workspace_id ?? workspaces[0]?.workspace_id ?? null
  );
}

/** What the page knows of where a file link may open. */
export type WorkFilePlace = {
  activeConnectionId: string | null;
  /** The shown connection's workspaces. */
  workspaces: readonly WorkFileWorkspace[];
  /** The connections the page knows, and whether each is up. */
  connections: readonly Pick<ConnectionSummary, "id" | "label" | "state">[];
  /** Another connection's workspaces, as last listed (null: never). */
  workspacesOf: (connectionId: string) => readonly WorkFileWorkspace[] | null;
};

/**
 * Where a file link opens in Files: its connection (switched to when it
 * is not the shown one), the workspace whose checkout holds it (null: the
 * other connection's workspaces are not listed yet, chosen once they are)
 * and the file. Answers why it cannot instead: no connection, one this
 * page does not know, one that is down, no workspace to show it in.
 */
export function workFileOpen(
  target: WorkFileTarget,
  line: number | undefined,
  place: WorkFilePlace,
):
  | {
      connectionId: string;
      switching: boolean;
      workspaceId: string | null;
      file: string;
      link: FileLink;
    }
  | string {
  const active = place.activeConnectionId;
  const connectionId = target.connectionId ?? active;
  if (!connectionId) return "Roamgate is not connected to Herdr";
  const file = isAbsoluteWorkPath(target.path)
    ? target.path
    : `${target.root.replace(/[\\/]+$/, "")}/${target.path}`;
  const link: FileLink = {
    root: target.root,
    path: target.path,
    ...(line ? { line } : {}),
  };
  if (connectionId === active) {
    const workspaceId = workFileWorkspace(place.workspaces, file);
    if (!workspaceId) return "No workspace is open to show the file in";
    return { connectionId, switching: false, workspaceId, file, link };
  }
  const connection = place.connections.find((each) => each.id === connectionId);
  if (!connection)
    return `The file is on ${connectionId}, which this page is not connected to`;
  if (connection.state !== "ready")
    return `The file is on ${connection.label}, which is not reachable right now`;
  const listed = place.workspacesOf(connectionId);
  const workspaceId = listed?.length ? workFileWorkspace(listed, file) : null;
  return { connectionId, switching: true, workspaceId, file, link };
}

/** A branch link, as the board reads its commits. */
export type WorkBranchLink = Extract<WorkLink, { kind: "branch" }>;

/**
 * A branch as it is now (`bridge.work.branch`): the branch it sits on in
 * its stack (`baseFrom`: the link named it, the nearest branch below it,
 * or the default branch), how many own commits it has (merges left out),
 * and those commits, newest first, when they were asked for.
 */
export type WorkBranchStack = {
  branch: string;
  headSha: string;
  base: string;
  baseFrom: "link" | "stack" | "default";
  count: number;
  commits?: { sha: string; subject: string }[];
  more?: boolean;
};

export type WorkBranchRead =
  | { state: "loading" }
  | { state: "ready"; stack: WorkBranchStack | null }
  | { state: "failed"; message: string };

/** How often a shown branch is read again, while the page is seen. */
export const WORK_BRANCH_REFRESH_MS = 15_000;

/**
 * An item's branch link read now and again while it is shown (every
 * WORK_BRANCH_REFRESH_MS while the page is visible, when it comes back
 * into view, and when `version` changes): its commits follow the branch
 * through rebases and its stack's moves, never shas frozen in a text.
 * Its commits are counted only, and listed too while `listed` (read at
 * once when it turns on, the last read shown meanwhile).
 */
export function useWorkBranch(
  item: string,
  link: WorkBranchLink | null,
  version: string,
  listed = false,
): WorkBranchRead {
  const [read, setRead] = useState<{ key: string; read: WorkBranchRead }>({
    key: "",
    read: { state: "loading" },
  });
  const key = link
    ? `${item}\n${link.name}\n${link.root ?? ""}\n${link.base ?? ""}`
    : "";
  const linkRef = useRef(link);
  linkRef.current = link;
  useEffect(() => {
    if (!key) return;
    let live = true;
    let running = false;
    const load = () => {
      const asked = linkRef.current;
      if (!asked || running || document.visibilityState === "hidden") return;
      running = true;
      workCall<{ stack: WorkBranchStack | null }>("branch", {
        item,
        link: asked,
        commits: listed,
      }).then(
        (reply) => {
          running = false;
          if (live)
            setRead({ key, read: { state: "ready", stack: reply.stack } });
        },
        (cause: unknown) => {
          running = false;
          if (live)
            setRead((current) =>
              // A read that worked stays shown over a failed refresh.
              current.key === key && current.read.state === "ready"
                ? current
                : {
                    key,
                    read: {
                      state: "failed",
                      message:
                        cause instanceof Error ? cause.message : String(cause),
                    },
                  },
            );
        },
      );
    };
    load();
    const timer = setInterval(load, WORK_BRANCH_REFRESH_MS);
    const seen = () => {
      if (document.visibilityState === "visible") load();
    };
    document.addEventListener("visibilitychange", seen);
    return () => {
      live = false;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", seen);
    };
  }, [key, item, version, listed]);
  return read.key === key ? read.read : { state: "loading" };
}

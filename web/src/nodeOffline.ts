import type { ReviewSnapshot, ReviewThread } from "../../shared/review";
import type { WorkBoard, WorkItem } from "../../shared/work";
import type { PendingWrite } from "./reviewPending";

/**
 * What a page a Roamgate node served (the Mac's) does while its home (the
 * desktop) is unreachable (Mac node phase 4): the one list of the home's
 * reads it keeps a copy of on the node and answers from that copy, the one
 * list of the writes it queues on the node, and how a queued write is
 * checked against the home's state before it is sent once the home is
 * back. The routed bridge (routedBridge.ts) asks these functions; the node
 * keeps the copy and the queue on its disk (`bridge.node.*`).
 */

/** The home's bridge-global reads the page keeps a copy of. */
const COPIED_GLOBAL = new Set([
  "bridge.work.board",
  "bridge.work.threads",
  "bridge.work.place",
  "bridge.workspace_tree.get",
  "bridge.mr_reviews.inbox",
  "connections.agent_sessions",
]);

/** The home's reads on a connection the page keeps a copy of. */
const COPIED_SCOPED = new Set([
  "review.list",
  "review.get",
  "agent_chat.state",
  "agent_history.get",
  "agent_history.older",
  "agent_history.entry",
  "agent_session.get",
  "workspace.list",
  "tab.list",
  "pane.list",
  "agent.list",
]);

/**
 * The writes queued while the home is away (the node refuses any other):
 * comments, replies and resolving in reviews and on Work items, a Work
 * item's state and tags, done and reopen, a message to an agent's chat.
 */
const QUEUED = new Set([
  "review.thread.add",
  "review.reply",
  "review.resolve",
  "bridge.work.update",
  "bridge.work.done",
  "bridge.work.reopen",
  "agent_chat.send",
]);

/** The key of the home's catalog in the copy. */
export const CATALOG_KEY = "connections.list";

export function copiedMethod(method: string, scoped: boolean): boolean {
  return scoped ? COPIED_SCOPED.has(method) : COPIED_GLOBAL.has(method);
}

export function queuedMethod(method: string): boolean {
  return QUEUED.has(method);
}

/** JSON with its object keys sorted: the same parameters, the same text. */
function stable(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(stable).join(",")}]`;
  if (value && typeof value === "object")
    return `{${Object.keys(value as Record<string, unknown>)
      .filter((key) => (value as Record<string, unknown>)[key] !== undefined)
      .sort()
      .map(
        (key) =>
          `${JSON.stringify(key)}:${stable((value as Record<string, unknown>)[key])}`,
      )
      .join(",")}}`;
  return JSON.stringify(value) ?? "null";
}

/**
 * A read's key in the copy: its method, its connection (none for a global
 * one) and its parameters, without what only asks for a delta (`since`)
 * or makes a review (`open`: an item's threads are the same read).
 */
export function copyKey(
  method: string,
  connectionId: string | null,
  params: Record<string, unknown> = {},
): string {
  const rest = { ...params };
  delete rest.since;
  delete rest.open;
  return `${method}|${connectionId ?? ""}|${stable(rest)}`;
}

/**
 * The longest key the node keeps a copy for (`bridge.node.copy.put`
 * refuses longer ones): a read with larger params is kept in the page's
 * memory only.
 */
export const COPY_KEY_MAX_CHARS = 4096;

/** Whether the node keeps a copy for `key`. */
export function nodeKeepsCopyKey(key: string): boolean {
  return key.length > 0 && [...key].length <= COPY_KEY_MAX_CHARS;
}

/** A queued write, as the node keeps it (`bridge.node.outbox.*`). */
export type OutboxEntry = {
  id: string;
  seq: number;
  method: string;
  connection_id?: string;
  params: Record<string, unknown>;
  base: unknown;
  target?: string;
  work_item?: string;
  label: string;
  state: "queued" | "conflict" | "failed";
  error?: string;
  force?: boolean;
  attempts: number;
  created_at: number;
  updated_at: number;
};

export type Outbox = {
  entries: OutboxEntry[];
  lease: { owner: string; until: number } | null;
};

export function parseOutbox(value: unknown): Outbox {
  const raw = (value ?? {}) as { entries?: unknown; lease?: unknown };
  const entries = Array.isArray(raw.entries)
    ? (raw.entries.filter(
        (entry) =>
          entry &&
          typeof entry === "object" &&
          typeof (entry as OutboxEntry).id === "string" &&
          typeof (entry as OutboxEntry).method === "string",
      ) as OutboxEntry[])
    : [];
  const lease =
    raw.lease && typeof raw.lease === "object"
      ? (raw.lease as Outbox["lease"])
      : null;
  return { entries, lease };
}

/** What a queued write is on, and what the page showed of it then. */
export type QueuedWrite = {
  method: string;
  connectionId: string | null;
  params: Record<string, unknown>;
  base: unknown;
  target?: string;
  workItem?: string;
  label: string;
};

/** Reads the copy (the routed bridge's, synchronous from its memory). */
export type CopyReader = (key: string) => unknown;

function str(value: unknown): string | undefined {
  return typeof value === "string" && value ? value : undefined;
}

function boardItem(read: CopyReader, id: string): WorkItem | undefined {
  const board = read(copyKey("bridge.work.board", null)) as
    | WorkBoard
    | undefined;
  return board?.items?.find((item) => item.id === id);
}

function threadOf(
  snapshot: ReviewSnapshot | undefined,
  id: string | undefined,
): ReviewThread | undefined {
  if (!snapshot || !id) return undefined;
  return snapshot.threads?.find(
    (thread) =>
      thread.id === id || thread.comments.some((comment) => comment.id === id),
  );
}

function short(text: unknown, length = 60): string {
  const line = String(text ?? "")
    .split("\n")[0]!
    .trim();
  return line.length > length ? `${line.slice(0, length - 1)}...` : line;
}

/** The Work item fields a queued change may set. */
const ITEM_FIELDS = ["state", "title", "tags", "owner", "ask", "answers"];

/**
 * A write as it is queued: its target, what the copy showed of it (its
 * base, checked when it is sent) and what the user is told it is.
 */
export function queuedWrite(
  method: string,
  connectionId: string | null,
  params: Record<string, unknown>,
  read: CopyReader,
): QueuedWrite {
  const write = { method, connectionId, params };
  if (method.startsWith("bridge.work.")) {
    const id = str(params.item) ?? "";
    const item = boardItem(read, id);
    const title = item ? `"${short(item.title, 40)}"` : "an item";
    const fields: Record<string, unknown> = {};
    for (const field of ITEM_FIELDS)
      if (field in params)
        fields[field] = item
          ? ((item as Record<string, unknown>)[field] ?? null)
          : null;
    const label =
      method === "bridge.work.done"
        ? `${title} to done`
        : method === "bridge.work.reopen"
          ? `${title} reopened`
          : `${title}: ${Object.keys(fields).join(", ") || "changed"}${
              typeof params.state === "string" ? ` to ${params.state}` : ""
            }`;
    return {
      ...write,
      base: { known: Boolean(item), state: item?.state ?? null, fields },
      target: `work:${id}`,
      label,
    };
  }
  if (method.startsWith("review.")) {
    const sessionId = str(params.session_id);
    const snapshot = sessionId
      ? (read(copyKey("review.get", connectionId, { session_id: sessionId })) as
          | ReviewSnapshot
          | undefined)
      : undefined;
    const thread = threadOf(snapshot, str(params.comment_id));
    const workItem =
      (params.anchor as { work?: { item?: string } } | undefined)?.work?.item ??
      (snapshot?.session.target?.kind === "work"
        ? (snapshot.session.target as { item?: string }).item
        : undefined);
    const title = workItem
      ? (boardItem(read, workItem)?.title ?? snapshot?.session.title)
      : snapshot?.session.title;
    const where = title ? ` on "${short(title, 40)}"` : "";
    const label =
      method === "review.reply"
        ? `Reply${where}: ${short(params.text, 40)}`
        : method === "review.resolve"
          ? `${params.resolved === false ? "Reopen" : "Resolve"} a thread${where}`
          : `Comment${where}: ${short(params.text, 40)}`;
    return {
      ...write,
      base: {
        thread: thread?.id ?? null,
        resolved: thread?.resolved ?? null,
        ...(workItem ? { item: workItem } : {}),
      },
      target: thread
        ? `thread:${thread.id}`
        : workItem
          ? `work:${workItem}`
          : `review:${sessionId ?? ""}`,
      ...(workItem && !sessionId ? { workItem } : {}),
      label,
    };
  }
  // A message to an agent's chat: the conversation it was written to.
  const pane = str(params.pane_id);
  const chat = (
    pane
      ? read(copyKey("agent_chat.state", connectionId, { pane_id: pane }))
      : undefined
  ) as
    | { session_id?: string | null; agent?: string; work_session_id?: string }
    | undefined;
  return {
    ...write,
    base: chat
      ? {
          session_id: chat.session_id ?? null,
          agent: chat.agent ?? null,
          work_session_id: chat.work_session_id ?? null,
        }
      : null,
    target: `chat:${connectionId ?? ""}/${str(params.pane_id) ?? ""}`,
    label: `Message to ${str(params.pane_id) ?? "an agent"}: ${short(params.text, 40)}`,
  };
}

/** What the home answers, read for a check. */
export type HomeReader = (
  method: string,
  connectionId: string | null,
  params: Record<string, unknown>,
) => Promise<unknown>;

/** What to do with a queued write once the home is back. */
export type Verdict =
  | { send: true; params?: Record<string, unknown>; connectionId?: string }
  | { done: string }
  | { conflict: string };

function same(a: unknown, b: unknown): boolean {
  return stable(a ?? null) === stable(b ?? null);
}

/**
 * Checks a queued write against the home's state now: a conflict when the
 * home changed what the write is on since the user saw it (a field set
 * meanwhile, a thread resolved, a target gone), done when the home is
 * already as the write would make it, else sent (with the review it needs
 * opened first, for a comment on an item that had none).
 */
export async function checkQueued(
  entry: OutboxEntry,
  read: HomeReader,
): Promise<Verdict> {
  const params = entry.params;
  const connection = entry.connection_id ?? null;
  if (entry.method.startsWith("bridge.work.")) {
    const board = (await read("bridge.work.board", null, {})) as WorkBoard;
    const item = board?.items?.find((each) => each.id === params.item);
    if (!item) return { conflict: "The item is gone from the desktop's board" };
    if (entry.force) return { send: true };
    const base = (entry.base ?? {}) as {
      known?: boolean;
      state?: string | null;
      fields?: Record<string, unknown>;
    };
    if (entry.method === "bridge.work.done")
      return item.state === "done"
        ? { done: "already done" }
        : base.known && base.state !== item.state
          ? {
              conflict: `The item moved to ${item.state} on the desktop meanwhile`,
            }
          : { send: true };
    if (entry.method === "bridge.work.reopen")
      return item.state !== "done" ? { done: "already open" } : { send: true };
    const changed: string[] = [];
    let pending = false;
    for (const [field, before] of Object.entries(base.fields ?? {})) {
      const now = (item as Record<string, unknown>)[field] ?? null;
      if (same(now, params[field])) continue;
      pending = true;
      if (base.known && !same(now, before)) changed.push(field);
    }
    if (changed.length)
      return {
        conflict: `The item's ${changed.join(", ")} changed on the desktop meanwhile`,
      };
    return pending || !base.fields ? { send: true } : { done: "already so" };
  }
  if (entry.method.startsWith("review.")) {
    let sessionId = str(params.session_id);
    let connectionId = connection;
    let snapshot: ReviewSnapshot | null | undefined;
    if (!sessionId && entry.work_item) {
      // The item had no review: opened now, the comment goes in it.
      const answer = (await read("bridge.work.threads", null, {
        item: entry.work_item,
        open: true,
      })) as { snapshot?: ReviewSnapshot | null };
      snapshot = answer?.snapshot;
      if (!snapshot)
        return { conflict: "The item is gone from the desktop's board" };
      sessionId = snapshot.session.id;
      connectionId = snapshot.session.connectionId;
    }
    if (!sessionId || !connectionId)
      return { conflict: "The review is not known" };
    const located = {
      params: { ...params, session_id: sessionId },
      connectionId,
    };
    if (entry.method === "review.thread.add") return { send: true, ...located };
    snapshot ??= (await read("review.get", connectionId, {
      session_id: sessionId,
    })) as ReviewSnapshot | null;
    const thread = threadOf(snapshot ?? undefined, str(params.comment_id));
    if (!thread) return { conflict: "The thread is gone on the desktop" };
    if (entry.method === "review.resolve") {
      const wanted = params.resolved !== false;
      return thread.resolved === wanted
        ? { done: wanted ? "already resolved" : "already open" }
        : { send: true, ...located };
    }
    const base = (entry.base ?? {}) as { resolved?: boolean | null };
    if (!entry.force && thread.resolved && base.resolved !== true)
      return { conflict: "The thread was resolved on the desktop meanwhile" };
    return { send: true, ...located };
  }
  if (entry.method === "agent_chat.send") {
    const pane = str(params.pane_id);
    type Chat = {
      session_id?: string | null;
      agent?: string;
      work_session_id?: string;
    };
    let chat: Chat | null;
    try {
      chat = (await read("agent_chat.state", connection, {
        pane_id: pane,
      })) as Chat | null;
    } catch (error) {
      if (transientFailure(error)) throw error;
      return { conflict: "The chat's pane is gone on the desktop" };
    }
    if (!chat) return { conflict: "The chat's pane is gone on the desktop" };
    if (entry.force) return { send: true };
    const base = entry.base as {
      session_id?: string | null;
      agent?: string | null;
      work_session_id?: string | null;
    } | null;
    if (base?.agent && chat.agent && chat.agent !== base.agent)
      return {
        conflict: `The chat switched to ${chat.agent} on the desktop meanwhile`,
      };
    const before = base?.work_session_id ?? base?.session_id;
    const now = base?.work_session_id ? chat.work_session_id : chat.session_id;
    if (before && now && before !== now)
      return {
        conflict:
          "The chat moved to another conversation on the desktop meanwhile",
      };
    return { send: true };
  }
  return { send: true };
}

/**
 * The errors that say the home is not reachable (or not ready) rather
 * than that it refused the write: the write waits for the next return.
 */
export function transientFailure(error: unknown): boolean {
  if ((error as { code?: unknown })?.code === "home_unreachable") return true;
  const message = error instanceof Error ? error.message : String(error);
  return /not connected to bridge|bridge hello is unavailable|timeout:|connection runtime generation is unavailable|connection changed during request|bridge send|served_by_home/i.test(
    message,
  );
}

/**
 * The comments and replies queued on a review, as the threads draw a
 * write on its way: `sessionId` names the review, `workItem` the item a
 * review is still to be made for.
 */
export function queuedReviewWrites(
  entries: readonly OutboxEntry[],
  where: { sessionId?: string; workItem?: string },
): PendingWrite[] {
  const out: PendingWrite[] = [];
  for (const entry of entries) {
    if (entry.method !== "review.thread.add" && entry.method !== "review.reply")
      continue;
    const params = entry.params;
    const sessionId = str(params.session_id) ?? "";
    const matches =
      (where.sessionId && sessionId === where.sessionId) ||
      (where.workItem && !sessionId && entry.work_item === where.workItem);
    if (!matches) continue;
    const at = new Date(entry.created_at).toISOString();
    const queued = {
      sessionId,
      text: String(params.text ?? ""),
      at,
      queued: true as const,
      ...(entry.state !== "queued" ? { error: entry.error ?? "not sent" } : {}),
    };
    if (entry.method === "review.reply")
      out.push({
        ...queued,
        id: str(params.new_comment_id) ?? entry.id,
        replyTo: str(params.comment_id),
        kind: "discussion",
        anchor: {} as PendingWrite["anchor"],
      });
    else
      out.push({
        ...queued,
        id: str(params.new_thread_id) ?? entry.id,
        kind: params.kind === "draft" ? "draft" : "discussion",
        anchor: (params.anchor ?? {}) as PendingWrite["anchor"],
      });
  }
  return out;
}

/** The board as the queued changes will make it. */
export function boardWithQueued(
  board: WorkBoard,
  entries: readonly OutboxEntry[],
): WorkBoard {
  const changes = entries.filter(
    (entry) =>
      entry.state === "queued" && entry.method.startsWith("bridge.work."),
  );
  if (!changes.length) return board;
  return {
    ...board,
    items: board.items.map((item) => {
      let next = item;
      for (const entry of changes) {
        if (entry.params.item !== item.id) continue;
        if (entry.method === "bridge.work.done")
          next = { ...next, state: "done" };
        else if (entry.method === "bridge.work.reopen")
          next = {
            ...next,
            state: (str(entry.params.state) ?? "open") as WorkItem["state"],
          };
        else {
          const fields: Record<string, unknown> = {};
          for (const field of ITEM_FIELDS)
            if (field in entry.params) fields[field] = entry.params[field];
          next = { ...next, ...fields } as WorkItem;
        }
      }
      return next;
    }),
  };
}

/** The Work item a queued write is on, when it is on one. */
export function queuedItem(entry: OutboxEntry): string | undefined {
  if (entry.method.startsWith("bridge.work.")) return str(entry.params.item);
  return (
    entry.work_item ??
    str((entry.base as { item?: unknown } | null)?.item) ??
    str(
      (entry.params.anchor as { work?: { item?: unknown } } | undefined)?.work
        ?.item,
    )
  );
}

/** The writes queued on each Work item, and whether one waits for the user. */
export function queuedByItem(
  entries: readonly OutboxEntry[],
): Map<string, { count: number; held: boolean }> {
  const out = new Map<string, { count: number; held: boolean }>();
  for (const entry of entries) {
    const item = queuedItem(entry);
    if (!item) continue;
    const known = out.get(item) ?? { count: 0, held: false };
    out.set(item, {
      count: known.count + 1,
      held: known.held || entry.state !== "queued",
    });
  }
  return out;
}

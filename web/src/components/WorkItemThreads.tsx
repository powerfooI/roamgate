import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  REVIEW_USER,
  type ReviewMessagePart,
  type ReviewSession,
  type ReviewSnapshot,
  type ReviewThread,
  workWaiting,
} from "../../../shared/review";
import { rememberReviewSnapshot, useReviewSnapshots } from "../review";
import {
  newClientId,
  type PendingWrite,
  pendingWriteCall,
  withPendingWrites,
  writeLanded,
} from "../reviewPending";
import { workDescriptionIsDocument } from "../../../shared/work";
import { bridge } from "../api";
import { useWithQueuedWrites } from "../useNodeOutbox";
import { workCall } from "../work";
import { reviewImageMarkdown } from "../workspaceFeedback";
import {
  ThreadEditor,
  undeliveredComments,
  writeThenReadBack,
} from "./ChatThreads";
import {
  type BoxKey,
  commentOnPart,
  MessageThread,
  type MessageThreadsScope,
  messageStopKey,
  messageStops,
  replyOnMessage,
  resolvedHidden,
  SelectionOffer,
  ThreadMessageBody,
  useSelectedWords,
} from "./MessageThreads";
import { NoteBody } from "./ReviewNoteBody";
import {
  conversationOrder,
  type PanelThread,
  ThreadsPanel,
  type ThreadsPanelPlace,
  ThreadsStatus,
  useOpenOnly,
} from "./ThreadsPanel";
import { useThreadKeys } from "./useThreadKeys";
import {
  compareKeys,
  foldsToReveal,
  type NavPlace,
  stepNotice,
  stepUnresolved,
  threadAtCursor,
  unresolvedPosition,
} from "../unresolvedThreads";
import { formatUiDateTime } from "../uiLocale";
import { reviewDraftKeys, peekReviewDraft } from "../reviewDrafts";
import { workItemDraft, workItemDrafts } from "../workDrafts";

/** An item's new comment box, among its drafts. */
const WORK_COMMENT_DRAFT = "comment";

/** A reply's or a part's box, among the item's drafts. */
function workBoxDraftKey(key: BoxKey): string {
  return "reply" in key
    ? `reply:${key.reply}`
    : `part:${JSON.stringify(key.part)}`;
}

/**
 * A work item's comments: a review of the item (target `work`), whose
 * threads go to the item's owner session as review comments, answered
 * there in the thread. Read once, then kept by the review pushes; made by
 * the first comment.
 */

/** The item's review, made when it has none yet: its session. */
export async function openWorkItemReview(item: string): Promise<ReviewSession> {
  const answer = await workCall<{ snapshot: ReviewSnapshot | null }>(
    "threads",
    { item, open: true },
  );
  if (!answer?.snapshot)
    throw new Error("the item's thread could not be opened");
  rememberReviewSnapshot(answer.snapshot);
  return answer.snapshot.session;
}

/**
 * A call on the item's review (`bridge.work.review`): served by the home,
 * which keeps the Work board and its reviews, whatever the state of the
 * connection the item's checkout is on, so a comment is saved while that
 * machine is offline and only its delivery waits.
 */
export function workReviewCall<T = unknown>(
  method: string,
  params: Record<string, unknown>,
): Promise<T> {
  return bridge.call("bridge.work.review", { method, params });
}

/** A write to the item's review, then read back: every comment's path. */
export function writeWorkItemReview(
  session: Pick<ReviewSession, "id">,
  method: string,
  params: Record<string, unknown>,
): Promise<void> {
  return writeThenReadBack(
    workReviewCall,
    session.id,
    method,
    params,
    rememberReviewSnapshot,
  );
}

/** A new comment on the item itself (the Comment box's): its owner's. */
export function workCommentWrite(
  item: string,
  text: string,
  id: string = newClientId(),
): Omit<PendingWrite, "sessionId" | "at"> {
  return { id, kind: "discussion", anchor: { work: { item } }, text };
}

/**
 * The user's comment on an item from outside its detail (a card's answer
 * or reply): the Comment box's write, the review made first when the item
 * has none. Sent again with the same `id`, the server writes it once.
 */
export async function postWorkItemComment(
  item: string,
  text: string,
  id?: string,
): Promise<void> {
  const session = await openWorkItemReview(item);
  const { method, params } = pendingWriteCall({
    ...workCommentWrite(item, text, id),
    sessionId: session.id,
    at: new Date().toISOString(),
  });
  await writeWorkItemReview(session, method, params);
}

export type WorkItemThreadsApi = WorkItemView & {
  snapshot: ReviewSnapshot | undefined;
  threads: ReviewThread[];
  open: number;
  /** Your comments waiting for the owner, and why. */
  waiting: { count: number; waitingFor: string | null; reason: string } | null;
  write: (method: string, params: Record<string, unknown>) => Promise<boolean>;
  addImage: (file: File) => Promise<string>;
  send: (next: Omit<PendingWrite, "sessionId" | "at">) => Promise<boolean>;
  pendingById: Map<string, PendingWrite>;
  undelivered: Set<string>;
  error: string;
};

export function useWorkItemThreads(item: string): WorkItemThreadsApi {
  const snapshots = useReviewSnapshots({ work: item });
  const [sessionId, setSessionId] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    void workCall<{ snapshot: ReviewSnapshot | null }>("threads", { item })
      .then((answer) => {
        if (!live || !answer?.snapshot) return;
        rememberReviewSnapshot(answer.snapshot);
        setSessionId(answer.snapshot.session.id);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [item]);
  const snapshot = useMemo(
    () =>
      (sessionId ? snapshots.get(sessionId) : undefined) ??
      [...snapshots.values()].find(
        ({ session }) =>
          session.target?.kind === "work" && session.target.item === item,
      ),
    [snapshots, sessionId, item],
  );
  const snapshotRef = useRef(snapshot);
  snapshotRef.current = snapshot;
  const [pendingWrites, setPendingWrites] = useState<PendingWrite[]>([]);
  useEffect(() => {
    const landed = snapshot?.threads ?? [];
    setPendingWrites((writes) => {
      const left = writes.filter((write) => !writeLanded(landed, write));
      return left.length === writes.length ? writes : left;
    });
  }, [snapshot]);
  // A node page's comments queued for its home, wherever they were written.
  const shownWrites = useWithQueuedWrites(pendingWrites, {
    ...(snapshot ? { sessionId: snapshot.session.id } : {}),
    workItem: item,
  });
  const threads = useMemo(
    () =>
      withPendingWrites(snapshot?.threads ?? [], shownWrites).sort((a, b) =>
        a.createdAt.localeCompare(b.createdAt),
      ),
    [snapshot, shownWrites],
  );
  const [error, setError] = useState("");

  /** The item's review, opened by the first comment (or image). */
  const openSession = useCallback(async () => {
    const known = snapshotRef.current?.session;
    if (known) return known;
    const session = await openWorkItemReview(item);
    setSessionId(session.id);
    return session;
  }, [item]);
  const addImage = useCallback(
    async (file: File) => {
      const session = await openSession();
      return reviewImageMarkdown(workReviewCall, session.id, file);
    },
    [openSession],
  );
  const write = useCallback(
    async (method: string, params: Record<string, unknown>) => {
      setError("");
      try {
        await writeWorkItemReview(await openSession(), method, params);
        return true;
      } catch (failure) {
        setError(failure instanceof Error ? failure.message : String(failure));
        return false;
      }
    },
    [openSession],
  );
  const send = useCallback(
    async (next: Omit<PendingWrite, "sessionId" | "at">) => {
      const pending: PendingWrite = {
        ...next,
        sessionId: snapshotRef.current?.session.id ?? "",
        at: new Date().toISOString(),
      };
      setPendingWrites((writes) => [
        ...writes.filter((other) => other.id !== next.id),
        pending,
      ]);
      const { method, params } = pendingWriteCall(pending);
      // The desktop away and the item without a review yet: the comment
      // waits on the node with its item, whose review is made when it goes.
      if (bridge.homeAway && !snapshotRef.current) {
        setError("");
        try {
          await bridge.queueForHome(method, null, params, item);
          return true;
        } catch (failure) {
          setError(
            failure instanceof Error ? failure.message : String(failure),
          );
          setPendingWrites((writes) =>
            writes.map((other) =>
              other.id === next.id ? { ...other, error: "not saved" } : other,
            ),
          );
          return false;
        }
      }
      const ok = await write(method, params);
      if (!ok)
        setPendingWrites((writes) =>
          writes.map((other) =>
            other.id === next.id ? { ...other, error: "not saved" } : other,
          ),
        );
      return ok;
    },
    [write, item],
  );
  const undelivered = useMemo(
    () => undeliveredComments(snapshot, "Claude"),
    [snapshot],
  );
  const pendingById = useMemo(
    () => new Map(shownWrites.map((each) => [each.id, each])),
    [shownWrites],
  );
  const view = useWorkItemView();
  return {
    ...view,
    snapshot,
    threads,
    open: threads.filter((thread) => !thread.resolved).length,
    waiting: undelivered
      ? {
          count: undelivered.ids.size,
          waitingFor: workWaiting(snapshot?.session.deliveryError),
          reason: undelivered.reason,
        }
      : null,
    write,
    addImage,
    send,
    pendingById,
    undelivered: undelivered?.ids ?? new Set(),
    error,
  };
}

/**
 * What the detail has open, shared by its description and its threads:
 * where j / k are (a part of a comment `q:COMMENT:PART`, a thread's
 * message `m:COMMENT`, a folded thread `t:THREAD`), the thread being
 * written on a part, the threads folded by hand, the answer being written.
 */
export type WorkItemView = {
  cursor: string | null;
  setCursor: (cursor: string | null) => void;
  /** A thread being written on a comment: the comment, the words quoted. */
  partDraft: ReviewMessagePart | null;
  setPartDraft: (part: ReviewMessagePart | null) => void;
  /** Threads folded or unfolded by hand: resolved ones start folded. */
  flipped: ReadonlySet<string>;
  toggleFold: (thread: ReviewThread) => void;
  /** The thread whose answer is being written. */
  replying: string | null;
  setReplying: (id: string | null) => void;
  /**
   * Only the unresolved threads drawn (gH): the chats' and the reviews'
   * choice too, remembered in the browser.
   */
  openOnly: boolean;
  setOpenOnly: (on: boolean) => void;
  /** The comments' list (T, the chip) is open. */
  panelOpen: boolean;
  setPanelOpen: (open: boolean) => void;
};

export function useWorkItemView(): WorkItemView {
  const [cursor, setCursor] = useState<string | null>(null);
  const [openOnly, setOpenOnly] = useOpenOnly();
  const [panelOpen, setPanelOpen] = useState(false);
  const [partDraft, setPartDraft] = useState<ReviewMessagePart | null>(null);
  const [flipped, setFlipped] = useState<ReadonlySet<string>>(new Set());
  const [replying, setReplying] = useState<string | null>(null);
  const toggleFold = useCallback(
    (thread: ReviewThread) =>
      setFlipped((current) => {
        const next = new Set(current);
        if (next.has(thread.id)) next.delete(thread.id);
        else next.add(thread.id);
        return next;
      }),
    [],
  );
  return {
    cursor,
    setCursor,
    partDraft,
    setPartDraft,
    flipped,
    toggleFold,
    replying,
    setReplying,
    openOnly,
    setOpenOnly,
    panelOpen,
    setPanelOpen,
  };
}

/**
 * The item's threads as the chat's are drawn (MessageThreads): a thread
 * on a part is anchored on the item, its box takes the item's images, a
 * thread's head says where it was written.
 */
export function workThreadsScope(
  api: WorkItemThreadsApi,
  item: string,
  description: ReviewThread | null | undefined,
  onLeave: () => void,
  /** The boxes opened again with their drafts: they take no focus. */
  restored: ReadonlySet<string> = new Set(),
): MessageThreadsScope {
  const byMessage = new Map<string, ReviewThread[]>();
  const drawn = new Set<string>();
  for (const thread of api.threads) {
    for (const comment of thread.comments) drawn.add(comment.id);
    const comment = thread.anchor.message?.comment;
    if (comment)
      byMessage.set(comment, [...(byMessage.get(comment) ?? []), thread]);
  }
  const hidden = resolvedHidden(api.openOnly, api.threads, byMessage);
  // The description is drawn whatever becomes of its thread.
  if (description) hidden.delete(description.id);
  return {
    byMessage,
    hidden,
    cursor: api.cursor,
    setCursor: api.setCursor,
    flipped: api.flipped,
    toggleFold: api.toggleFold,
    replying: api.replying,
    setReplying: api.setReplying,
    partDraft: api.partDraft,
    setPartDraft: api.setPartDraft,
    partAnchor: (part) => ({ work: { item }, message: part }),
    partPlaceholder: "Comment on this part...",
    pendingById: api.pendingById,
    undelivered: api.waiting
      ? {
          ids: api.undelivered,
          text: api.waiting.waitingFor
            ? `Waiting: ${api.waiting.waitingFor}`
            : `Not delivered: ${api.waiting.reason}`,
          // Waiting comments go by themselves: no Retry.
          retry: !api.waiting.waitingFor,
        }
      : null,
    write: api.write,
    send: api.send,
    box: (key) => {
      const draft = workItemDraft(item, workBoxDraftKey(key));
      return {
        onAddImage: api.addImage,
        draft,
        ...(restored.has(draft.key) ? { autoFocus: false } : {}),
      };
    },
    onLeave,
    head: (thread) => {
      const part = thread.anchor.message;
      if (thread.anchor.work?.quote)
        return (
          <blockquote className="work-thread-quote">
            {thread.anchor.work.quote}
          </blockquote>
        );
      if (thread.id === description?.id)
        return <p className="work-thread-on">On the description</p>;
      // On a comment not drawn (one deleted): on its own, with the words.
      if (part && !drawn.has(part.comment))
        return part.quote ? (
          <blockquote className="work-thread-quote">{part.quote}</blockquote>
        ) : (
          <p className="work-thread-on">On an earlier comment</p>
        );
      return undefined;
    },
  };
}

/**
 * The item's description (the first comment of its description thread),
 * a message in parts as the comments are: the threads on its parts under
 * them, its + in the chat's gutter, Reply under it (a thread on the whole
 * description) and the threads on the whole of it after.
 */
export function WorkDescription({
  api,
  item,
  thread,
  onLeave,
}: {
  api: WorkItemThreadsApi;
  item: string;
  thread: ReviewThread;
  onLeave: () => void;
}) {
  const message = thread.comments[0];
  if (!message) return null;
  const scope = workThreadsScope(api, item, thread, onLeave);
  // A design doc: its lines are its source's wrapping, its headings and
  // tables read as a document's.
  const document = workDescriptionIsDocument(message.body);
  return (
    <div
      className={`work-description${document ? " is-document" : ""}`}
      aria-label="Description"
    >
      <div className="chat-review" data-message-id={message.id}>
        <ThreadMessageBody
          scope={scope}
          thread={thread}
          message={message}
          single
          actions
          breaks={!document}
        />
      </div>
    </div>
  );
}

/**
 * An item's threads in its detail, and a box for a new comment: `reply`
 * opens the box on the last thread, `compose` a new thread's box. The
 * description thread (the item's text when it was added, shown as the
 * detail's description) is drawn from its answers on. A thread on a part
 * of a comment (anchor `message`: the thread, the comment, the words) is
 * drawn under that part, in the comment, as a chat's threads on a
 * message's parts are (MessageThreads); words selected in a comment offer
 * Comment, a thread quoting them.
 */
export function WorkItemThreads({
  item,
  api,
  description,
  compose,
  onComposeDone,
  onLeave,
}: {
  item: string;
  api: WorkItemThreadsApi;
  /** The thread holding the item's description, shown above. */
  description?: ReviewThread | null;
  /** The box to open now: a new comment, or a reply to the last thread. */
  compose: "comment" | "reply" | null;
  onComposeDone: () => void;
  /** Esc in a box: the keys go back to the detail. */
  onLeave: () => void;
}) {
  // A box left with words in it opens again with them: the new comment
  // first, else a reply, else a thread on a part.
  const [composing, setComposing] = useState(
    () =>
      peekReviewDraft(workItemDrafts(item), WORK_COMMENT_DRAFT) !== undefined,
  );
  /** Opened again with its draft: it takes no focus (the detail's keys). */
  const [restoredComment] = useState(composing);
  const [restored, setRestored] = useState<ReadonlySet<string>>(new Set());
  const reopened = useRef(composing);
  useEffect(() => {
    if (reopened.current || !api.threads.length) return;
    reopened.current = true;
    if (api.replying || api.partDraft) return;
    const keys = reviewDraftKeys(workItemDrafts(item));
    const reply = api.threads.find(
      (thread) =>
        !thread.resolved &&
        keys.includes(workBoxDraftKey({ reply: thread.id })),
    );
    if (reply) {
      setRestored(new Set([workBoxDraftKey({ reply: reply.id })]));
      return api.setReplying(reply.id);
    }
    for (const key of keys) {
      if (!key.startsWith("part:")) continue;
      try {
        const part = JSON.parse(key.slice("part:".length)) as ReviewMessagePart;
        if (!api.threads.some((thread) => thread.id === part.thread)) continue;
        setRestored(new Set([key]));
        return api.setPartDraft(part);
      } catch {}
    }
  }, [api.threads]);
  const rootRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (compose === "comment") setComposing(true);
    else if (compose === "reply") {
      const live = api.threads.filter((t) => !t.resolved);
      const last = live[live.length - 1] ?? api.threads[api.threads.length - 1];
      if (last) api.setReplying(last.id);
      else setComposing(true);
    }
    if (compose) onComposeDone();
    // A later change of compose opens the box again; the threads read
    // then are the current ones.
  }, [compose]);
  const scope = workThreadsScope(api, item, description, onLeave, restored);
  // A thread on a comment is drawn in it; one on a comment not drawn (one
  // deleted), on its own.
  const roots = api.threads.filter((thread) => {
    if (scope.hidden?.has(thread.id)) return false;
    const parent = thread.anchor.message?.comment;
    return !parent || !drawnIn(api, parent);
  });

  // Words selected in a comment (the description too) offer a thread on
  // it, quoting them.
  const [selection, clearSelection] = useSelectedWords((start) =>
    workWordsLocate(
      rootRef.current?.closest<HTMLElement>("[data-work-keys]") ??
        rootRef.current,
      description?.id ?? null,
    )(start),
  );

  return (
    <div
      className="work-threads chat-review"
      data-work-threads={item}
      ref={rootRef}
    >
      {api.error ? (
        <p className="work-threads-error" role="alert">
          {api.error}
        </p>
      ) : null}
      {roots.map((shown) => {
        // The description's own thread: its answers, under the description.
        const thread =
          shown.id === description?.id
            ? { ...shown, comments: shown.comments.slice(1) }
            : shown;
        return thread.comments.length ? (
          <MessageThread key={thread.id} thread={thread} scope={scope} />
        ) : null;
      })}
      {composing ? (
        <div className="chat-thread is-draft">
          <ThreadEditor
            placeholder="Comment for the owner session..."
            onAddImage={api.addImage}
            draft={workItemDraft(item, WORK_COMMENT_DRAFT)}
            autoFocus={!restoredComment}
            onLeave={onLeave}
            onClose={() => {
              setComposing(false);
              onLeave();
            }}
            onSave={(text, id) =>
              api.send(workCommentWrite(item, text, id)).then((ok) => {
                if (!ok) return;
                setComposing(false);
                onLeave();
              })
            }
          />
        </div>
      ) : (
        <div className="work-threads-bar">
          <button
            type="button"
            className="primary"
            onClick={() => setComposing(true)}
          >
            Comment (c)
          </button>
          {api.waiting ? (
            <span className="work-threads-waiting" role="status">
              {api.waiting.waitingFor
                ? `${api.waiting.count} waiting`
                : `${api.waiting.count} not delivered`}
            </span>
          ) : null}
        </div>
      )}
      {selection ? (
        <SelectionOffer
          at={selection}
          // Over the board's floating panel.
          className="work-thread-select"
          onClick={() => {
            api.setPartDraft({
              thread: selection.thread,
              comment: selection.comment,
              quote: selection.quote.slice(0, 4000),
            });
            clearSelection();
            window.getSelection()?.removeAllRanges();
          }}
        />
      ) : null}
    </div>
  );
}

/** Whether a comment of the item's threads is drawn (any of them is). */
function drawnIn(api: WorkItemThreadsApi, comment: string): boolean {
  return api.threads.some((thread) =>
    thread.comments.some((each) => each.id === comment),
  );
}

/**
 * Where words selected in the detail are: the thread and comment they are
 * in (a nested thread's own for words of its messages; the description's
 * thread for its words), not in a box being written.
 */
export function workWordsLocate(
  root: HTMLElement | null,
  description: string | null,
): (start: Element) => { thread: string; comment: string } | null {
  return (start) => {
    if (
      !root?.contains(start) ||
      start.closest(".chat-thread-editor, input, textarea")
    )
      return null;
    const body = start.closest<HTMLElement>("[data-message-id]");
    const comment = body?.dataset.messageId;
    const thread =
      body?.closest<HTMLElement>(".chat-thread[data-thread-id]")?.dataset
        .threadId ?? (body?.closest(".work-description") ? description : null);
    return comment && thread ? { thread, comment } : null;
  };
}

/**
 * The chat threads' keys on an item's detail (`list`: its description and
 * threads): j / k through the parts of its comments and the threads'
 * messages, c on a part comments on it (a thread on it, quoting it), on
 * a message answers its thread, R on a message (the description too)
 * answers the whole message, r resolves, za folds, n / N thread to
 * thread. `fallback` takes the detail's own keys (s, t, o, dd), and c /
 * r with no stop under the cursor (a new comment, an answer to the last
 * thread).
 */
export function useWorkItemKeys({
  api,
  description,
  getList,
  fallback,
}: {
  api: WorkItemThreadsApi;
  description: ReviewThread | null | undefined;
  getList: () => HTMLElement | null;
  fallback: (key: string) => boolean;
}) {
  const threadsById = useMemo(
    () => new Map(api.threads.map((thread) => [thread.id, thread])),
    [api.threads],
  );
  const goToThread = (id: string, commentId?: string) => {
    const list = getList();
    const element = list?.querySelector<HTMLElement>(
      `.chat-thread[data-thread-id="${CSS.escape(id)}"]`,
    );
    if (!list || !element) return;
    const stop = element.dataset.chatStop
      ? element
      : (commentId &&
          element.querySelector<HTMLElement>(
            `[data-chat-stop="m:${CSS.escape(commentId)}"]`,
          )) ||
        element.querySelector<HTMLElement>("[data-chat-stop]");
    if (stop?.dataset.chatStop) api.setCursor(stop.dataset.chatStop);
    (stop ?? element).scrollIntoView({ block: "center" });
    list.focus({ preventScroll: true });
  };
  /** The ids of the threads drawn, in the order they are. */
  const drawnIds = () =>
    Array.from(
      getList()?.querySelectorAll<HTMLElement>(
        ".chat-thread[data-thread-id]:not(.is-draft)",
      ) ?? [],
      (card) => card.dataset.threadId ?? "",
    );
  // Read again as the threads are drawn: what the chip counts and steps.
  const [drawn, setDrawn] = useState<readonly string[]>([]);
  const drawnIdsRef = useRef(drawnIds);
  drawnIdsRef.current = drawnIds;
  useLayoutEffect(() => {
    const next = drawnIdsRef.current();
    setDrawn((current) =>
      current.length === next.length &&
      current.every((id, index) => id === next[index])
        ? current
        : next,
    );
  }, [api.threads, api.flipped, api.openOnly]);
  const order = useMemo(
    () => workThreadOrder(api.threads, description, drawn),
    [api.threads, description, drawn],
  );
  const cursorThread = threadAtCursor(api.cursor, order);
  /** A word on a step (wrapped around), gone after a moment. */
  const [notice, setNotice] = useState("");
  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(""), 1800);
    return () => window.clearTimeout(timer);
  }, [notice]);
  /** To a thread: those it is in (and itself, folded by hand) unfolded. */
  const reveal = (id: string) => {
    const thread = threadsById.get(id);
    if (!thread) return;
    const folds = foldsToReveal(thread, threadsById, api.flipped);
    if (!folds.length) {
      goToThread(id);
      return;
    }
    for (const fold of folds) {
      const each = threadsById.get(fold);
      if (each) api.toggleFold(each);
    }
    requestAnimationFrame(() => goToThread(id));
  };
  /** Where the cursor is among the threads: on one, or before one. */
  const place = (current: readonly ReviewThread[], direction: 1 | -1) => {
    const index = cursorThread
      ? current.findIndex((thread) => thread.id === cursorThread)
      : -1;
    if (index >= 0) return { index, on: true } satisfies NavPlace;
    // On a part of a comment: before the first thread drawn after it.
    const list = getList();
    const here = list?.querySelector(
      "[data-chat-stop].is-focused, .rc-part.is-focused",
    );
    if (list && here) {
      const after = Array.from(
        list.querySelectorAll<HTMLElement>(".chat-thread[data-thread-id]"),
      ).find(
        (element) =>
          !!(
            here.compareDocumentPosition(element) &
            Node.DOCUMENT_POSITION_FOLLOWING
          ),
      );
      const at = after
        ? current.findIndex((t) => t.id === after.dataset.threadId)
        : -1;
      return { index: at < 0 ? current.length : at, on: false };
    }
    return { index: direction === 1 ? 0 : current.length, on: false };
  };
  /** gn / gN, the chip's arrows: the next or previous unresolved thread. */
  const jumpUnresolved = (direction: 1 | -1) => {
    // Read as drawn now: a step right after a change.
    const current = workThreadOrder(api.threads, description, drawnIds());
    const step = stepUnresolved(current, place(current, direction), direction);
    if (!step) {
      setNotice("No unresolved comment on this item.");
      return;
    }
    if (step.wrapped) setNotice(stepNotice(step, direction));
    reveal(step.id);
  };
  const draftOpen = () => {
    const draft = getList()?.querySelector<HTMLElement>(
      ".chat-thread.is-draft .cm-content",
    );
    if (draft) draft.focus();
    return !!draft;
  };
  useThreadKeys(getList, undefined, {
    // The detail does not scroll: the board's body around it does.
    outerScroller: true,
    stops: messageStops,
    keyOf: messageStopKey,
    stopAt: (target) =>
      target.closest<HTMLElement>("[data-chat-stop], [data-part]"),
    cursor: api.cursor,
    setCursor: api.setCursor,
    threadsById,
    flipped: api.flipped,
    openOnly: api.openOnly,
    toggleFold: api.toggleFold,
    goToThread,
    goToComment: (thread, comment) => goToThread(thread.id, comment),
    openOverview: () => api.setPanelOpen(true),
    jumpUnresolved,
    toggleOpenOnly: () => api.setOpenOnly(!api.openOnly),
    resolve: (thread) =>
      void api.write("review.resolve", {
        comment_id: thread.id,
        resolved: !thread.resolved,
      }),
    remove: (thread) =>
      void api.write("review.delete", { comment_id: thread.id }),
    reply: (thread) => api.setReplying(thread.id),
    // A part of a comment (the description's too): a thread on it.
    commentFirst: (here, thread) =>
      commentOnPart(getList(), here, thread, api.setPartDraft, (part) =>
        part.closest(".work-description") ? description?.id : undefined,
      ),
    // R on a comment (the description too): a thread on the whole of it.
    replyMessage: (here, thread) =>
      replyOnMessage(getList(), here, thread, api.setPartDraft, (part) =>
        part.closest(".work-description") ? description?.id : undefined,
      ),
    comment: () => false,
    otherKey: (key, at) => {
      const inThread = !!at.here?.closest("[data-thread-id]");
      if (key === "c" || key === "Enter") {
        if (at.here) return false;
        return draftOpen() || fallback(key === "Enter" ? "c" : key);
      }
      if ((key === "r" || key === "dd") && inThread) return false;
      return fallback(key);
    },
  });
  return {
    jumpUnresolved,
    goToThread: reveal,
    order,
    position: unresolvedPosition(order, cursorThread),
    notice,
  };
}

/** What the detail's comments control needs (useWorkItemKeys). */
export type WorkThreadsNav = ReturnType<typeof useWorkItemKeys>;

/**
 * The item's threads in the order they are read: those drawn as they are,
 * one on a part of a thread's comment and not drawn (that thread folded)
 * right after it, the others after all. The description's thread counts
 * once it has answers.
 */
export function workThreadOrder(
  threads: readonly ReviewThread[],
  description: ReviewThread | null | undefined,
  drawn: readonly string[],
): ReviewThread[] {
  const byId = new Map(threads.map((thread) => [thread.id, thread]));
  const drawnAt = new Map(drawn.map((id, index) => [id, index]));
  const keys = new Map<string, (number | string)[]>();
  const keyOf = (
    thread: ReviewThread,
    seen: Set<string>,
  ): (number | string)[] => {
    const known = keys.get(thread.id);
    if (known) return known;
    const at = drawnAt.get(thread.id);
    const holder = thread.anchor.message?.thread;
    const parent = holder ? byId.get(holder) : undefined;
    let key: (number | string)[];
    if (at !== undefined) key = [at];
    else if (parent && !seen.has(parent.id)) {
      seen.add(parent.id);
      key = [...keyOf(parent, seen), thread.createdAt];
    } else key = [Number.MAX_SAFE_INTEGER, thread.createdAt];
    keys.set(thread.id, key);
    return key;
  };
  return threads
    .filter(
      (thread) =>
        thread.comments.length > (thread.id === description?.id ? 1 : 0),
    )
    .map((thread) => ({ thread, key: keyOf(thread, new Set([thread.id])) }))
    .sort((a, b) => compareKeys(a.key, b.key))
    .map(({ thread }) => thread);
}

/**
 * The item's comments' one control, as a chat's and a review's
 * (ThreadsStatus): how many are open, where you are among them, the
 * previous / next unresolved one (gN / gn), the list (T) and the choice to
 * show only the unresolved ones (gH); a word after a step wraps around.
 */
export function WorkThreadsStatus({
  api,
  nav,
}: {
  api: WorkItemThreadsApi;
  nav: WorkThreadsNav;
}) {
  return (
    <span className="work-threads-status">
      <ThreadsStatus
        className="chat-threads-chip"
        threads={nav.order}
        open={api.panelOpen}
        onToggle={() => api.setPanelOpen(!api.panelOpen)}
        position={nav.position}
        openOnly={api.openOnly}
        onStep={nav.jumpUnresolved}
        onOpenOnly={api.setOpenOnly}
      />
      {nav.notice ? (
        <span className="chat-unresolved-notice" role="status">
          {nav.notice}
        </span>
      ) : null}
    </span>
  );
}

/**
 * The item's comments as a chat's list them (ThreadsPanel), open ones
 * first: Go to one closes it and goes there, Reply too and opens its box.
 */
export function WorkThreadsPanel({
  api,
  nav,
  description,
  onLeave,
}: {
  api: WorkItemThreadsApi;
  nav: WorkThreadsNav;
  description: ReviewThread | null | undefined;
  onLeave: () => void;
}) {
  const place = useRef<ThreadsPanelPlace>({
    query: "",
    selectedId: null,
    unfolded: [],
    scrollTop: 0,
  }).current;
  const threads = useMemo<PanelThread[]>(() => {
    const comments = new Map<string, string>();
    for (const thread of api.threads)
      for (const comment of thread.comments)
        comments.set(comment.id, thread.id);
    return conversationOrder(nav.order).map((thread) => {
      const part = thread.anchor.message;
      const onDescription =
        thread.id === description?.id ||
        (!!part && comments.get(part.comment) === description?.id);
      const shown =
        thread.id === description?.id
          ? thread.comments.slice(1)
          : thread.comments;
      const last = shown[shown.length - 1];
      return {
        id: thread.id,
        resolved: thread.resolved,
        where:
          (thread.anchor.work?.quote ?? part?.quote ?? "").split("\n")[0] ?? "",
        meta: onDescription
          ? part?.quote
            ? "On the description's words"
            : "On the description"
          : part
            ? "On a comment's words"
            : "On the item",
        when: last ? formatUiDateTime(last.updatedAt) : undefined,
        comments: shown.map(({ id, author, body }) => ({ id, author, body })),
        canReply: true,
      };
    });
  }, [api.threads, nav.order, description]);
  const close = () => {
    api.setPanelOpen(false);
    onLeave();
  };
  return (
    // Over the detail, where its scroller is: it takes no room in it.
    <div className="work-threads-panel-anchor">
      <ThreadsPanel
        className="work-threads-panel"
        promote={false}
        place={place}
        threads={threads}
        onClose={close}
        onGo={(id) => {
          close();
          nav.goToThread(id);
        }}
        onResolve={(id) => {
          const thread = api.threads.find((each) => each.id === id);
          if (thread)
            void api.write("review.resolve", {
              comment_id: id,
              resolved: !thread.resolved,
            });
        }}
        onReply={(id) => {
          close();
          nav.goToThread(id);
          api.setReplying(id);
        }}
        renderBody={(_, body) => <NoteBody text={body} />}
      />
    </div>
  );
}

/** Whether a thread's last word is the user's (for the card's badge). */
export function lastByUser(thread: ReviewThread): boolean {
  return thread.comments[thread.comments.length - 1]?.author === REVIEW_USER;
}

import {
  ArrowLeft,
  ChevronRight,
  Columns2,
  LoaderCircle,
  Send,
  Square,
  X,
} from "lucide-react";
import {
  type KeyboardEvent as ReactKeyboardEvent,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  type AgentTaskStateResult,
  getAgentTaskState,
  messageUuid,
  sendAgentTask,
  stopAgentTask,
} from "../agentChat";
import {
  type AgentTask,
  type AgentTaskDetail,
  taskElapsed,
  taskStatusLabel,
} from "../agentTasks";
import { useLayoutPreferences } from "../layoutPreferences";
import type { Pane } from "../types";
import { useConnectionClient } from "../useConnectionClient";
import { markTaskFailureSeen } from "../workspaceTreeTasks";
import { FailedTaskNote, showsFailure } from "./FailedTaskNote";
import {
  endOlder,
  type HistoryEntry,
  type OlderWindow,
  slideOlder,
  withOlderEntries,
} from "./agentHistory";
import { AgentHistoryChat, type ChatItem } from "./AgentHistoryChat";
import { groupHistoryChatItems } from "./agentHistoryView";
import type { OutboxMessage } from "./chatOutbox";
import { OlderHistoryRow, olderEnd, useOlderHistory } from "./useOlderHistory";
import "./SubagentChatView.css";

const POLL_MS = 2500;

type PendingSubagentMessage = {
  id: string;
  text: string;
  sentAt: string;
  sentAtMs: number;
  state: "sending" | "sent" | "queued";
  baselineMatches: number;
};

const EMPTY_BEFORE: ReadonlySet<string> = new Set();

function countMatchingUserEntries(
  entries: readonly HistoryEntry[],
  trimmedText: string,
): number {
  let count = 0;
  for (const entry of entries) {
    if (entry.role === "user" && entry.text.trim() === trimmedText) {
      count += 1;
    }
  }
  return count;
}

/**
 * The relayed entries (`agent_chat.task.state`'s, Maki's) the stored
 * transcript does not show yet, by their words.
 */
export function unstoredLiveEntries(
  live: readonly HistoryEntry[] | undefined,
  stored: readonly HistoryEntry[],
): HistoryEntry[] {
  if (!live?.length) return [];
  const key = (entry: HistoryEntry) =>
    `${entry.role}\n${entry.kind}\n${entry.text.trim()}`;
  const shown = new Set(stored.map(key));
  return live.filter((entry) => !shown.has(key(entry)));
}

function reconcilePendingMessages(
  pending: readonly PendingSubagentMessage[],
  entries: readonly HistoryEntry[],
): PendingSubagentMessage[] {
  if (pending.length === 0) return pending as PendingSubagentMessage[];
  const counts = new Map<string, number>();
  for (const entry of entries) {
    if (entry.role !== "user") continue;
    const key = entry.text.trim();
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const kept = pending.filter((message) => {
    const seen = counts.get(message.text.trim()) ?? 0;
    return seen <= message.baselineMatches;
  });
  return kept.length === pending.length
    ? (pending as PendingSubagentMessage[])
    : kept;
}

export type SubagentChatViewProps = {
  pane: Pane;
  /** Effective agent of the pane (defaults to `pane.agent`). */
  agent?: string | null;
  task: AgentTask;
  parentTitle: string;
  /** Override mobile layout detection (hides the split toggle when true). */
  mobile?: boolean;
  split?: boolean;
  onToggleSplit?: () => void;
  /** Render the view's own header bar (hidden in single-view mode, where the subagent tree above the chat names it). */
  showHeader?: boolean;
  onClose: () => void;
  onOpenEntry?: (entry: HistoryEntry) => void;
  imageUrl?: (path: string) => string;
  sentImageUrl?: (uuid: string, index: number) => Promise<string>;
};

const noopOpenEntry = () => {};

/**
 * Lightweight virtual chat view for a single subagent scoped to its parent
 * session. Renders the full `AgentHistoryChat` timeline, polls live updates,
 * and provides a direct messaging composer for the subagents that take
 * messages: AGY's (Roamgate runs them), and Maki's when its process offers
 * task control (`agent_chat.task.state` answers for them).
 */
export function SubagentChatView({
  pane,
  agent,
  task,
  parentTitle,
  mobile: mobileProp,
  split = false,
  onToggleSplit,
  showHeader = true,
  onClose,
  onOpenEntry,
  imageUrl,
  sentImageUrl,
}: SubagentChatViewProps) {
  const layout = useLayoutPreferences();
  const isMobile = mobileProp ?? layout.mobile;
  const client = useConnectionClient();

  const effectiveAgent = agent ?? pane.agent;
  const directAgent =
    task.kind === "agent" && task.agentId
      ? effectiveAgent === "agy" || effectiveAgent === "maki"
        ? effectiveAgent
        : null
      : null;
  const directAgentId = directAgent ? (task.agentId ?? null) : null;

  const [detail, setDetail] = useState<AgentTaskDetail | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [loadError, setLoadError] = useState("");
  const [directState, setDirectState] = useState<AgentTaskStateResult | null>(
    null,
  );
  // Why Maki's subagent takes no messages (its state's refusal: an old
  // Maki, no running conversation).
  const [directRefusal, setDirectRefusal] = useState("");
  // Whether Maki answered this subagent's state once.
  const directAnsweredRef = useRef(false);
  const [pendingMessages, setPendingMessages] = useState<
    PendingSubagentMessage[]
  >([]);
  const [draft, setDraft] = useState("");
  const [sending, setSending] = useState(false);
  const [stopping, setStopping] = useState(false);
  const [sendError, setSendError] = useState("");

  const listRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const scopeSeqRef = useRef(0);
  // The subagent's last entries (the page agent_task.get gives without
  // before_id): what scrolling up reads older ones before, as the chat does.
  const scopeKey = JSON.stringify([
    client.connectionId,
    pane.pane_id,
    effectiveAgent,
    task.id,
  ]);
  const windowRef = useRef<OlderWindow | null>(null);
  const taskParams = useMemo(
    () => ({
      pane_id: pane.pane_id,
      workspace_id: pane.workspace_id,
      tab_id: pane.tab_id,
      agent: effectiveAgent,
      task_id: task.id,
    }),
    [effectiveAgent, pane.pane_id, pane.tab_id, pane.workspace_id, task.id],
  );
  const {
    older,
    olderRef,
    loading: olderLoading,
    setOlder,
    reset: resetOlder,
  } = useOlderHistory({
    windowRef,
    readPage: (beforeId, limit) =>
      client.call("agent_task.get", {
        ...taskParams,
        before_id: beforeId,
        limit,
      }),
    isCurrent: () => true,
    scrollerRef: listRef,
    itemsRef: contentRef,
  });
  // The last page as shown (windowRef is the same, for what reads it later).
  const shownWindow = useMemo(
    (): OlderWindow | null =>
      detail?.entries
        ? { cursor: { epoch: scopeKey }, messages: detail.entries }
        : null,
    [detail?.entries, scopeKey],
  );
  const shownEntries = useMemo(
    () => withOlderEntries(older, shownWindow),
    [older, shownWindow],
  );
  const entriesRef = useRef<readonly HistoryEntry[]>([]);
  entriesRef.current = shownEntries;

  // Mark failed subagent as seen so Workspaces tree clears the unseen alert.
  useEffect(() => {
    if (task.status === "failed") {
      markTaskFailureSeen(client.connectionId, pane.pane_id, task.id);
    }
  }, [client.connectionId, pane.pane_id, task.id, task.status]);

  const fetchSnapshot = useCallback(async () => {
    const seq = scopeSeqRef.current;
    const isCurrent = () => scopeSeqRef.current === seq;

    const taskPromise = client
      .call("agent_task.get", taskParams)
      .then((result) => {
        if (!isCurrent()) return;
        const nextDetail = result as AgentTaskDetail;
        // Older entries read by scrolling up stay in front of the last
        // page: what it let go of joins them. None before it: the
        // conversation starts there.
        const previous = windowRef.current;
        const next: OlderWindow | null = nextDetail.entries
          ? { cursor: { epoch: scopeKey }, messages: nextDetail.entries }
          : null;
        windowRef.current = next;
        let nextOlder = slideOlder(olderRef.current, previous, next);
        if (next && nextDetail.has_more === false && !nextOlder)
          nextOlder = endOlder(null, scopeKey);
        setOlder(nextOlder);
        setDetail(nextDetail);
        setLoaded(true);
        setLoadError("");
        setPendingMessages((current) =>
          reconcilePendingMessages(current, nextDetail.entries ?? []),
        );
      })
      .catch((caught) => {
        if (!isCurrent()) return;
        setLoaded(true);
        setLoadError(caught instanceof Error ? caught.message : String(caught));
      });

    const statePromise = directAgentId
      ? getAgentTaskState(client, pane.pane_id, directAgentId).then((state) => {
          if (!isCurrent()) return;
          if (state.ok) {
            directAnsweredRef.current = true;
            setDirectState(state);
            setDirectRefusal("");
          } else if (directAgent === "maki" && !directAnsweredRef.current) {
            // A refusal after Maki once answered (a subagent it has not
            // heard from yet, a slow read) keeps the composer.
            setDirectState(null);
            setDirectRefusal(state.error || "");
          }
        })
      : Promise.resolve();

    await Promise.all([taskPromise, statePromise]);
  }, [
    directAgent,
    directAgentId,
    client,
    olderRef,
    pane.pane_id,
    scopeKey,
    setOlder,
    taskParams,
  ]);

  // Reset state and perform initial load when task or pane changes.
  useEffect(() => {
    scopeSeqRef.current += 1;
    windowRef.current = null;
    resetOlder();
    setDetail(null);
    setLoaded(false);
    setLoadError("");
    setDirectState(null);
    setDirectRefusal("");
    directAnsweredRef.current = false;
    setPendingMessages([]);
    setDraft("");
    setSending(false);
    setStopping(false);
    setSendError("");
    void fetchSnapshot();
    return () => {
      scopeSeqRef.current += 1;
    };
  }, [fetchSnapshot, resetOlder]);

  const mergedTask: AgentTask = detail?.task
    ? { ...task, ...detail.task }
    : task;
  const isRunning =
    task.status === "running" ||
    detail?.task?.status === "running" ||
    !!directState?.running;
  const displayTask: AgentTask =
    isRunning && mergedTask.status !== "running"
      ? { ...mergedTask, status: "running" }
      : mergedTask;
  const shouldPoll = isRunning || pendingMessages.length > 0;

  // Poll every 2.5s while running or awaiting sent messages, pausing when hidden.
  useEffect(() => {
    if (!shouldPoll) return;
    let active = true;
    let timer: number | undefined;
    const schedule = () => {
      timer = window.setTimeout(() => {
        if (!active) return;
        if (document.hidden) {
          schedule();
          return;
        }
        void fetchSnapshot().finally(() => {
          if (active) schedule();
        });
      }, POLL_MS);
    };
    schedule();
    const onVisibility = () => {
      if (active && !document.hidden) {
        void fetchSnapshot();
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      active = false;
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [fetchSnapshot, shouldPoll]);

  // Elapsed timer ticks only while running.
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!isRunning) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [isRunning]);

  const { items, outbox } = useMemo(() => {
    // What the agent relayed of it that its transcript does not have yet.
    const liveEntries = unstoredLiveEntries(directState?.entries, shownEntries);
    const baseEntries = liveEntries.length
      ? [...shownEntries, ...liveEntries]
      : shownEntries;
    const queuedSynthetic: HistoryEntry[] = [];
    const sendingOutbox: OutboxMessage[] = [];
    for (const pending of pendingMessages) {
      if (pending.state === "queued") {
        queuedSynthetic.push({
          id: `subagent-queued:${pending.id}`,
          role: "user",
          kind: "message",
          text: pending.text,
          sent_at: pending.sentAt,
          queued: true,
        });
      } else {
        sendingOutbox.push({
          id: pending.id,
          paneId: pane.pane_id,
          text: pending.text,
          sentAtMs: pending.sentAtMs,
          before: EMPTY_BEFORE,
          state: pending.state,
        });
      }
    }
    const combinedEntries = queuedSynthetic.length
      ? [...baseEntries, ...queuedSynthetic]
      : baseEntries;
    const chatItems: ChatItem[] = groupHistoryChatItems(combinedEntries);
    // Above the oldest entry shown: older ones loading, or none left.
    const end = olderEnd(older, shownWindow);
    if (chatItems.length && (olderLoading || end))
      chatItems.unshift({
        type: "custom",
        id: "older",
        node: <OlderHistoryRow loading={olderLoading} end={end} />,
        transient: true,
      });
    return { items: chatItems, outbox: sendingOutbox };
  }, [
    directState?.entries,
    older,
    olderLoading,
    pane.pane_id,
    pendingMessages,
    shownEntries,
    shownWindow,
  ]);

  // AGY's subagents always take messages (Roamgate starts them); Maki's
  // once its process answered for them.
  const canMessage =
    directAgent === "agy" || (directAgent === "maki" && !!directState?.ok);
  // Maki's answer is not in yet: neither the composer nor the note.
  const directPending =
    directAgent === "maki" && !directState && !directRefusal;

  const handleSend = useCallback(async () => {
    if (!directAgentId || !canMessage || sending) return;
    const text = draft.trim();
    if (!text) return;
    const pendingId = messageUuid();
    const existingMatches = countMatchingUserEntries(entriesRef.current, text);
    const existingPendingMatches = pendingMessages.filter(
      (message) => message.text.trim() === text,
    ).length;
    const nowMs = Date.now();
    const optimistic: PendingSubagentMessage = {
      id: pendingId,
      text,
      sentAt: new Date(nowMs).toISOString(),
      sentAtMs: nowMs,
      state: "sending",
      baselineMatches: existingMatches + existingPendingMatches,
    };
    setDraft("");
    setSendError("");
    setSending(true);
    setPendingMessages((current) => [...current, optimistic]);

    const result = await sendAgentTask(
      client,
      pane.pane_id,
      directAgentId,
      text,
    );
    setSending(false);
    if (!result.ok) {
      setPendingMessages((current) =>
        current.filter((message) => message.id !== pendingId),
      );
      setDraft((current) => (current ? current : text));
      setSendError(result.error || "Failed to send message to subagent.");
      return;
    }

    setPendingMessages((current) =>
      current.map((message) =>
        message.id === pendingId
          ? { ...message, state: result.queued ? "queued" : "sent" }
          : message,
      ),
    );
    setDirectState((current) => ({
      ok: true,
      active: true,
      running: result.running ?? true,
      queued:
        result.queued_count ??
        (result.queued ? (current?.queued ?? 0) + 1 : (current?.queued ?? 0)),
      error: null,
    }));
    void fetchSnapshot();
  }, [
    canMessage,
    directAgentId,
    client,
    draft,
    fetchSnapshot,
    pane.pane_id,
    pendingMessages,
    sending,
  ]);

  const handleStop = useCallback(async () => {
    if (!directAgentId || !canMessage || stopping) return;
    setStopping(true);
    setSendError("");
    const result = await stopAgentTask(client, pane.pane_id, directAgentId);
    setStopping(false);
    if (!result.ok) {
      setSendError(result.reason || "Failed to stop subagent.");
      return;
    }
    void fetchSnapshot();
  }, [
    canMessage,
    directAgentId,
    client,
    fetchSnapshot,
    pane.pane_id,
    stopping,
  ]);

  const onKeyDown = (event: ReactKeyboardEvent<HTMLTextAreaElement>) => {
    if (
      event.key === "Enter" &&
      !event.shiftKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      !event.nativeEvent.isComposing
    ) {
      event.preventDefault();
      void handleSend();
    }
  };

  const elapsed = taskElapsed(displayTask, now);
  const queuedCount = directState?.queued ?? 0;

  return (
    <section
      className="subagent-chat-view"
      aria-label={`Subagent: ${displayTask.title}`}
    >
      {showHeader ? (
        <header className="subagent-chat-head">
          <button
            type="button"
            className="agent-history-icon subagent-chat-back"
            aria-label="Back to parent chat"
            title="Back to parent chat"
            onClick={onClose}
          >
            <ArrowLeft size={14} aria-hidden="true" />
          </button>
          <div className="subagent-chat-breadcrumb">
            <span className="subagent-chat-parent" title={parentTitle}>
              {parentTitle}
            </span>
            <ChevronRight
              size={12}
              className="subagent-chat-sep"
              aria-hidden="true"
            />
            <strong className="subagent-chat-title" title={displayTask.title}>
              {displayTask.title}
            </strong>
          </div>
          <div className="subagent-chat-meta">
            <span className={`subagent-chat-status is-${displayTask.status}`}>
              {displayTask.status === "running" ? (
                <LoaderCircle
                  size={11}
                  className="subagent-chat-spinner"
                  aria-hidden="true"
                />
              ) : null}
              {taskStatusLabel(displayTask)}
            </span>
            {elapsed ? (
              <span className="subagent-chat-elapsed">{elapsed}</span>
            ) : null}
            {displayTask.detail ? (
              <span className="subagent-chat-detail" title={displayTask.detail}>
                {displayTask.detail}
              </span>
            ) : null}
          </div>
          <div className="subagent-chat-actions">
            {!isMobile && onToggleSplit ? (
              <button
                type="button"
                className="agent-history-icon"
                aria-label="Split beside parent"
                aria-pressed={split}
                title={split ? "Focus subagent view" : "Split beside parent"}
                onClick={onToggleSplit}
              >
                <Columns2 size={14} aria-hidden="true" />
              </button>
            ) : null}
            <button
              type="button"
              className="agent-history-icon"
              aria-label="Close subagent view"
              title="Close"
              onClick={onClose}
            >
              <X size={14} aria-hidden="true" />
            </button>
          </div>
        </header>
      ) : null}

      {loadError ? (
        <div className="subagent-chat-error" role="alert">
          {loadError}
        </div>
      ) : null}

      <div className="subagent-chat-body">
        {!loaded && items.length === 0 && outbox.length === 0 ? (
          <div className="subagent-chat-loading" role="status">
            <LoaderCircle
              size={16}
              className="subagent-chat-spinner"
              aria-hidden="true"
            />
            <span>Loading subagent conversation...</span>
          </div>
        ) : items.length === 0 &&
          outbox.length === 0 &&
          !isRunning &&
          showsFailure(displayTask) ? (
          <FailedTaskNote task={displayTask} />
        ) : items.length === 0 && outbox.length === 0 ? (
          <div className="subagent-chat-empty">
            {isRunning
              ? "Waiting for subagent messages..."
              : "No conversation recorded for this subagent."}
          </div>
        ) : (
          <AgentHistoryChat
            items={items}
            listRef={listRef}
            contentRef={contentRef}
            outbox={outbox}
            onOpen={onOpenEntry ?? noopOpenEntry}
            imageUrl={imageUrl}
            sentImageUrl={sentImageUrl}
            speechActive={false}
          />
        )}
      </div>

      {directPending ? null : canMessage ? (
        <div className="subagent-chat-composer">
          {sendError ? (
            <div className="subagent-chat-send-error" role="alert">
              {sendError}
            </div>
          ) : null}
          {queuedCount > 0 || directState?.error ? (
            <div className="subagent-chat-composer-status">
              {queuedCount > 0 ? (
                <span className="subagent-chat-queued" role="status">
                  {queuedCount} queued
                </span>
              ) : null}
              {directState?.error ? (
                <span className="subagent-chat-state-error">
                  {directState.error}
                </span>
              ) : null}
            </div>
          ) : null}
          <div className="subagent-chat-composer-row">
            <textarea
              ref={textareaRef}
              rows={1}
              value={draft}
              placeholder={`Message ${displayTask.title}...`}
              aria-label={`Message ${displayTask.title}`}
              onChange={(event) => {
                setDraft(event.target.value);
                if (sendError) setSendError("");
              }}
              onKeyDown={onKeyDown}
            />
            {isRunning ? (
              <button
                type="button"
                className="secondary-btn subagent-chat-stop"
                aria-label="Stop subagent"
                title="Stop subagent"
                disabled={stopping}
                onClick={() => void handleStop()}
              >
                <Square size={12} aria-hidden="true" />
                <span>{stopping ? "Stopping..." : "Stop"}</span>
              </button>
            ) : null}
            <button
              type="button"
              className="primary-btn subagent-chat-send"
              aria-label="Send message"
              title="Send (Enter)"
              disabled={!draft.trim() || sending}
              onClick={() => void handleSend()}
            >
              <Send size={13} aria-hidden="true" />
              <span>Send</span>
            </button>
          </div>
        </div>
      ) : (
        <p className="subagent-chat-readonly" role="note">
          {directRefusal
            ? `Read-only subagent view: ${directRefusal}`
            : "Read-only subagent view (this agent's subagents cannot take direct messages)"}
        </p>
      )}
    </section>
  );
}

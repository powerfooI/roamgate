import {
  AlertCircle,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  CircleSlash,
  Columns2,
  GitFork,
  X,
} from "lucide-react";
import {
  type ReactNode,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { type AgentTask, taskElapsed, taskStatusLabel } from "../agentTasks";
import { MobileSheetHandle } from "./MobileSheetHandle";
import "./SubagentTree.css";

/** How long finished subagents stay listed beside their parent chat (24h). */
export const SUBAGENT_LIST_TTL_MS = 24 * 60 * 60 * 1000;

/** Segments shown on a wide screen before the rest fold behind "+N". */
export const SUBAGENT_SEGMENT_LIMIT = 4;

/** Finished subagents the phone sheet shows before "Show finished". */
export const SUBAGENT_SHEET_FINISHED_SHOWN = 3;

/** How long the swipe position dots stay after a swipe. */
export const SUBAGENT_SWIPE_DOTS_MS = 1000;

/** Subagent tasks: listed beside the parent chat, each with its virtual chat view. */
export function isSubagentTask(task: Pick<AgentTask, "kind">): boolean {
  return task.kind === "agent" || task.kind === "teammate";
}

function isWithinListWindow(task: AgentTask, now: number): boolean {
  if (task.status === "running") return true;
  if (!task.endedAt) return true;
  const ended = Date.parse(task.endedAt);
  if (!Number.isFinite(ended)) return true;
  return now - ended <= SUBAGENT_LIST_TTL_MS;
}

/** A subagent's short name: its teammate name, else what it was started for. */
export function subagentName(task: AgentTask): string {
  return task.name || task.title;
}

/** The line under its name: what it was started for, or its type. */
function subagentTaskLine(task: AgentTask): string {
  const line = task.name && task.title !== task.name ? task.title : task.detail;
  return (line ?? "").split("\n")[0]?.trim() ?? "";
}

export type SubagentList = {
  /** Running ones first, then the finished ones (dismissed and old ones left out). */
  items: AgentTask[];
  now: number;
  dismiss: (taskId: string) => void;
};

/**
 * The parent chat's subagents, in the order every layout shows them and
 * swiping walks them: running, then finished within the last day; a
 * dismissed one stays out until the pane changes.
 */
export function useSubagentList(
  tasks: readonly AgentTask[],
  activeId: string | null,
  scopeKey: string,
): SubagentList {
  const [dismissedByScope, setDismissedByScope] = useState<{
    scope: string;
    ids: ReadonlySet<string>;
  }>(() => ({ scope: scopeKey, ids: new Set() }));
  const dismissed =
    dismissedByScope.scope === scopeKey
      ? dismissedByScope.ids
      : EMPTY_DISMISSED;

  const hasRunning = useMemo(
    () =>
      tasks.some((task) => isSubagentTask(task) && task.status === "running"),
    [tasks],
  );
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!hasRunning) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [hasRunning]);

  const items = useMemo(() => {
    const running: AgentTask[] = [];
    const finished: AgentTask[] = [];
    for (const task of tasks) {
      if (!isSubagentTask(task)) continue;
      if (task.status === "running") {
        running.push(task);
        continue;
      }
      if (dismissed.has(task.id) && task.id !== activeId) continue;
      if (task.id !== activeId && !isWithinListWindow(task, now)) continue;
      finished.push(task);
    }
    return [...running, ...finished];
  }, [tasks, dismissed, activeId, now]);

  const dismiss = useCallback(
    (taskId: string) => {
      setDismissedByScope((current) => {
        const base =
          current.scope === scopeKey ? current.ids : new Set<string>();
        const next = new Set(base);
        next.add(taskId);
        return { scope: scopeKey, ids: next };
      });
    },
    [scopeKey],
  );

  return { items, now, dismiss };
}

function StatusMark({ status }: { status: AgentTask["status"] }) {
  if (status === "running") {
    return <span className="subagent-tree-spinner" aria-hidden="true" />;
  }
  if (status === "completed") {
    return (
      <Check
        size={12}
        className="subagent-tree-icon is-completed"
        aria-hidden="true"
      />
    );
  }
  if (status === "failed") {
    return (
      <AlertCircle
        size={12}
        className="subagent-tree-icon is-failed"
        aria-hidden="true"
      />
    );
  }
  return (
    <CircleSlash
      size={12}
      className="subagent-tree-icon is-muted"
      aria-hidden="true"
    />
  );
}

/** Spinner and time while running, a check and total time when done, ! when failed. */
function SubagentStatus({
  task,
  now,
  verbose = false,
}: {
  task: AgentTask;
  now: number;
  verbose?: boolean;
}) {
  const elapsed = taskElapsed(task, now);
  const label = taskStatusLabel(task);
  const showTime =
    !!elapsed && (task.status === "running" || task.status === "completed");
  return (
    <span className={`subagent-tree-status is-${task.status}`}>
      <StatusMark status={task.status} />
      {verbose || !showTime ? (
        <span className="subagent-tree-status-label">
          {verbose || task.status === "failed" ? label : ""}
        </span>
      ) : null}
      {showTime ? <span className="subagent-tree-time">{elapsed}</span> : null}
    </span>
  );
}

function ForkGlyph() {
  return (
    <GitFork size={12} className="subagent-tree-fork" aria-hidden="true" />
  );
}

function ParentDot() {
  return <span className="subagent-tree-parent-dot" aria-hidden="true" />;
}

export type SubagentSegmentsProps = {
  list: SubagentList;
  activeId: string | null;
  onSelect: (taskId: string | null) => void;
  /** The parent session's name, shown first. */
  parentLabel: string;
  /** Desktop split-beside-parent state and toggle (at the end of the bar). */
  split?: boolean;
  onToggleSplit?: () => void;
  /** Resets the "+N" expansion when switching panes. */
  scopeKey?: string;
};

/**
 * Wide screens: the parent on its own, then its subagents grouped in one
 * segmented control joined to it by a branch line, flush on top of the chat.
 */
export function SubagentSegments({
  list,
  activeId,
  onSelect,
  parentLabel,
  split = false,
  onToggleSplit,
  scopeKey = "",
}: SubagentSegmentsProps) {
  const [expanded, setExpanded] = useState(false);
  useEffect(() => {
    setExpanded(false);
  }, [scopeKey]);
  const { items, now, dismiss } = list;
  const groupRef = useRef<HTMLDivElement>(null);
  // The active segment stays in sight when the group scrolls sideways.
  useEffect(() => {
    groupRef.current
      ?.querySelector<HTMLElement>(".subagent-tree-segment.is-active")
      ?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
  }, [activeId]);
  if (items.length === 0) return null;

  const canCollapse = items.length > SUBAGENT_SEGMENT_LIMIT;
  let shown = items;
  if (canCollapse && !expanded) {
    shown = items.slice(0, SUBAGENT_SEGMENT_LIMIT);
    const active = activeId ? items.find((task) => task.id === activeId) : null;
    if (active && !shown.includes(active))
      shown = [...shown.slice(0, SUBAGENT_SEGMENT_LIMIT - 1), active];
  }
  const hiddenCount = items.length - shown.length;

  return (
    <div className="subagent-tree" role="tablist" aria-label="Subagents">
      <button
        type="button"
        role="tab"
        className={`subagent-tree-parent${activeId === null ? " is-active" : ""}`}
        aria-selected={activeId === null}
        title={`Main chat: ${parentLabel}`}
        onClick={() => onSelect(null)}
      >
        <ParentDot />
        <span className="subagent-tree-name">{parentLabel}</span>
      </button>
      <span className="subagent-tree-branch" aria-hidden="true" />
      <div ref={groupRef} className="subagent-tree-segments">
        {shown.map((task) => {
          const active = task.id === activeId;
          const name = subagentName(task);
          const done = task.status !== "running";
          return (
            <div
              key={task.id}
              className={`subagent-tree-segment is-${task.status}${active ? " is-active" : ""}${done ? " is-done" : ""}`}
              data-subagent-id={task.id}
            >
              <button
                type="button"
                role="tab"
                className="subagent-tree-segment-main"
                aria-selected={active}
                title={[
                  name,
                  subagentTaskLine(task),
                  taskStatusLabel(task),
                  taskElapsed(task, now),
                ]
                  .filter(Boolean)
                  .join(" - ")}
                onClick={() => onSelect(task.id)}
              >
                <ForkGlyph />
                <span className="subagent-tree-name">{name}</span>
                <SubagentStatus task={task} now={now} />
              </button>
              {done ? (
                <button
                  type="button"
                  className="subagent-tree-close"
                  aria-label={`Close ${name}`}
                  title={`Close ${name}`}
                  onClick={(event) => {
                    event.stopPropagation();
                    dismiss(task.id);
                    if (active) onSelect(null);
                  }}
                >
                  <X size={11} aria-hidden="true" />
                </button>
              ) : null}
            </div>
          );
        })}
        {canCollapse ? (
          <button
            type="button"
            className="subagent-tree-more"
            aria-expanded={expanded}
            onClick={() => setExpanded((current) => !current)}
          >
            {expanded ? "Less" : `+${hiddenCount}`}
          </button>
        ) : null}
      </div>
      {activeId !== null && onToggleSplit ? (
        <button
          type="button"
          className={`agent-history-icon subagent-tree-split${split ? " is-active" : ""}`}
          aria-label="Split beside parent"
          aria-pressed={split}
          title={split ? "Focus subagent view" : "Split beside parent"}
          onClick={onToggleSplit}
        >
          <Columns2 size={14} aria-hidden="true" />
        </button>
      ) : null}
    </div>
  );
}

/**
 * Phone header: `◉ gym ─┬─ ⑂ 2 ▾` in the parent, `‹ gym / ⑂ tricks ▾ ◌ 1m 34s`
 * in a subagent. The fork part opens the sheet; "‹ gym" goes back.
 */
export function SubagentHeaderSwitcher({
  list,
  activeId,
  parentLabel,
  onSelect,
  onOpenSheet,
}: {
  list: SubagentList;
  activeId: string | null;
  parentLabel: string;
  onSelect: (taskId: string | null) => void;
  onOpenSheet: () => void;
}) {
  const { items, now } = list;
  const active = activeId
    ? (items.find((task) => task.id === activeId) ?? null)
    : null;
  if (active) {
    const name = subagentName(active);
    return (
      <span className="subagent-switcher is-child">
        <button
          type="button"
          className="subagent-switcher-back"
          aria-label={`Back to ${parentLabel}`}
          title={`Back to ${parentLabel}`}
          onClick={() => onSelect(null)}
        >
          <ChevronLeft size={14} aria-hidden="true" />
          <span className="subagent-tree-name">{parentLabel}</span>
        </button>
        <span className="subagent-switcher-sep" aria-hidden="true">
          /
        </span>
        <button
          type="button"
          className="subagent-switcher-open"
          aria-haspopup="dialog"
          aria-label={`Subagent ${name}: switch`}
          onClick={onOpenSheet}
        >
          <ForkGlyph />
          <span className="subagent-tree-name">{name}</span>
          <ChevronDown size={11} aria-hidden="true" />
        </button>
        <SubagentStatus task={active} now={now} />
      </span>
    );
  }
  const running = items.filter((task) => task.status === "running").length;
  const count =
    running > 0 && running < items.length
      ? `${running}/${items.length}`
      : `${items.length}`;
  return (
    <button
      type="button"
      className={`subagent-switcher is-parent${running ? " is-running" : ""}`}
      aria-haspopup="dialog"
      aria-label={`${parentLabel}: ${running} of ${items.length} subagents running, switch`}
      title={parentLabel}
      onClick={onOpenSheet}
    >
      <ParentDot />
      <span className="subagent-tree-name subagent-switcher-title">
        {parentLabel}
      </span>
      <span className="subagent-tree-branch is-compact" aria-hidden="true" />
      <span className="subagent-switcher-count">
        <ForkGlyph />
        {count}
      </span>
      <ChevronDown size={11} aria-hidden="true" />
    </button>
  );
}

type TreeNode = { task: AgentTask; children: TreeNode[] };

/** Nests a subagent's own subagents under it; the others hang off the parent. */
export function subagentForest(items: readonly AgentTask[]): TreeNode[] {
  const byAgent = new Map<string, TreeNode>();
  const nodes = items.map((task) => ({ task, children: [] as TreeNode[] }));
  for (const node of nodes)
    if (node.task.agentId) byAgent.set(node.task.agentId, node);
  const roots: TreeNode[] = [];
  for (const node of nodes) {
    const parent = node.task.parentAgentId
      ? byAgent.get(node.task.parentAgentId)
      : undefined;
    if (parent && parent !== node) parent.children.push(node);
    else roots.push(node);
  }
  return roots;
}

/**
 * Phone: the bottom sheet drawing the parent and its subagents as a tree.
 * A tap switches the chat and closes it; older finished ones fold under
 * "Show finished".
 */
export function SubagentSheet({
  list,
  activeId,
  parentLabel,
  onSelect,
  onClose,
}: {
  list: SubagentList;
  activeId: string | null;
  parentLabel: string;
  onSelect: (taskId: string | null) => void;
  onClose: () => void;
}) {
  const { items, now } = list;
  const [showAll, setShowAll] = useState(false);
  const sheetRef = useRef<HTMLDivElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    const previous = document.activeElement;
    sheetRef.current?.focus({ preventScroll: true });
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      onCloseRef.current();
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      if (previous instanceof HTMLElement && previous.isConnected)
        previous.focus({ preventScroll: true });
    };
  }, []);

  const roots = subagentForest(items);
  // The running ones, the failed ones, the active one and the last few
  // finished ones stay; older finished ones fold.
  const shownRoots: TreeNode[] = [];
  const foldedRoots: TreeNode[] = [];
  let finishedShown = 0;
  for (const node of roots) {
    const { task } = node;
    const keep =
      task.status === "running" ||
      task.status === "failed" ||
      task.id === activeId ||
      finishedShown < SUBAGENT_SHEET_FINISHED_SHOWN;
    if (keep) {
      if (task.status !== "running" && task.status !== "failed")
        finishedShown += 1;
      shownRoots.push(node);
    } else foldedRoots.push(node);
  }
  const rootsToDraw = showAll ? roots : shownRoots;

  const choose = (taskId: string | null) => {
    onSelect(taskId);
    onClose();
  };

  const renderNodes = (nodes: TreeNode[]): ReactNode => (
    <ul className="subagent-sheet-branch">
      {nodes.map((node) => {
        const { task } = node;
        const active = task.id === activeId;
        const line = subagentTaskLine(task);
        return (
          <li key={task.id} className="subagent-sheet-node">
            <button
              type="button"
              className={`subagent-sheet-row is-${task.status}${active ? " is-active" : ""}`}
              data-subagent-id={task.id}
              aria-current={active ? "true" : undefined}
              onClick={() => choose(task.id)}
            >
              <span className="subagent-sheet-row-head">
                <ForkGlyph />
                <span className="subagent-tree-name">{subagentName(task)}</span>
                <SubagentStatus task={task} now={now} verbose />
              </span>
              {line ? (
                <span className="subagent-sheet-row-line">{line}</span>
              ) : null}
            </button>
            {node.children.length ? renderNodes(node.children) : null}
          </li>
        );
      })}
    </ul>
  );

  return createPortal(
    <div
      className="subagent-sheet-backdrop"
      role="presentation"
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        ref={sheetRef}
        className="subagent-sheet"
        role="dialog"
        aria-modal="true"
        aria-label="Subagents"
        tabIndex={-1}
      >
        <MobileSheetHandle label="Close subagents" onClose={onClose} />
        <div className="subagent-sheet-content">
          <button
            type="button"
            className={`subagent-sheet-row is-parent${activeId === null ? " is-active" : ""}`}
            aria-current={activeId === null ? "true" : undefined}
            onClick={() => choose(null)}
          >
            <span className="subagent-sheet-row-head">
              <ParentDot />
              <span className="subagent-tree-name">{parentLabel}</span>
              {activeId === null ? (
                <span className="subagent-sheet-here">
                  <Check size={12} aria-hidden="true" /> here
                </span>
              ) : null}
            </span>
            <span className="subagent-sheet-row-line">Main chat</span>
          </button>
          {rootsToDraw.length ? renderNodes(rootsToDraw) : null}
          {foldedRoots.length ? (
            <button
              type="button"
              className="subagent-sheet-fold"
              aria-expanded={showAll}
              onClick={() => setShowAll((current) => !current)}
            >
              {showAll ? (
                <>
                  Hide older finished
                  <ChevronDown size={12} aria-hidden="true" />
                </>
              ) : (
                <>
                  Show finished ({foldedRoots.length})
                  <ChevronRight size={12} aria-hidden="true" />
                </>
              )}
            </button>
          ) : null}
        </div>
      </div>
    </div>,
    document.body,
  );
}

const SWIPE_MIN_PX = 60;
const SWIPE_MAX_MS = 800;

function startsOutsideSwipe(target: EventTarget | null, root: Element) {
  if (!(target instanceof Element)) return true;
  if (
    target.closest(
      "input, textarea, select, [contenteditable]:not([contenteditable='false']), [role='slider'], .agent-history-composer, .subagent-chat-composer",
    )
  )
    return true;
  // Something that scrolls sideways keeps its own swipe.
  for (
    let node: Element | null = target;
    node && node !== root;
    node = node.parentElement
  ) {
    if (
      node.scrollWidth > node.clientWidth + 1 &&
      /(auto|scroll)/.test(getComputedStyle(node).overflowX)
    )
      return true;
  }
  return false;
}

/**
 * Phone: swiping left or right on the chat moves to the next or previous of
 * the parent, then its subagents in list order; dots show the position for
 * a moment after each swipe.
 */
export function SubagentSwipeArea({
  enabled,
  order,
  activeId,
  onSelect,
  children,
}: {
  enabled: boolean;
  /** The parent (null), then its subagents' ids. */
  order: readonly (string | null)[];
  activeId: string | null;
  onSelect: (taskId: string | null) => void;
  children: ReactNode;
}) {
  const rootRef = useRef<HTMLDivElement>(null);
  const start = useRef<{ x: number; y: number; at: number } | null>(null);
  const [dotsUntil, setDotsUntil] = useState(0);
  const state = useRef({ enabled, order, activeId, onSelect });
  state.current = { enabled, order, activeId, onSelect };

  useEffect(() => {
    if (!dotsUntil) return;
    const timer = window.setTimeout(
      () => setDotsUntil(0),
      Math.max(0, dotsUntil - Date.now()),
    );
    return () => window.clearTimeout(timer);
  }, [dotsUntil]);

  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    const begin = (target: EventTarget | null, x: number, y: number) => {
      start.current = null;
      const current = state.current;
      if (!current.enabled || current.order.length < 2) return;
      if (startsOutsideSwipe(target, root)) return;
      start.current = { x, y, at: Date.now() };
    };
    const finish = (x: number, y: number) => {
      const from = start.current;
      start.current = null;
      if (!from) return;
      const dx = x - from.x;
      const dy = y - from.y;
      if (
        Math.abs(dx) < SWIPE_MIN_PX ||
        Math.abs(dx) < 2 * Math.abs(dy) ||
        Date.now() - from.at > SWIPE_MAX_MS ||
        window.getSelection()?.isCollapsed === false
      )
        return;
      const { order, activeId, onSelect } = state.current;
      const index = Math.max(0, order.indexOf(activeId));
      const next = index + (dx < 0 ? 1 : -1);
      if (next < 0 || next >= order.length) return;
      onSelect(order[next] ?? null);
      setDotsUntil(Date.now() + SUBAGENT_SWIPE_DOTS_MS);
    };
    // A touch device sends both touch and pointer events; the first end wins.
    const touchStart = (event: TouchEvent) => {
      if (event.touches.length !== 1) {
        start.current = null;
        return;
      }
      const touch = event.touches[0];
      begin(event.target, touch.clientX, touch.clientY);
    };
    const touchEnd = (event: TouchEvent) => {
      const touch = event.changedTouches[0];
      if (touch) finish(touch.clientX, touch.clientY);
    };
    const pointerDown = (event: PointerEvent) => {
      if (!event.isPrimary || event.button !== 0) return;
      if (event.pointerType === "touch" && start.current) return;
      begin(event.target, event.clientX, event.clientY);
    };
    const pointerUp = (event: PointerEvent) => {
      if (!event.isPrimary) return;
      finish(event.clientX, event.clientY);
    };
    root.addEventListener("touchstart", touchStart, { passive: true });
    root.addEventListener("touchend", touchEnd);
    root.addEventListener("pointerdown", pointerDown);
    root.addEventListener("pointerup", pointerUp);
    return () => {
      root.removeEventListener("touchstart", touchStart);
      root.removeEventListener("touchend", touchEnd);
      root.removeEventListener("pointerdown", pointerDown);
      root.removeEventListener("pointerup", pointerUp);
    };
  }, []);

  const position = Math.max(0, order.indexOf(activeId));
  return (
    <div ref={rootRef} className="subagent-swipe">
      {children}
      {enabled && dotsUntil && order.length > 1 ? (
        <div
          className="subagent-swipe-dots"
          role="status"
          aria-label={`${position + 1} of ${order.length}`}
        >
          {order.map((id, index) => (
            <span
              key={id ?? "\u0000parent"}
              className={index === position ? "is-current" : undefined}
            />
          ))}
        </div>
      ) : null}
    </div>
  );
}

const EMPTY_DISMISSED: ReadonlySet<string> = new Set();

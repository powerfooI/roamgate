import {
  AlertCircle,
  Bot,
  Check,
  CircleSlash,
  Columns2,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { type AgentTask, taskElapsed, taskStatusLabel } from "../agentTasks";
import "./SubagentStrip.css";

/** How long finished subagents stay visible in the parent chat strip (24h). */
export const SUBAGENT_STRIP_TTL_MS = 24 * 60 * 60 * 1000;

/** Chips shown before collapsing the rest behind an expand toggle. */
export const SUBAGENT_STRIP_COLLAPSE_LIMIT = 4;

/** Subagent tasks rendered in the strip and virtual subagent chat view. */
export function isSubagentTask(task: Pick<AgentTask, "kind">): boolean {
  return task.kind === "agent" || task.kind === "teammate";
}

function isWithinStripWindow(task: AgentTask, now: number): boolean {
  if (task.status === "running") return true;
  if (!task.endedAt) return true;
  const ended = Date.parse(task.endedAt);
  if (!Number.isFinite(ended)) return true;
  return now - ended <= SUBAGENT_STRIP_TTL_MS;
}

function chipLabel(task: AgentTask): string {
  return task.name && !task.title.includes(task.name)
    ? `${task.name}: ${task.title}`
    : task.title;
}

function StatusMark({ status }: { status: AgentTask["status"] }) {
  if (status === "running") {
    return (
      <span className="subagent-strip-dot is-running" aria-hidden="true" />
    );
  }
  if (status === "completed") {
    return (
      <Check
        size={12}
        className="subagent-strip-icon is-completed"
        aria-hidden="true"
      />
    );
  }
  if (status === "failed") {
    return (
      <AlertCircle
        size={12}
        className="subagent-strip-icon is-failed"
        aria-hidden="true"
      />
    );
  }
  return (
    <CircleSlash
      size={12}
      className="subagent-strip-icon is-muted"
      aria-hidden="true"
    />
  );
}

export type SubagentStripProps = {
  tasks: readonly AgentTask[];
  activeId: string | null;
  onSelect: (taskId: string | null) => void;
  /** Label for the parent session chip (shown first so the strip acts as a single tab bar). */
  parentLabel?: string;
  /** Desktop split-beside-parent state and toggle (rendered at the end of the strip). */
  split?: boolean;
  mobile?: boolean;
  onToggleSplit?: () => void;
  /** Resets dismissed chips and expand state when switching panes. */
  scopeKey?: string;
  onDismiss?: (taskId: string) => void;
};

/**
 * Compact strip at the top of a parent chat showing running and recent (24h)
 * subagent tasks as clickable chips that open lightweight virtual subagent
 * chat views.
 */
export function SubagentStrip({
  tasks,
  activeId,
  onSelect,
  parentLabel,
  split = false,
  mobile = false,
  onToggleSplit,
  scopeKey = "",
  onDismiss,
}: SubagentStripProps) {
  const [dismissedByScope, setDismissedByScope] = useState<{
    scope: string;
    ids: ReadonlySet<string>;
  }>(() => ({ scope: scopeKey, ids: new Set() }));
  const [expanded, setExpanded] = useState(false);

  const dismissed =
    dismissedByScope.scope === scopeKey
      ? dismissedByScope.ids
      : EMPTY_DISMISSED;

  useEffect(() => {
    setExpanded(false);
  }, [scopeKey]);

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

  const visible = useMemo(() => {
    const running: AgentTask[] = [];
    const finished: AgentTask[] = [];
    for (const task of tasks) {
      if (!isSubagentTask(task)) continue;
      if (task.status === "running") {
        running.push(task);
        continue;
      }
      if (dismissed.has(task.id)) continue;
      if (task.id !== activeId && !isWithinStripWindow(task, now)) continue;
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
      onDismiss?.(taskId);
      if (taskId === activeId) onSelect(null);
    },
    [scopeKey, onDismiss, activeId, onSelect],
  );

  if (visible.length === 0) return null;

  const canCollapse = visible.length > SUBAGENT_STRIP_COLLAPSE_LIMIT;
  let shown = visible;
  if (canCollapse && !expanded) {
    const head = visible.slice(0, SUBAGENT_STRIP_COLLAPSE_LIMIT);
    if (activeId && !head.some((task) => task.id === activeId)) {
      const activeTask = visible.find((task) => task.id === activeId);
      if (activeTask) {
        shown = [
          ...head.slice(0, SUBAGENT_STRIP_COLLAPSE_LIMIT - 1),
          activeTask,
        ];
      } else {
        shown = head;
      }
    } else {
      shown = head;
    }
  }
  const hiddenCount = visible.length - shown.length;

  return (
    <div className="subagent-strip" role="region" aria-label="Subagents">
      {!parentLabel ? (
        <span className="subagent-strip-label" aria-hidden="true">
          <Bot size={12} />
          <span>Subagents</span>
        </span>
      ) : null}
      <div className="subagent-strip-chips">
        {parentLabel ? (
          <div
            className={`subagent-strip-chip is-parent${activeId === null ? " is-active" : ""}`}
          >
            <button
              type="button"
              className="subagent-strip-chip-main"
              aria-pressed={activeId === null}
              title={`Main chat: ${parentLabel}`}
              onClick={() => onSelect(null)}
            >
              <span className="subagent-strip-chip-title">{parentLabel}</span>
            </button>
          </div>
        ) : null}
        {shown.map((task) => {
          const active = task.id === activeId;
          const label = chipLabel(task);
          const elapsed = taskElapsed(task, now);
          const statusText = taskStatusLabel(task);
          return (
            <div
              key={task.id}
              className={`subagent-strip-chip is-${task.status}${active ? " is-active" : ""}`}
              data-subagent-id={task.id}
            >
              <button
                type="button"
                className="subagent-strip-chip-main"
                aria-pressed={active}
                title={[label, statusText, task.detail, elapsed]
                  .filter(Boolean)
                  .join(" - ")}
                onClick={() => onSelect(active ? null : task.id)}
              >
                <StatusMark status={task.status} />
                <span className="subagent-strip-chip-title">{label}</span>
                {elapsed ? (
                  <span className="subagent-strip-chip-time">{elapsed}</span>
                ) : null}
              </button>
              {task.status !== "running" ? (
                <button
                  type="button"
                  className="subagent-strip-chip-dismiss"
                  aria-label={`Dismiss ${task.title}`}
                  title={`Dismiss ${task.title}`}
                  onClick={(event) => {
                    event.stopPropagation();
                    dismiss(task.id);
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
            className="subagent-strip-toggle"
            aria-expanded={expanded}
            onClick={() => setExpanded((current) => !current)}
          >
            {expanded ? "Show less" : `+${hiddenCount} more`}
          </button>
        ) : null}
      </div>
      {!mobile && activeId !== null && onToggleSplit ? (
        <button
          type="button"
          className={`agent-history-icon subagent-strip-split${split ? " is-active" : ""}`}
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

const EMPTY_DISMISSED: ReadonlySet<string> = new Set();

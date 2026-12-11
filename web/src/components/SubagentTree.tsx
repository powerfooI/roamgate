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
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { type AgentTask, taskElapsed, taskStatusLabel } from "../agentTasks";
import { appKeyInMessageBox } from "../messageBoxKeys";
import type { ShortcutId } from "../shortcutBindings";
import {
  shortcutLabel,
  shortcutMatches,
  shortcutTitle,
} from "../shortcutPreferences";
import { useFlash, useHorizontalSwipe } from "../useHorizontalSwipe";
import { MobileSheetHandle } from "./MobileSheetHandle";
import "./SubagentTree.css";

/** How long finished subagents stay listed beside their parent chat (24h). */
export const SUBAGENT_LIST_TTL_MS = 24 * 60 * 60 * 1000;

/** Finished subagents the tree shows before "Show finished". */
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

/**
 * The subagent a reference names: its task's id, or the agent id its spawn
 * gave (a Work item's owner task), whole or its first characters.
 */
export function findSubagentTask(
  tasks: readonly AgentTask[],
  ref: string,
): AgentTask | null {
  if (!ref) return null;
  const subagents = tasks.filter(isSubagentTask);
  const exact = subagents.find(
    (task) => task.id === ref || task.agentId === ref,
  );
  if (exact) return exact;
  if (ref.length < 6) return null;
  const prefixed = subagents.filter((task) => task.agentId?.startsWith(ref));
  return prefixed.length === 1 ? (prefixed[0] ?? null) : null;
}

/** A subagent's short name: its teammate name, else what it was started for. */
export function subagentName(task: AgentTask): string {
  return task.name || task.title;
}

/** The line under its name: what it was started for, or its type. */
export function subagentTaskLine(task: AgentTask): string {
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
export function SubagentStatus({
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

export function ForkGlyph() {
  return (
    <GitFork size={12} className="subagent-tree-fork" aria-hidden="true" />
  );
}

function ParentDot() {
  return <span className="subagent-tree-parent-dot" aria-hidden="true" />;
}

/** The fork count: `running/total` while some run, else the total. */
function subagentCount(items: readonly AgentTask[]): {
  running: number;
  label: string;
} {
  const running = items.filter((task) => task.status === "running").length;
  const label =
    running > 0 && running < items.length
      ? `${running}/${items.length}`
      : `${items.length}`;
  return { running, label };
}

/**
 * The chat header's subagents switcher. In the parent: `◉ gym ─┬─ ⑂ 2 ▾`
 * on a phone, `⑂ 1/7 ▾` beside the session's own name on a wide screen;
 * in a subagent: `‹ gym / ⑂ tricks ▾ ◌ 1m 34s`. The fork part opens the
 * tree (the phone's sheet, the desktop's popover); "‹ gym" goes back.
 */
export function SubagentHeaderSwitcher({
  list,
  activeId,
  parentLabel,
  onSelect,
  onOpenSheet,
  withParentName = true,
  expanded,
  split,
  onToggleSplit,
}: {
  list: SubagentList;
  activeId: string | null;
  parentLabel: string;
  onSelect: (taskId: string | null) => void;
  /** Opens the tree; the button it hangs under. */
  onOpenSheet: (anchor: HTMLElement) => void;
  /** In the parent, the session's name is part of it (the phone's header). */
  withParentName?: boolean;
  /** Whether the tree it opens is shown. */
  expanded?: boolean;
  /** Inside a subagent on a wide screen: the split beside the parent. */
  split?: boolean;
  onToggleSplit?: () => void;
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
          title={shortcutTitle(`Back to ${parentLabel}`, "subagent.parent")}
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
          aria-expanded={expanded}
          aria-label={`Subagent ${name}: switch`}
          title={shortcutTitle(`${name}: all the subagents`, "subagent.tree")}
          onClick={(event) => onOpenSheet(event.currentTarget)}
        >
          <ForkGlyph />
          <span className="subagent-tree-name">{name}</span>
          <ChevronDown size={11} aria-hidden="true" />
        </button>
        <SubagentStatus task={active} now={now} />
        {onToggleSplit ? (
          <button
            type="button"
            className={`agent-history-icon subagent-switcher-split${split ? " is-active" : ""}`}
            aria-label="Split beside parent"
            aria-pressed={!!split}
            title={split ? "Focus subagent view" : "Split beside parent"}
            onClick={onToggleSplit}
          >
            <Columns2 size={14} aria-hidden="true" />
          </button>
        ) : null}
      </span>
    );
  }
  const { running, label } = subagentCount(items);
  return (
    <button
      type="button"
      className={`subagent-switcher is-parent${running ? " is-running" : ""}${withParentName ? "" : " is-count"}`}
      aria-haspopup="dialog"
      aria-expanded={expanded}
      aria-label={`${parentLabel}: ${running} of ${items.length} subagents running, switch`}
      title={shortcutTitle(
        withParentName
          ? parentLabel
          : `Subagents: ${running} of ${items.length} running`,
        "subagent.tree",
      )}
      onClick={(event) => onOpenSheet(event.currentTarget)}
    >
      {withParentName ? (
        <>
          <ParentDot />
          <span className="subagent-tree-name subagent-switcher-title">
            {parentLabel}
          </span>
          <span
            className="subagent-tree-branch is-compact"
            aria-hidden="true"
          />
        </>
      ) : null}
      <span className="subagent-switcher-count">
        <ForkGlyph />
        {label}
      </span>
      <ChevronDown size={11} aria-hidden="true" />
    </button>
  );
}

/** How narrow a tab's name gets before fewer tabs show, in pixels. */
export const SUBAGENT_TAB_NAME_MIN = 110;

/** Inline tabs show once at least this many subagents fit, else the count. */
export const SUBAGENT_INLINE_MIN = 2;

/** The subagents shown inline when `fit` fit: the first ones, the active one kept. */
function inlineShown(
  items: readonly AgentTask[],
  fit: number,
  activeId: string | null,
): AgentTask[] {
  const shown = items.slice(0, fit);
  const active = activeId ? items.find((task) => task.id === activeId) : null;
  if (active && fit > 0 && !shown.includes(active))
    return [...shown.slice(0, fit - 1), active];
  return shown;
}

/** An element's laid out width, 0 when it is not drawn. */
function widthOf(element: Element | null | undefined): number {
  return element instanceof HTMLElement ? element.offsetWidth : 0;
}

/**
 * How many subagents fit inline in what the header leaves free: the parent's
 * tab, the branch, the shown segments and "+N" when some are left out (and
 * the split toggle in a subagent). The header's items that give way
 * (`data-gives-way`) count at their narrowest. 0: fewer than
 * SUBAGENT_INLINE_MIN fit.
 */
function measureInlineFit(
  root: HTMLElement,
  probe: HTMLElement,
  items: readonly AgentTask[],
  activeId: string | null,
): number {
  const header = root.parentElement;
  if (!header || items.length === 0) return 0;
  const style = header.ownerDocument.defaultView?.getComputedStyle(header);
  const gap = Number.parseFloat(style?.columnGap ?? "") || 0;
  let free =
    header.clientWidth -
    (Number.parseFloat(style?.paddingLeft ?? "") || 0) -
    (Number.parseFloat(style?.paddingRight ?? "") || 0);
  for (const child of header.children) {
    if (child === root || !(child instanceof HTMLElement)) continue;
    const width = widthOf(child);
    if (width === 0) continue;
    // A chip's rendered width depends on how many tabs we just showed.
    // Budget only its icon width, not that feedback-dependent width.
    const reserved =
      child.dataset.givesWay !== undefined
        ? Number.parseFloat(
            header.ownerDocument.defaultView?.getComputedStyle(child)
              .minWidth ?? "",
          ) || width
        : width;
    free -= reserved + gap;
  }
  const part = (name: string) =>
    widthOf(probe.querySelector(`[data-probe="${name}"]`));
  // Each tab at its narrowest: its name cut to SUBAGENT_TAB_NAME_MIN, the
  // rest (its mark, status, ×) whole; the tabs share what is left.
  const segment = new Map<string, number>();
  for (const element of probe.querySelectorAll<HTMLElement>(
    "[data-probe-segment]",
  )) {
    const name = widthOf(element.querySelector(".subagent-tree-name"));
    segment.set(
      element.dataset.probeSegment ?? "",
      widthOf(element) - Math.max(0, name - SUBAGENT_TAB_NAME_MIN),
    );
  }
  const base =
    part("parent") +
    part("branch") +
    part("frame") +
    (activeId ? part("split") : 0) +
    gap * (activeId ? 3 : 2);
  const fits = (count: number) => {
    const shown = inlineShown(items, count, activeId);
    const used = shown.reduce(
      (sum, task) => sum + (segment.get(task.id) ?? 0),
      base + (count < items.length ? part("more") : 0),
    );
    return used <= free;
  };
  let fit = 0;
  for (let count = 1; count <= items.length; count += 1) {
    if (!fits(count)) break;
    fit = count;
  }
  return fit >= Math.min(SUBAGENT_INLINE_MIN, items.length) ? fit : 0;
}

/** A subagent as a tab: its fork mark, name, status, and × once it is done. */
function SubagentTab({
  task,
  now,
  active,
  onSelect,
  onDismiss,
  probe = false,
}: {
  task: AgentTask;
  now: number;
  active: boolean;
  onSelect?: () => void;
  onDismiss?: () => void;
  probe?: boolean;
}) {
  const name = subagentName(task);
  const done = task.status !== "running";
  return (
    <span
      className={`subagent-tree-segment is-${task.status}${active ? " is-active" : ""}${done ? " is-done" : ""}`}
      data-subagent-id={probe ? undefined : task.id}
      data-probe-segment={probe ? task.id : undefined}
    >
      <button
        type="button"
        role={probe ? undefined : "tab"}
        className="subagent-tree-segment-main"
        aria-selected={probe ? undefined : active}
        tabIndex={probe ? -1 : undefined}
        title={
          [
            name,
            subagentTaskLine(task),
            taskStatusLabel(task),
            taskElapsed(task, now),
          ]
            .filter(Boolean)
            .join(" - ") + subagentStepHint()
        }
        onClick={onSelect}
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
          tabIndex={probe ? -1 : undefined}
          onClick={(event) => {
            event.stopPropagation();
            onDismiss?.();
          }}
        >
          <X size={11} aria-hidden="true" />
        </button>
      ) : null}
    </span>
  );
}

/**
 * A wide screen's chat header, where the session's name is: with room for
 * at least two of them, the parent and its subagents as tabs inline,
 * `◉ gym ─┬─[ ⑂ tricks ◌ 1m 34s │ ⑂ salute ✓ 4m × │ +3 ▾ ]`, the rest
 * behind "+N" (the tree's popover); without, the name and `⑂ 1/7 ▾`, or
 * `‹ gym / ⑂ tricks ▾ ◌ 1m 34s` in a subagent. What fits is measured
 * from what the header's other items leave, as they and the window change.
 */
export function SubagentHeaderBar({
  list,
  activeId,
  parentLabel,
  placeholder = false,
  onSelect,
  onOpenTree,
  treeOpen,
  split,
  onToggleSplit,
}: {
  list: SubagentList;
  activeId: string | null;
  parentLabel: string;
  /** The name is the workspace's, until the session's title is read. */
  placeholder?: boolean;
  onSelect: (taskId: string | null) => void;
  /** Opens (or closes) the tree's popover under the given button. */
  onOpenTree: (anchor: HTMLElement) => void;
  treeOpen?: boolean;
  split?: boolean;
  onToggleSplit?: () => void;
}) {
  const { items, now, dismiss } = list;
  const rootRef = useRef<HTMLSpanElement>(null);
  const probeRef = useRef<HTMLSpanElement>(null);
  const [fit, setFit] = useState(0);
  const itemsRef = useRef(items);
  itemsRef.current = items;
  const activeRef = useRef(activeId);
  activeRef.current = activeId;

  const measure = useCallback(() => {
    const root = rootRef.current;
    const probe = probeRef.current;
    if (!root || !probe) return;
    setFit(measureInlineFit(root, probe, itemsRef.current, activeRef.current));
  }, []);

  // Each drawing (a name, a time, a status changed): measured again.
  useLayoutEffect(measure);

  // The window, the header and its other items changing size.
  useEffect(() => {
    const header = rootRef.current?.parentElement;
    window.addEventListener("resize", measure);
    if (!header || typeof ResizeObserver === "undefined")
      return () => window.removeEventListener("resize", measure);
    const sizes = new ResizeObserver(() => measure());
    const observeAll = () => {
      sizes.disconnect();
      sizes.observe(header);
      for (const child of header.children)
        if (
          child !== rootRef.current &&
          !(
            child instanceof HTMLElement && child.dataset.givesWay !== undefined
          )
        )
          sizes.observe(child);
    };
    observeAll();
    const children =
      typeof MutationObserver === "undefined"
        ? null
        : new MutationObserver(() => {
            observeAll();
            measure();
          });
    children?.observe(header, { childList: true });
    return () => {
      window.removeEventListener("resize", measure);
      sizes.disconnect();
      children?.disconnect();
    };
  }, [measure]);

  const shown = inlineShown(items, fit, activeId);
  const hidden = items.length - shown.length;
  const splitButton =
    activeId !== null && onToggleSplit ? (
      <button
        type="button"
        className={`agent-history-icon subagent-switcher-split subagent-tabs-split${split ? " is-active" : ""}`}
        aria-label="Split beside parent"
        aria-pressed={!!split}
        title={split ? "Focus subagent view" : "Split beside parent"}
        onClick={onToggleSplit}
      >
        <Columns2 size={14} aria-hidden="true" />
      </button>
    ) : null;

  // What each part takes, drawn out of sight, whatever is shown.
  const probe = (
    <span
      ref={probeRef}
      className="subagent-tabs-probe"
      aria-hidden="true"
      inert
    >
      <span className="subagent-tree-parent" data-probe="parent">
        <ParentDot />
        <span className="subagent-tree-name">{parentLabel}</span>
      </span>
      <span className="subagent-tree-branch" data-probe="branch" />
      <span className="subagent-tree-segments" data-probe="frame" />
      {items.map((task) => (
        <SubagentTab
          key={task.id}
          task={task}
          now={now}
          active={task.id === activeId}
          probe
        />
      ))}
      <span className="subagent-tree-more" data-probe="more">
        +{items.length}
        <ChevronDown size={11} aria-hidden="true" />
      </span>
      <span
        className="agent-history-icon subagent-tabs-split"
        data-probe="split"
      >
        <Columns2 size={14} aria-hidden="true" />
      </span>
    </span>
  );

  if (fit === 0) {
    return (
      <span ref={rootRef} className="subagent-tabs is-collapsed">
        {activeId ? (
          <SubagentHeaderSwitcher
            list={list}
            activeId={activeId}
            parentLabel={parentLabel}
            onSelect={onSelect}
            onOpenSheet={onOpenTree}
            expanded={treeOpen}
            split={split}
            onToggleSplit={onToggleSplit}
          />
        ) : (
          <>
            <span
              className={`agent-chat-title${placeholder ? " is-placeholder" : ""}`}
              title={parentLabel}
            >
              {parentLabel}
            </span>
            <SubagentHeaderSwitcher
              list={list}
              activeId={null}
              parentLabel={parentLabel}
              onSelect={onSelect}
              onOpenSheet={onOpenTree}
              expanded={treeOpen}
              withParentName={false}
            />
          </>
        )}
        {probe}
      </span>
    );
  }

  return (
    <span ref={rootRef} className="subagent-tabs">
      <span
        className="subagent-tabs-list"
        role="tablist"
        aria-label="Subagents"
      >
        <button
          type="button"
          role="tab"
          className={`subagent-tree-parent${activeId === null ? " is-active" : ""}`}
          aria-selected={activeId === null}
          title={shortcutTitle(`Main chat: ${parentLabel}`, "subagent.parent")}
          onClick={() => onSelect(null)}
        >
          <ParentDot />
          <span className="subagent-tree-name">{parentLabel}</span>
        </button>
        <span className="subagent-tree-branch" aria-hidden="true" />
        <span className="subagent-tree-segments">
          {shown.map((task) => (
            <SubagentTab
              key={task.id}
              task={task}
              now={now}
              active={task.id === activeId}
              onSelect={() => onSelect(task.id)}
              onDismiss={() => {
                dismiss(task.id);
                if (task.id === activeId) onSelect(null);
              }}
            />
          ))}
          {hidden > 0 ? (
            <button
              type="button"
              className="subagent-tree-more"
              aria-haspopup="dialog"
              aria-expanded={treeOpen}
              aria-label={`${hidden} more subagents: show them all`}
              title={shortcutTitle("All the subagents", "subagent.tree")}
              onClick={(event) => onOpenTree(event.currentTarget)}
            >
              +{hidden}
              <ChevronDown size={11} aria-hidden="true" />
            </button>
          ) : null}
        </span>
      </span>
      {splitButton}
      {probe}
    </span>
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

const TREE_ITEMS = ".subagent-sheet-row, .subagent-sheet-fold";

/**
 * The parent and its subagents drawn as a tree, as the phone's sheet and the
 * desktop's popover both show it: the parent on top, its subagents hanging
 * off it (├─ / └─) with their status, time and task, their own subagents one
 * step further, older finished ones folded under "Show finished". Up and
 * down move between the rows, Enter opens one.
 */
export function SubagentTreeList({
  list,
  activeId,
  parentLabel,
  onChoose,
  focusActive = false,
}: {
  list: SubagentList;
  activeId: string | null;
  parentLabel: string;
  onChoose: (taskId: string | null) => void;
  /** Puts the focus on the shown row once drawn (the popover). */
  focusActive?: boolean;
}) {
  const { items, now } = list;
  const [showAll, setShowAll] = useState(false);
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!focusActive) return;
    const root = listRef.current;
    (
      root?.querySelector<HTMLElement>(".subagent-sheet-row.is-active") ??
      root?.querySelector<HTMLElement>(".subagent-sheet-row")
    )?.focus({ preventScroll: true });
  }, [focusActive]);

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

  const onKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const root = listRef.current;
    if (!root) return;
    const rows = [...root.querySelectorAll<HTMLElement>(TREE_ITEMS)];
    const index = rows.indexOf(document.activeElement as HTMLElement);
    let next: number | null = null;
    if (event.key === "ArrowDown")
      next = index < 0 ? 0 : Math.min(rows.length - 1, index + 1);
    else if (event.key === "ArrowUp")
      next = index < 0 ? rows.length - 1 : Math.max(0, index - 1);
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = rows.length - 1;
    else if (event.key === "Enter" && index >= 0) {
      event.preventDefault();
      rows[index]?.click();
      return;
    }
    if (next === null) return;
    event.preventDefault();
    rows[next]?.focus({ preventScroll: false });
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
              onClick={() => onChoose(task.id)}
            >
              <span className="subagent-sheet-row-head">
                <ForkGlyph />
                <span className="subagent-tree-name" title={subagentName(task)}>
                  {subagentName(task)}
                </span>
                <SubagentStatus task={task} now={now} verbose />
              </span>
              {line ? (
                <span className="subagent-sheet-row-line" title={line}>
                  {line}
                </span>
              ) : null}
            </button>
            {node.children.length ? renderNodes(node.children) : null}
          </li>
        );
      })}
    </ul>
  );

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: arrow keys between the rows' buttons
    <div ref={listRef} className="subagent-sheet-content" onKeyDown={onKeyDown}>
      <button
        type="button"
        className={`subagent-sheet-row is-parent${activeId === null ? " is-active" : ""}`}
        aria-current={activeId === null ? "true" : undefined}
        onClick={() => onChoose(null)}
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
  );
}

/** Escape closes it; the focus goes back where it was once it closes. */
function useCloseOnEscape(onClose: () => void) {
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  // Taken while drawing: the tree's rows take the focus before this runs.
  const [previous] = useState(() => document.activeElement);
  useEffect(() => {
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
  }, [previous]);
}

type SubagentTreeProps = {
  list: SubagentList;
  activeId: string | null;
  parentLabel: string;
  onSelect: (taskId: string | null) => void;
  onClose: () => void;
};

/** Phone: the bottom sheet drawing the tree; a tap switches the chat and closes it. */
export function SubagentSheet({
  list,
  activeId,
  parentLabel,
  onSelect,
  onClose,
}: SubagentTreeProps) {
  const sheetRef = useRef<HTMLDivElement>(null);
  useCloseOnEscape(onClose);
  useEffect(() => {
    sheetRef.current?.focus({ preventScroll: true });
  }, []);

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
        <SubagentTreeList
          list={list}
          activeId={activeId}
          parentLabel={parentLabel}
          onChoose={(taskId) => {
            onSelect(taskId);
            onClose();
          }}
        />
      </div>
    </div>,
    document.body,
  );
}

const POPOVER_MARGIN = 8;

/**
 * Wide screens: the same tree in a popover under the header's switcher. A
 * click (or Enter) switches the chat and closes it; Escape or a click
 * outside closes it.
 */
export function SubagentPopover({
  list,
  activeId,
  parentLabel,
  onSelect,
  onClose,
  anchor,
}: SubagentTreeProps & { anchor: HTMLElement | null }) {
  const popoverRef = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<{
    top: number;
    left: number;
  } | null>(null);
  useCloseOnEscape(onClose);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useLayoutEffect(() => {
    const place = () => {
      const popover = popoverRef.current;
      if (!anchor || !popover) return;
      const rect = anchor.getBoundingClientRect();
      const width = popover.offsetWidth;
      const left = Math.max(
        POPOVER_MARGIN,
        Math.min(rect.left, window.innerWidth - width - POPOVER_MARGIN),
      );
      setPosition({ top: rect.bottom + 4, left });
    };
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, [anchor]);

  useEffect(() => {
    const onPointer = (event: PointerEvent) => {
      const target = event.target as Node | null;
      if (!target) return;
      if (popoverRef.current?.contains(target)) return;
      // The switcher toggles it itself.
      if (anchor?.contains(target)) return;
      onCloseRef.current();
    };
    document.addEventListener("pointerdown", onPointer, true);
    return () => document.removeEventListener("pointerdown", onPointer, true);
  }, [anchor]);

  return createPortal(
    <div
      ref={popoverRef}
      className="subagent-popover"
      role="dialog"
      aria-label="Subagents"
      // Out of sight until placed, yet focusable: its shown row takes the
      // focus as it opens.
      style={
        position
          ? { top: position.top, left: position.left }
          : { top: -10000, left: -10000 }
      }
    >
      <SubagentTreeList
        list={list}
        activeId={activeId}
        parentLabel={parentLabel}
        focusActive
        onChoose={(taskId) => {
          onSelect(taskId);
          onClose();
        }}
      />
    </div>,
    document.body,
  );
}

/** A tab's tooltip line: the keys stepping through the subagents. */
function subagentStepHint(): string {
  const previous = shortcutLabel("subagent.previous");
  const next = shortcutLabel("subagent.next");
  if (previous === "Unassigned" && next === "Unassigned") return "";
  return `\nPrevious / next: ${previous} / ${next}`;
}

/**
 * The button the tree's popover (or sheet) hangs under, in a chat's header:
 * "+N", the subagent's name, the count, else the tabs themselves.
 */
export function subagentTreeAnchor(
  root: ParentNode | null | undefined,
): HTMLElement | null {
  if (!root) return null;
  for (const selector of [
    "button.subagent-tree-more",
    "button.subagent-switcher-open",
    "button.subagent-switcher.is-parent",
    ".subagent-tabs-list",
  ]) {
    const found = root.querySelector<HTMLElement>(selector);
    if (found) return found;
  }
  return null;
}

const SUBAGENT_KEYS: readonly ShortcutId[] = [
  "subagent.previous",
  "subagent.next",
  "subagent.parent",
  "subagent.tree",
];

function typingField(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  if (target.closest(".xterm")) return false;
  if (["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName)) return true;
  return target instanceof HTMLElement && target.isContentEditable;
}

/**
 * The keyboard's way through a chat's subagents, while its pane has the
 * focus: previous and next in the swipe's order (the parent, then running,
 * then finished ones), stopping at the ends as the swipe does; back to the
 * parent; the tree's popover. They reach past the chat's message box, as
 * the app's other shortcuts do, but not past another field or a dialog.
 */
export function useSubagentKeys({
  enabled,
  order,
  activeId,
  onSelect,
  onToggleTree,
  onStep,
}: {
  enabled: boolean;
  /** The parent (null), then its subagents' ids. */
  order: readonly (string | null)[];
  activeId: string | null;
  onSelect: (taskId: string | null) => void;
  onToggleTree: () => void;
  /** After each step (even one held at an end): show where it is. */
  onStep: () => void;
}) {
  const latest = useRef({ order, activeId, onSelect, onToggleTree, onStep });
  latest.current = { order, activeId, onSelect, onToggleTree, onStep };
  const active = enabled && order.length > 1;
  useEffect(() => {
    if (!active) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing) return;
      const id = SUBAGENT_KEYS.find((each) => shortcutMatches(event, each));
      if (!id) return;
      if (
        document.querySelector(
          ".modal-backdrop, .agent-tasks-backdrop, .command-popover",
        ) ||
        (typingField(event.target) && !appKeyInMessageBox(event))
      )
        return;
      event.preventDefault();
      event.stopPropagation();
      const { order, activeId, onSelect, onToggleTree, onStep } =
        latest.current;
      if (id === "subagent.tree") {
        if (!event.repeat) onToggleTree();
        return;
      }
      const index = Math.max(0, order.indexOf(activeId));
      const next =
        id === "subagent.parent"
          ? 0
          : Math.min(
              order.length - 1,
              Math.max(0, index + (id === "subagent.next" ? 1 : -1)),
            );
      if (next !== index) onSelect(order[next] ?? null);
      onStep();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [active]);
}

/**
 * Phone: swiping left or right on the chat moves to the next or previous of
 * the parent, then its subagents in list order; dots show the position for
 * a moment after each swipe (and each step of the keyboard's, everywhere).
 */
export function SubagentSwipeArea({
  enabled,
  order,
  activeId,
  onSelect,
  steps = 0,
  children,
}: {
  enabled: boolean;
  /** The parent (null), then its subagents' ids. */
  order: readonly (string | null)[];
  activeId: string | null;
  onSelect: (taskId: string | null) => void;
  /** Counts the keyboard's steps: each shows the dots too. */
  steps?: number;
  children: ReactNode;
}) {
  const [dots, flashDots] = useFlash(SUBAGENT_SWIPE_DOTS_MS);
  const flashRef = useRef(flashDots);
  flashRef.current = flashDots;
  useEffect(() => {
    if (steps) flashRef.current();
  }, [steps]);
  const swipeRef = useHorizontalSwipe({
    enabled: enabled && order.length > 1,
    ignore: ".agent-history-composer, .subagent-chat-composer",
    onSwipe: (direction) => {
      const index = Math.max(0, order.indexOf(activeId));
      const next = index + direction;
      if (next < 0 || next >= order.length) return;
      onSelect(order[next] ?? null);
      flashDots();
    },
  });

  const position = Math.max(0, order.indexOf(activeId));
  return (
    <div ref={swipeRef} className="subagent-swipe">
      {children}
      {dots && order.length > 1 ? (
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

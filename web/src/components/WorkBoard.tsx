import {
  Bot,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Copy,
  CornerDownRight,
  FileDiff,
  FileText,
  GitBranch,
  GitCommitHorizontal,
  GitPullRequest,
  Hand,
  LayoutGrid,
  Link2,
  ListChecks,
  LoaderCircle,
  type LucideIcon,
  Maximize2,
  MessageSquare,
  MessageSquareQuote,
  Minimize2,
  PanelTop,
  Plus,
  RefreshCw,
  Rocket,
  Route,
  Rows3,
  Search,
  Waypoints,
  CloudUpload,
  ArrowUpToLine,
  X,
} from "lucide-react";
import { useInInspectorHeader } from "./inspectorHeaderSlot";
import { PanelEmptyState } from "./PanelEmptyState";
import {
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
  type RefObject,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { createPortal } from "react-dom";
import { AskCard } from "./AskCard";
import { WorkMirrorDialog } from "./WorkMirrorDialog";
import { useMirroredIssue } from "../workMirror";
import { parseAgentAddress } from "../../../shared/agentMessage";
import type { ReviewThread } from "../../../shared/review";
import {
  compareWorkOrder,
  describeWorkLink,
  filterWorkItems,
  isWorkWorkspaceTag,
  readableWorkLink,
  summarizeWorkLinks,
  WORK_STATE_TITLE,
  WORK_STATES,
  workAskOf,
  type WorkItem,
  type WorkLink,
  type WorkLinkGroupKind,
  type WorkLinkNames,
  workLinkGroupOf,
  type WorkProject,
  type WorkState,
  workDescriptionThread,
  workDoneWhen,
  workQueryWithTag,
  workTagCompletions,
  workTagLabel,
} from "../../../shared/work";
import { openAgentTask } from "../agentTasksOpen";
import {
  type OwnerSubagent,
  ownerSubagentTitle,
  useOwnerSubagents,
} from "../workOwnerSubagents";
import {
  ForkGlyph,
  SubagentStatus,
  subagentName,
  subagentTaskLine,
} from "./SubagentTree";
import { WorkProjectPicker, workProjectChoices } from "./WorkProjectPicker";
import { nextColumn, nextRow } from "../boardNavigation";
import { roamgateLocalStorage } from "../browserStorage";
import { requestFileLinkOpen } from "../fileLinkOpen";
import { FileLinksContext, type FileLinks } from "./ReviewNoteBody";
import { isFileStat, openDescriptionLink } from "../workDescriptionLinks";
import { bridge } from "../api";
import {
  requestReviewShown,
  useReviewSnapshots,
  useReviewState,
} from "../review";
import { openReviewAt, requestOpenAt } from "../reviewOpenAt";
import {
  EMPTY_KEY_STATE,
  feedKey,
  REVIEW_KEY_SEQUENCES,
} from "../reviewNavigation";
import {
  store,
  TASK_NOTIFICATION_ACTIVATE_EVENT,
  useStoreSelector,
} from "../store";
import { useSystemBack } from "../systemBack";
import { useInspectorCommands } from "../useInspectorCommands";
import { formatUiDateTime } from "../uiLocale";
import {
  openWorkChat,
  placeWorkSession,
  showWorkSession,
  useWorkBoard,
  useWorkBranch,
  useWorkPlaceProject,
  type WorkBranchLink,
  type WorkFileTarget,
  type WorkFileWorkspace,
  workAddParams,
  workCall,
  workFileOpen,
  workFileWorkspace,
  type WorkSessionAnswer,
  workSessionMissText,
} from "../work";
import { showWorkBoardScope, useWorkWorkspace } from "../workBadge";
import {
  followWorkBoard,
  openWorkspaceList,
  type WorkAddDraft,
} from "../workOpen";
import { useFlash, useHorizontalSwipe } from "../useHorizontalSwipe";
import {
  keepWorkViewPlace,
  readWorkViewPlace,
  type WorkViewPlace,
  workScrollElements,
  workScrollPart,
  workScrollView,
} from "../workViewMemory";
import {
  projectForWorkspace,
  withPlaceProject,
  readWorkScopeMemory,
  rememberWorkScope,
  rememberWorkWide,
  type WorkScope,
  workScopeFor,
  workspaceScopeKey,
  workCounts,
  workScopeItems,
  workTagCounts,
  workWorkspaceFilter,
  isCoordinatorWorkspace,
} from "../workScope";
import { BoardCard, BoardUndoToast } from "./BoardCard";
import { FoldLane } from "./FoldLane";
import type { ReviewMenuItem } from "./ReviewMenu";
import { ResizeSeparator } from "./ResizeSeparator";
import { ThreadEditor, type ThreadBox } from "./ThreadEditor";
import { WorkAddForm } from "./WorkAddForm";
import { peekReviewDraft } from "../reviewDrafts";
import { queuedByItem } from "../nodeOffline";
import { useNodeOutbox } from "../useNodeOutbox";
import { CopyAge } from "./NodeHomeStatus";
import { copyTextWithFeedback } from "../copyText";
import {
  useWorkDraftItems,
  workAddDraft,
  workItemDraft,
  workItemDrafts,
} from "../workDrafts";
import {
  postWorkItemComment,
  useWorkItemKeys,
  useWorkItemThreads,
  WorkDescription,
  WorkItemThreads,
  WorkThreadsPanel,
  WorkThreadsStatus,
} from "./WorkItemThreads";
import {
  type RemoveAction,
  WorkCardRelations,
  WorkLanes,
  WorkNeedArrows,
  WorkProgress,
  WorkRelationSections,
  WorkRelationsContext,
  type WorkRelationsView,
  workBlocked,
  useWorkRelationsView,
} from "./WorkRelations";
import {
  boardRelations,
  relationsOf,
  keepShowLinks,
  keepWorkLayout,
  laneKeys,
  needArrows,
  nestedColumn,
  storedShowLinks,
  storedWorkLayout,
  type WorkBoardLayout,
  type WorkCardPlace,
  workLanes,
} from "../workRelations";
import "./WorkBoard.css";

/**
 * The board view's Work mode: the user's work items in the view's columns
 * by state (For you, Doing, Verify, Open, Done), the project of the
 * workspace the page shows (or the one chosen there, or all), filtered by
 * the search: words, and tags as `#tag` or `tag:tag` (completed as they
 * are typed; a card's tag chip puts its tag there). Each card is an item: its title, tags, owner (a session
 * or its subagent), when it moved, its links. Opening a card (Enter, a
 * click) shows the item's detail in the view, as a request's is shown:
 * its description, state, tags, owner, links, then its thread with a
 * comment box; Esc goes back to the card. The view's keys and columns are
 * the inbox's: this is content for them, not a panel of its own.
 */

const NO_ITEMS: WorkItem[] = [];
const NO_PROJECTS: WorkProject[] = [];
const NO_MORE: readonly ReviewMenuItem[] = [];

/**
 * How the board's items become done by themselves, for the Done column's
 * note and the More menu: a commit reaching the project's branch, or the
 * deployed build holding it (every project's board shows the build's).
 */
export function workDoneRule(
  project: Pick<WorkProject, "done"> | undefined,
  deployed: string | null | undefined,
): { label: string; note: string; sha?: string } | null {
  if (project?.done.kind === "branch")
    return {
      label: `Done: a commit on ${project.done.branch}`,
      note: `Items whose commit reaches ${project.done.branch} in ${project.done.root} are done.`,
    };
  if (!deployed) return null;
  return {
    label: `Deployed build ${deployed.slice(0, 10)}`,
    note: `Deployed build ${deployed.slice(0, 10)}: items whose commit it holds are done.`,
    sha: deployed,
  };
}
/** How long Undo stays after an item is marked done from the board. */
export const WORK_UNDO_MS = 10_000;
/** How long an item's position shows after a swipe to another one. */
export const WORK_SWIPE_AT_MS = 1200;
/**
 * How long after Switch workspace was pressed the workspace picked opens on
 * its board (the list may be left without picking one).
 */
const WORK_SWITCH_BOARD_MS = 5 * 60_000;
const FOLDED_KEY = "mrReviewsWorkFolded";
const COLUMN_WIDTHS_KEY = "mrReviewsWorkColumnWidths";
/** A column dragged narrower or wider stays in these bounds. */
export const WORK_COLUMN_MIN_WIDTH = 220;
export const WORK_COLUMN_MAX_WIDTH = 1600;
/** The board's keys: the review's, and zf to focus a column. */
const WORK_KEY_SEQUENCES: ReadonlySet<string> = new Set([
  ...REVIEW_KEY_SEQUENCES,
  "zf",
]);

/**
 * Where an item added from a chat was added: its session's pane (the
 * server finds its workspace, and that workspace's tag).
 */
function draftPlace(draft: WorkAddDraft): {
  connectionId: string;
  paneId?: string;
  workspaceId?: string;
} {
  const pane = parseAgentAddress(draft.owner);
  return pane
    ? { connectionId: pane.connectionId, paneId: pane.paneId }
    : {
        connectionId: draft.workspace?.connectionId ?? "",
        ...(draft.workspace
          ? { workspaceId: draft.workspace.workspaceId }
          : {}),
      };
}

/** "3 min ago", "2 h ago", "4 d ago". */
export function ago(iso: string, now = Date.now()): string {
  const at = new Date(iso).getTime();
  if (Number.isNaN(at)) return "";
  const s = Math.max(0, Math.round((now - at) / 1000));
  if (s < 60) return "now";
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86_400) return `${Math.round(s / 3600)} h ago`;
  return `${Math.round(s / 86_400)} d ago`;
}

type Column = { state: WorkState; items: WorkItem[] };

/**
 * The columns, by state: the live ones in the user's order (the items
 * moved, then the others, the last changed first), Done by when.
 */
export function workColumns(items: readonly WorkItem[]): Column[] {
  return WORK_STATES.map((state) => ({
    state,
    items: items
      .filter((item) => item.state === state)
      .sort((a, b) =>
        state === "done"
          ? (b.doneAt ?? b.updatedAt).localeCompare(a.doneAt ?? a.updatedAt)
          : compareWorkOrder(a, b),
      ),
  }));
}

function storedFolded(): Set<WorkState> {
  try {
    const value = JSON.parse(
      roamgateLocalStorage.getItem(FOLDED_KEY) ?? '["done"]',
    );
    return new Set(
      Array.isArray(value)
        ? value.filter((state) => WORK_STATES.includes(state))
        : ["done"],
    );
  } catch {
    return new Set(["done"]);
  }
}

function keepFolded(folded: ReadonlySet<WorkState>) {
  try {
    roamgateLocalStorage.setItem(FOLDED_KEY, JSON.stringify([...folded]));
  } catch {
    // Kept for this page only.
  }
}

/** The columns' widths a project was given, by state; "*" for all projects. */
type WorkColumnWidths = Record<string, Partial<Record<WorkState, number>>>;

export function clampWorkColumnWidth(width: number): number {
  return Math.round(
    Math.min(WORK_COLUMN_MAX_WIDTH, Math.max(WORK_COLUMN_MIN_WIDTH, width)),
  );
}

function storedColumnWidths(): WorkColumnWidths {
  try {
    const value = JSON.parse(
      roamgateLocalStorage.getItem(COLUMN_WIDTHS_KEY) ?? "{}",
    );
    return value && typeof value === "object" && !Array.isArray(value)
      ? (value as WorkColumnWidths)
      : {};
  } catch {
    return {};
  }
}

function keepColumnWidths(widths: WorkColumnWidths) {
  try {
    roamgateLocalStorage.setItem(COLUMN_WIDTHS_KEY, JSON.stringify(widths));
  } catch {
    // Kept for this page only.
  }
}

/** The widths with one column's set, or dropped (null: back to the flex). */
export function withWorkColumnWidth(
  widths: WorkColumnWidths,
  project: string,
  state: WorkState,
  width: number | null,
): WorkColumnWidths {
  const columns = { ...widths[project] };
  if (width === null) delete columns[state];
  else columns[state] = width;
  const next = { ...widths };
  if (Object.keys(columns).length) next[project] = columns;
  else delete next[project];
  return next;
}

/** The item's description (its text when it was added), when it has one. */
export function workDescriptionOf(
  threads: readonly ReviewThread[],
  item: WorkItem,
): ReviewThread | null {
  const thread = workDescriptionThread(threads, item);
  const body = thread?.comments[0]?.body.trim() ?? "";
  return thread && body && body !== item.title ? thread : null;
}

/** A card dragged between the columns: the item, the pointer, the column under it. */
export type WorkDrag = {
  item: WorkItem;
  x: number;
  y: number;
  /** The state column the pointer is over, when one. */
  over: WorkState | null;
  /** Where in its list it would go, when it would move there. */
  slot: WorkSlot | null;
};

/**
 * A place in an ordered list (`data-work-order`: a live column, empty, or
 * a feature's steps, its id): before or after one of its cards. As
 * `bridge.work.update`'s position.
 */
export type WorkSlot =
  { before: string; feature?: string } | { after: string; feature?: string };

/** A drop where the card already is: nothing to move. */
const SAME_SLOT = "same";

/**
 * The place under a point of the page for the card `moving`: before the
 * first card of the list there whose middle is below the point, else after
 * its last; SAME_SLOT where it already is, null outside a list (or in an
 * empty one).
 */
export function workSlotAt(
  x: number,
  y: number,
  moving: string,
): WorkSlot | typeof SAME_SLOT | null {
  const list = document
    .elementFromPoint(x, y)
    ?.closest<HTMLElement>("[data-work-order]");
  if (!list) return null;
  const rows = [
    ...list.querySelectorAll<HTMLElement>("[data-work-item]"),
  ].filter((row) => row.closest("[data-work-order]") === list);
  const from = rows.findIndex((row) => row.dataset.workItem === moving);
  const others = rows.filter((row) => row.dataset.workItem !== moving);
  if (!others.length) return null;
  let at = others.findIndex((row) => {
    const box = row.getBoundingClientRect();
    return y < box.top + box.height / 2;
  });
  if (at < 0) at = others.length;
  if (from >= 0 && at === from) return SAME_SLOT;
  const feature = list.dataset.workOrder || undefined;
  const slot: WorkSlot =
    at < others.length
      ? { before: others[at]!.dataset.workItem! }
      : { after: others[others.length - 1]!.dataset.workItem! };
  return feature ? { ...slot, feature } : slot;
}

/** Where a dragged card is dropped: another column, a place, or both. */
export type WorkDrop = { state: WorkState | null; slot: WorkSlot | null };

/** A mouse drags after this far; a finger after holding this long. */
export const WORK_DRAG_MOVE_PX = 6;
export const WORK_DRAG_HOLD_MS = 250;
/** A finger that moves this far while holding scrolls instead. */
const WORK_DRAG_SLOP_PX = 10;

/** The state column under a point of the page, when one. */
export function workColumnAt(x: number, y: number): WorkState | null {
  const state = document
    .elementFromPoint(x, y)
    ?.closest<HTMLElement>("[data-work-column]")?.dataset.workColumn;
  return state && WORK_STATES.includes(state as WorkState)
    ? (state as WorkState)
    : null;
}

/**
 * Dragging a card, by pointer (a mouse moves it at once; a finger or pen
 * holds it first, so that the columns still scroll by touch): to another
 * column, changing the item's state on the drop as the detail's state menu
 * does, and up or down its list (`data-work-order`), the user's order,
 * where the line between two cards shows. The keys are untouched; Esc
 * lets go. Returns the drag in progress, the handler for a card's pointer
 * down, and the cancel.
 */
export function useWorkDrag(
  enabled: boolean,
  onDrop: (item: WorkItem, drop: WorkDrop) => void,
): {
  drag: WorkDrag | null;
  start: (item: WorkItem) => (event: ReactPointerEvent<HTMLElement>) => void;
  cancel: () => void;
} {
  const [drag, setDrag] = useState<WorkDrag | null>(null);
  const live = useRef<WorkDrag | null>(null);
  const pending = useRef<{
    item: WorkItem;
    pointerId: number;
    x: number;
    y: number;
    mouse: boolean;
    target: HTMLElement;
    timer: ReturnType<typeof setTimeout> | null;
    stop: () => void;
  } | null>(null);

  const show = (next: WorkDrag | null) => {
    live.current = next;
    setDrag(next);
  };
  const end = useCallback(() => {
    const open = pending.current;
    if (!open) return;
    pending.current = null;
    if (open.timer) clearTimeout(open.timer);
    open.stop();
    try {
      if (open.target.hasPointerCapture?.(open.pointerId))
        open.target.releasePointerCapture(open.pointerId);
    } catch {
      // The element may be gone.
    }
    show(null);
  }, []);

  useEffect(() => end, [end]);
  useEffect(() => {
    if (!enabled) end();
  }, [enabled, end]);

  const start = useCallback(
    (item: WorkItem) => (event: ReactPointerEvent<HTMLElement>) => {
      if (!enabled || event.button !== 0 || !event.isPrimary) return;
      // Its buttons and links keep their clicks; a drag starts on the card.
      if (
        (event.target as HTMLElement).closest(
          "button, a, input, select, textarea",
        )
      )
        return;
      end();
      const target = event.currentTarget;
      const pointerId = event.pointerId;
      const mouse = event.pointerType === "mouse";
      const begin = () => {
        const open = pending.current;
        if (!open || live.current) return;
        if (open.timer) clearTimeout(open.timer);
        open.timer = null;
        try {
          target.setPointerCapture(pointerId);
        } catch {
          // Capture is a nicety: the window listeners carry the drag.
        }
        // A finger: the page stops scrolling under the held card.
        document.addEventListener("touchmove", noScroll, { passive: false });
        show({
          item: open.item,
          x: open.x,
          y: open.y,
          over: workColumnAt(open.x, open.y),
          slot: null,
        });
      };
      const noScroll = (touch: TouchEvent) => {
        if (touch.cancelable) touch.preventDefault();
      };
      const move = (moved: PointerEvent) => {
        const open = pending.current;
        if (!open || moved.pointerId !== pointerId) return;
        const dx = moved.clientX - open.x;
        const dy = moved.clientY - open.y;
        const far = Math.hypot(dx, dy);
        if (!live.current) {
          if (open.mouse) {
            if (far >= WORK_DRAG_MOVE_PX) begin();
            else return;
          } else if (far > WORK_DRAG_SLOP_PX) {
            // A swipe before the hold is a scroll: not a drag.
            end();
            return;
          } else return;
        }
        if (!live.current) return;
        const slot = workSlotAt(moved.clientX, moved.clientY, open.item.id);
        show({
          ...live.current,
          x: moved.clientX,
          y: moved.clientY,
          over: workColumnAt(moved.clientX, moved.clientY),
          slot: slot === SAME_SLOT ? null : slot,
        });
      };
      const swallowClick = () => {
        const stop = (click: Event) => {
          click.stopPropagation();
          click.preventDefault();
        };
        document.addEventListener("click", stop, { capture: true });
        setTimeout(
          () => document.removeEventListener("click", stop, { capture: true }),
          0,
        );
      };
      const up = (upped: PointerEvent) => {
        if (upped.pointerId !== pointerId) return;
        const current = live.current;
        if (current) {
          const over = workColumnAt(upped.clientX, upped.clientY);
          const slot = workSlotAt(
            upped.clientX,
            upped.clientY,
            current.item.id,
          );
          // The drop is no click on the card: it stays where it is.
          swallowClick();
          const state = over && over !== current.item.state ? over : null;
          const place = slot === SAME_SLOT ? null : slot;
          if (state || place) onDrop(current.item, { state, slot: place });
        }
        end();
      };
      const cancel = (cancelled: PointerEvent) => {
        if (cancelled.pointerId === pointerId) end();
      };
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", up);
      window.addEventListener("pointercancel", cancel);
      pending.current = {
        item,
        pointerId,
        x: event.clientX,
        y: event.clientY,
        mouse,
        target,
        // A mouse waits for a move; a finger, for the hold.
        timer: mouse ? null : setTimeout(begin, WORK_DRAG_HOLD_MS),
        stop: () => {
          window.removeEventListener("pointermove", move);
          window.removeEventListener("pointerup", up);
          window.removeEventListener("pointercancel", cancel);
          document.removeEventListener("touchmove", noScroll);
        },
      };
    },
    [enabled, end, onDrop],
  );

  return { drag, start, cancel: end };
}

/** How the view closes. keepFocus: what it opened has the focus now. */
export type BoardCloseOptions = { keepFocus?: boolean };

export type WorkModeOptions = {
  /** The view shows this mode: its state lives, its keys answer. */
  enabled: boolean;
  mobile: boolean;
  /** A wide pane: the columns side by side (the view's rule). */
  board: boolean;
  /** The view fills the window, over the panes. */
  maximized: boolean;
  panelRef: RefObject<HTMLElement | null>;
  onClose: (options?: BoardCloseOptions) => void;
  /** An item to open on (a notification's link). */
  initialItem?: string;
  /** The upstreaming efforts the view knows: their names. */
  efforts?: readonly { id: string; name: string }[] | undefined;
  /** The requests the view knows: their titles, by URL. */
  requests?: readonly { url: string; title: string }[] | undefined;
  /** Shows an effort's view (the inbox mode's). */
  onOpenEffort?: (id: string) => void;
  /** The items this session owns (a chat's count): `owner:` searched. */
  initialOwner?: string;
  /** The add form started for a session (a chat's Add to Work). */
  initialAdd?: WorkAddDraft;
  /**
   * A project picked on another workspace's board, whose coordinator's
   * workspace this is: shown, whatever this workspace's own scope is.
   */
  initialProject?: string;
};

export type WorkMode = {
  /** The project, workspace filter and counts next to the search. */
  meta: ReactNode;
  /**
   * The head's own buttons: add, read again; on a phone, Back from an
   * item, previous and next (cards, an item's threads) and add, read
   * again going to the view's overflow menu (`reload`).
   */
  actions: ReactNode;
  /** The desktop list keeps the primary action next to search. */
  addButton: ReactNode;
  /** Reads the board again (r, the phone's overflow menu). */
  reload: () => void;
  /**
   * A phone's entries for the view's More menu, before Read again and
   * Keys: the list's previous and next card (memoized).
   */
  more: readonly ReviewMenuItem[];
  /** The search box's value and setter (the view draws the box). */
  query: string;
  setQuery: (next: string) => void;
  searchRef: RefObject<HTMLInputElement | null>;
  /** The search's tag completions, the one chosen, and how to take one. */
  completions: { tag: string; insert: string }[];
  completionAt: number;
  complete: (index: number) => boolean;
  onSearchFocus: (focused: boolean) => void;
  /** The content under the head: the columns, the item's detail, the form. */
  body: ReactNode;
  /** The detail or the form shows: no search box, no workspace chip. */
  inner: boolean;
  /** One key in the panel; true when the mode took it. */
  onKey: (event: KeyboardEvent) => boolean;
  /** The selected card is scrolled into view. */
  selected: string | null;
  /**
   * The workspace shown is its project's coordinator's: the boards show
   * every workspace's (the Reviews mode's Local reviews too).
   */
  coordinator: boolean;
};

export function useWorkMode({
  enabled,
  mobile,
  board,
  maximized,
  panelRef,
  onClose,
  initialItem,
  efforts,
  requests,
  onOpenEffort,
  initialOwner,
  initialAdd,
  initialProject,
}: WorkModeOptions): WorkMode {
  const { board: data, error, reload } = useWorkBoard();
  const inInspector = useInInspectorHeader();
  const reviews = useReviewState();
  const workspace = useWorkWorkspace();
  const activeConnectionId = useStoreSelector(
    (state) => state.activeConnectionId,
  );
  const searchRef = useRef<HTMLInputElement>(null);
  const stateRef = useRef<HTMLSelectElement>(null);
  const tagsRef = useRef<HTMLInputElement>(null);
  const [memory, setMemory] = useState(() =>
    initialProject
      ? rememberWorkScope(readWorkScopeMemory(), workspace, initialProject)
      : readWorkScopeMemory(),
  );
  /**
   * Where the board was left in this workspace: opened plainly, it shows
   * again there; opened on an item, a session's items or a form, not.
   */
  const [restored] = useState(() =>
    initialItem || initialOwner || initialAdd || initialProject
      ? null
      : readWorkViewPlace(workspace ? workspaceScopeKey(workspace) : ""),
  );
  /**
   * The scope chosen on this board, for the workspace it was chosen in.
   * A session's items are looked for in every project.
   */
  const [choice, setChoice] = useState<{
    key: string;
    scope: WorkScope;
  } | null>(() =>
    initialOwner || initialProject
      ? {
          key: workspace ? workspaceScopeKey(workspace) : "",
          scope: initialOwner ? null : (initialProject ?? null),
        }
      : null,
  );
  const [query, setQueryState] = useState(() =>
    initialOwner ? `owner:${initialOwner} ` : (restored?.query ?? ""),
  );
  // The search completes a tag as it is typed (#vo, tag:vo): Tab, the
  // arrows and Enter take one, Esc puts them away, as the reviews' do.
  const [searchFocused, setSearchFocused] = useState(false);
  const [completionAt, setCompletionAt] = useState(-1);
  const [completionsOff, setCompletionsOff] = useState(false);
  const setQuery = (next: string) => {
    setQueryState(next);
    setCompletionAt(-1);
    setCompletionsOff(false);
  };
  const [folded, setFolded] = useState<Set<WorkState>>(storedFolded);
  /** The columns' widths, by project: dragged, then kept on release. */
  const [columnWidths, setColumnWidths] =
    useState<WorkColumnWidths>(storedColumnWidths);
  /** The one column shown, at full width (zf, its head's button). */
  const [focusedColumn, setFocusedColumn] = useState<WorkState | null>(
    restored?.focusedColumn ?? null,
  );
  const [selected, setSelected] = useState<string | null>(
    initialItem ?? restored?.selected ?? null,
  );
  const [detail, setDetail] = useState<string | null>(
    initialItem ?? restored?.detail ?? null,
  );
  const [compose, setCompose] = useState<"comment" | "reply" | null>(null);
  /** The detail's list, where its keys are (the chat threads' keys). */
  const detailListRef = useRef<HTMLDivElement>(null);
  /** A phone's head: where an item's detail draws its threads' stepper. */
  const [navSlot, setNavSlot] = useState<HTMLElement | null>(null);
  const [adding, setAddingState] = useState(!!initialAdd || !!restored?.adding);
  /** The add form started from a chat: its words, owner and link. */
  const [draft, setDraft] = useState<WorkAddDraft | null>(
    initialAdd ?? restored?.draft ?? null,
  );
  /** The words `:add WORDS` starts the form with. */
  const [addText, setAddText] = useState<string | null>(null);
  /** A new `:add WORDS` draws the form again, with its words. */
  const [addSeq, setAddSeq] = useState(0);
  const setAdding = (next: boolean) => {
    setAddingState(next);
    if (!next) {
      setDraft(null);
      setAddText(null);
      setStepOf(null);
    }
  };
  /**
   * The add form, from anywhere in the view (the list, an item's detail:
   * left open under it, it shows again on Cancel or Back); `text` starts
   * it with those words.
   */
  const openAdd = (text?: string) => {
    if (text) {
      setDraft(null);
      setAddText(text);
      setAddSeq((seq) => seq + 1);
    }
    setCompose(null);
    setAddingState(true);
  };
  /**
   * The item just added, as the add answered it: its detail stays open
   * while its owner sorts it (until the user leaves it), drawn from this
   * until the board's next read has it.
   */
  const [watching, setWatching] = useState<WorkItem | null>(
    restored?.watching ?? null,
  );
  /** The watched item was on the board: gone from it later, it was split. */
  const watchSeen = useRef(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const keyState = useRef(EMPTY_KEY_STATE);
  /** s or t on a card: the detail opens with that box focused. */
  const pendingFocus = useRef<"state" | "tags" | null>(null);
  // The phone's Back closes the form, then the detail (the form opened
  // over an item goes back to it), then the view.
  useSystemBack(enabled && detail !== null, () => setDetail(null), "popup");
  useSystemBack(enabled && adding, () => setAdding(false), "popup");

  const declared = data?.projects ?? NO_PROJECTS;
  /**
   * A workspace no project holds yet: its board as its first item makes
   * it (or the project it joins), asked of the server.
   */
  const held = useMemo(
    () => !!projectForWorkspace(workspace, declared),
    [workspace, declared],
  );
  const placed = useWorkPlaceProject(workspace, !!data && !held, declared);
  const projects = useMemo(
    () => withPlaceProject(declared, placed),
    [declared, placed],
  );
  const boardItems = data?.items ?? NO_ITEMS;
  const workspaceKey = workspace ? workspaceScopeKey(workspace) : "";
  const openedOn = useMemo(
    () =>
      initialItem ? boardItems.find((each) => each.id === initialItem) : null,
    [initialItem, boardItems],
  );
  const resolved = useMemo(
    () => workScopeFor({ workspace, projects, memory, item: openedOn }),
    [workspace, projects, memory, openedOn],
  );
  /** The project shown, or null for all of them. */
  const scope: WorkScope =
    choice && choice.key === workspaceKey ? choice.scope : resolved.scope;
  const ownProject = useMemo(
    () => projectForWorkspace(workspace, projects),
    [workspace, projects],
  );
  /**
   * Where an added item goes: a chat's to its session's project (the one
   * holding its workspace), else the scope shown, else the first.
   */
  const addProject =
    (draft ? projectForWorkspace(draft.workspace, projects)?.id : undefined) ??
    scope ??
    projects[0]?.id ??
    null;
  /** Where the add form keeps its unsent words: + shows "Draft" then. */
  const addDraft = addProject
    ? workAddDraft(
        addProject,
        draft ? (draft.workspace ?? null) : workspace,
        draft?.owner,
      )
    : undefined;
  const plainAddDraft = addProject
    ? workAddDraft(addProject, workspace)
    : undefined;
  const draftItems = useWorkDraftItems();
  // A node page's writes queued for the desktop, by item: "Queued" on its card.
  const outbox = useNodeOutbox();
  const queuedItems = useMemo(() => queuedByItem(outbox), [outbox]);
  const addHasDraft =
    !!plainAddDraft &&
    peekReviewDraft(plainAddDraft.session, plainAddDraft.key) !== undefined;
  /**
   * `follows`: the board is leaving for the project's coordinator's
   * workspace, which keeps it; this workspace keeps its own.
   */
  const choose = (next: WorkScope, follows = false) => {
    setChoice({ key: workspaceKey, scope: next });
    setMemory((current) =>
      rememberWorkScope(current, follows ? null : workspace, next),
    );
    setQuery("");
    setSelected(null);
  };
  /** The head's project picker shows (its button). */
  const [picking, setPicking] = useState(false);
  // A suggested project is created with its first item. The mirror API
  // can only read projects that already exist.
  const mirrorProject = declared.find((project) => project.id === scope);
  /** The project's GitHub mirror settings, open. */
  const [mirroring, setMirroring] = useState(false);
  /** Nested (steps in their feature's card) or By feature (swimlanes). */
  const [layout, setLayoutState] = useState<WorkBoardLayout>(storedWorkLayout);
  const setLayout = (next: WorkBoardLayout) => {
    setLayoutState(next);
    keepWorkLayout(next);
  };
  /** Show links: the Needs arrows drawn over the board. */
  const [showLinks, setShowLinksState] = useState(storedShowLinks);
  const setShowLinks = (next: boolean) => {
    setShowLinksState(next);
    keepShowLinks(next);
  };
  /** The card under the pointer: only its links stand out. */
  const [hoveredCard, setHoveredCard] = useState<string | null>(null);
  /** Where the arrows are drawn: the board's columns or lanes. */
  const [linksArea, setLinksArea] = useState<HTMLDivElement | null>(null);
  /** The features whose steps are unfolded in their card. */
  const [stepsOpen, setStepsOpen] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  /**
   * The list an item was opened from in another item's detail (its
   * steps, what it needs): a phone's swipe goes along it.
   */
  const [walk, setWalk] = useState<readonly string[] | null>(null);
  /** + Add a step: the add form makes an item part of this one. */
  const [stepOf, setStepOf] = useState<WorkItem | null>(null);
  /** The scopes, in the picker's order. */
  const projectChoices = useMemo(
    () => workProjectChoices(projects, boardItems),
    [projects, boardItems],
  );
  /** The project shown and its subprojects: their items show. */
  const projectItems = useMemo(
    () => workScopeItems(boardItems, projects, scope),
    [boardItems, projects, scope],
  );
  // The Work badge counts the board shown here.
  useEffect(
    () => (enabled ? showWorkBoardScope(workspaceKey, scope) : undefined),
    [enabled, workspaceKey, scope],
  );
  /**
   * Opened from a workspace of the project that is not its coordinator's:
   * the board keeps that workspace's items (its tag) until the chip is
   * removed, which that workspace remembers.
   */
  const workspaceFilter = useMemo(
    () => workWorkspaceFilter({ workspace, projects, scope, memory }),
    [workspace, projects, scope, memory],
  );
  const workspaceTag = workspaceFilter?.on ? workspaceFilter.tag : null;
  const widen = (wide: boolean) => {
    if (!workspace) return;
    setMemory((current) => rememberWorkWide(current, workspace, wide));
    setSelected(null);
  };
  const tagCounts = useMemo(() => workTagCounts(projectItems), [projectItems]);
  const completions = useMemo(
    () =>
      searchFocused && !completionsOff
        ? workTagCompletions(
            query,
            tagCounts.map(({ tag }) => tag),
          ).slice(0, 12)
        : [],
    [query, tagCounts, searchFocused, completionsOff],
  );
  const complete = (index: number) => {
    const chosen = completions[Math.max(0, index)];
    if (!chosen) return false;
    setQuery(chosen.insert);
    return true;
  };
  /** A tag's chip on a card: the search keeps that tag's items. */
  const searchTag = (tag: string) => {
    setQuery(workQueryWithTag(query, tag));
    setSelected(null);
  };
  const items = useMemo(
    () =>
      filterWorkItems(projectItems, {
        query,
        ...(workspaceTag ? { tags: [workspaceTag] } : {}),
      }),
    [projectItems, query, workspaceTag],
  );
  const columns = useMemo(() => workColumns(items), [items]);
  /** The relations between the board's items: steps, needs. */
  const relations = useMemo(() => boardRelations(data), [data]);
  const itemsById = useMemo(
    () => new Map(boardItems.map((item) => [item.id, item])),
    [boardItems],
  );
  const shownById = useMemo(
    () => new Map(items.map((item) => [item.id, item])),
    [items],
  );
  /**
   * Nested: each column's cards, a step folded in its feature's card
   * when that is in the same column, else a dimmed copy (For you: full).
   */
  const places = useMemo(() => {
    const out = new Map<WorkState, WorkCardPlace[]>();
    for (const column of columns)
      out.set(
        column.state,
        nestedColumn(column.state, column.items, relations, shownById),
      );
    return out;
  }, [columns, relations, shownById]);
  const lanes = useMemo(
    () => (layout === "lanes" ? workLanes(items, relations) : []),
    [layout, items, relations],
  );
  /** On a wide pane, a column focused: drawn alone, unfolded, full width. */
  const focus = board && layout === "nested" ? focusedColumn : null;
  const drawnColumns = useMemo(
    () =>
      focus ? columns.filter((column) => column.state === focus) : columns,
    [columns, focus],
  );
  const isFoldedColumn = (state: WorkState) =>
    folded.has(state) && state !== focus;
  /** The columns as drawn: folded ones hold nothing the keys walk. */
  const columnKeys = useMemo(
    () =>
      layout === "lanes"
        ? laneKeys(lanes)
        : drawnColumns.map((column) =>
            folded.has(column.state) && column.state !== focus
              ? []
              : (places.get(column.state) ?? []).map(({ item }) => item.id),
          ),
    [layout, lanes, drawnColumns, folded, focus, places],
  );
  /** The scope's column widths: "*" when every project shows. */
  const widthsKey = scope ?? "*";
  const widths = columnWidths[widthsKey] ?? {};
  const setColumnWidth = (
    state: WorkState,
    width: number | null,
    keep: boolean,
  ) =>
    setColumnWidths((current) => {
      const next = withWorkColumnWidth(current, widthsKey, state, width);
      if (keep) keepColumnWidths(next);
      return next;
    });
  /**
   * Focuses a column (null: every column again), its first item selected
   * when the selection is elsewhere.
   */
  const focusColumn = (state: WorkState | null) => {
    setFocusedColumn(state);
    if (!state) return;
    const column = columns.find((each) => each.state === state);
    if (!column?.items.some((item) => item.id === selected))
      setSelected(column?.items[0]?.id ?? null);
  };
  const orderedKeys = useMemo(() => columnKeys.flat(), [columnKeys]);
  const { forYou, open: openCount } = workCounts(projectItems);
  const forYouAll = workCounts(boardItems).forYou;
  const projectName = (id: string) =>
    projects.find((each) => each.id === id)?.name ?? id;
  const status = data
    ? `${forYou} for you | ${openCount} open${scope && forYouAll > forYou ? ` | ${forYouAll} for you in all` : ""}`
    : error
      ? `Not loaded: ${error}`
      : "Loading...";

  const back = useCallback(
    () =>
      requestAnimationFrame(() =>
        panelRef.current?.focus({ preventScroll: true }),
      ),
    [panelRef],
  );
  const select = useCallback((id: string | null) => {
    setSelected(id);
  }, []);
  // The selected card follows the keys and stays in view.
  useEffect(() => {
    if (!enabled || !selected || detail) return;
    panelRef.current
      ?.querySelector(`[data-work-item="${CSS.escape(selected)}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [enabled, selected, detail, panelRef]);
  // Where the board is: kept for this workspace as it changes, shown
  // again when the view is.
  const scrollRef = useRef<Record<string, number>>(restored?.scroll ?? {});
  /** The offsets to give back once the view's content is drawn. */
  const scrollPending = useRef(!!restored);
  const scrollView = workScrollView({ detail, adding });
  const place: WorkViewPlace = {
    query,
    selected,
    detail,
    adding,
    draft,
    watching,
    focusedColumn,
    scroll: scrollRef.current,
  };
  const placeRef = useRef(place);
  placeRef.current = place;
  const placeKey = useRef(workspaceKey);
  /**
   * When the head's Switch workspace was pressed: the workspace picked
   * then shows its board, not an item or the form it was left on.
   */
  const switchedAt = useRef(0);
  // Another workspace shown under the view: its own place.
  if (placeKey.current !== workspaceKey) {
    placeKey.current = workspaceKey;
    const other = readWorkViewPlace(workspaceKey);
    const toBoard = Date.now() - switchedAt.current < WORK_SWITCH_BOARD_MS;
    switchedAt.current = 0;
    setQueryState(other?.query ?? "");
    setSelected(other?.selected ?? (toBoard ? (other?.detail ?? null) : null));
    setDetail(toBoard ? null : (other?.detail ?? null));
    setAddingState(toBoard ? false : (other?.adding ?? false));
    setDraft(other?.draft ?? null);
    setWatching(other?.watching ?? null);
    setFocusedColumn(other?.focusedColumn ?? null);
    scrollRef.current = other?.scroll ?? {};
    scrollPending.current = true;
  }
  useEffect(() => {
    keepWorkViewPlace(workspaceKey, placeRef.current);
  }, [
    workspaceKey,
    query,
    selected,
    detail,
    adding,
    draft,
    watching,
    focusedColumn,
  ]);
  // A view shown again (the board after an item): its offsets back.
  const shownView = useRef(scrollView);
  if (shownView.current !== scrollView) {
    shownView.current = scrollView;
    scrollPending.current = true;
  }
  useLayoutEffect(() => {
    const panel = panelRef.current;
    if (!enabled || !panel || !data || !scrollPending.current) return;
    scrollPending.current = false;
    for (const element of workScrollElements(panel)) {
      const part = workScrollPart(element);
      const offset = part
        ? scrollRef.current[`${scrollView}:${part.part}`]
        : undefined;
      if (!part || offset === undefined) continue;
      if (part.axis === "top") element.scrollTop = offset;
      else element.scrollLeft = offset;
    }
  });
  // Each scroll is noted; kept a moment after it stops.
  useEffect(() => {
    const panel = panelRef.current;
    if (!enabled || !panel) return;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const onScroll = (event: Event) => {
      const element = event.target instanceof Element ? event.target : null;
      const part = element ? workScrollPart(element) : null;
      if (!element || !part) return;
      scrollRef.current[`${workScrollView(placeRef.current)}:${part.part}`] =
        part.axis === "top" ? element.scrollTop : element.scrollLeft;
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => {
        timer = null;
        keepWorkViewPlace(placeKey.current, placeRef.current);
      }, 150);
    };
    panel.addEventListener("scroll", onScroll, true);
    return () => {
      panel.removeEventListener("scroll", onScroll, true);
      if (timer) {
        clearTimeout(timer);
        keepWorkViewPlace(placeKey.current, placeRef.current);
      }
    };
  }, [enabled, panelRef]);
  // An item asked for (a notification's link): its column unfolded.
  useEffect(() => {
    if (!initialItem || !data) return;
    const item = data.items.find((each) => each.id === initialItem);
    if (!item) return;
    setFolded((current) => {
      if (!current.has(item.state)) return current;
      const next = new Set(current);
      next.delete(item.state);
      keepFolded(next);
      return next;
    });
  }, [initialItem, data]);
  // The detail's box asked for from a card (s, t): focused once drawn.
  useEffect(() => {
    if (!detail || !pendingFocus.current) return;
    const wanted = pendingFocus.current;
    pendingFocus.current = null;
    requestAnimationFrame(() =>
      (wanted === "state" ? stateRef : tagsRef).current?.focus(),
    );
  }, [detail]);

  const act = useCallback(
    async (method: string, params: Record<string, unknown>) => {
      setFailure(null);
      try {
        await workCall(method, params);
        return true;
      } catch (cause) {
        setFailure(cause instanceof Error ? cause.message : String(cause));
        return false;
      }
    },
    [],
  );
  /**
   * A card dragged to another column: its state, as the detail's menu sets
   * it; to a place in its list (or the other column's): there in the
   * user's order. Done keeps the order its items were done in.
   */
  const onDrop = useCallback(
    (item: WorkItem, { state, slot }: WorkDrop) => {
      const into = state ?? item.state;
      const position = slot && (into !== "done" || slot.feature) ? slot : null;
      if (!state && !position) return;
      void act("update", {
        item: item.id,
        ...(state ? { state } : {}),
        ...(position ? { position } : {}),
      });
    },
    [act],
  );
  const {
    drag,
    start: dragStart,
    cancel: dragCancel,
  } = useWorkDrag(enabled && !adding, onDrop);
  /** Moves an item in the user's order (`bridge.work.update` position). */
  const moveTo = useCallback(
    (item: WorkItem, position: "top" | "bottom" | WorkSlot) =>
      void act("update", { item: item.id, position }),
    [act],
  );

  /**
   * A pane, a chat or a review was shown: on a phone, or filling the
   * window, the view is over it and steps aside, its place kept for when
   * it shows again (Alt+W). Beside the page, it stays.
   */
  const stepAside = useCallback(() => {
    if (mobile || maximized) onClose({ keepFocus: true });
  }, [mobile, maximized, onClose]);

  /** Where the owner is: its pane shown, its task's sheet opened. */
  const openOwner = useCallback(
    async (item: WorkItem) => {
      if (!item.owner) return;
      setFailure(null);
      try {
        const { target } = await workCall<{
          target: {
            connectionId: string;
            runtimeGeneration: number;
            workspaceId: string;
            paneId: string;
            task?: string;
          } | null;
        }>("owner_target", { item: item.id });
        if (!target) {
          setFailure(
            `${item.owner.session} is not running in any pane right now`,
          );
          return;
        }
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
        if (target.task) openAgentTask(target.paneId, target.task);
        stepAside();
      } catch (cause) {
        setFailure(cause instanceof Error ? cause.message : String(cause));
      }
    },
    [stepAside],
  );

  /**
   * A project's coordinator, and whether it is in this workspace; null
   * for every project, or a project with none.
   */
  const coordinatorOf = (next: WorkScope) => {
    const session = next
      ? projects.find((each) => each.id === next)?.coordinator?.session
      : undefined;
    const address = session ? parseAgentAddress(session) : null;
    if (!session || !address) return null;
    const here =
      !!workspace &&
      address.connectionId === workspace.connectionId &&
      (workspace.paneIds ?? []).includes(address.paneId);
    return { session, here };
  };
  /** The latest project picked: an earlier one's answer is dropped. */
  const followSeq = useRef(0);
  /**
   * A project picked: its coordinator's pane shown behind the board (its
   * connection, workspace, tab), the board staying open on the project.
   * Not shown (its pane gone, its machine not connected): the board
   * alone, and a note saying why.
   */
  const followCoordinator = async (next: WorkScope) => {
    const seq = ++followSeq.current;
    const coordinator = coordinatorOf(next);
    if (!next || !coordinator) return;
    const connectionId = parseAgentAddress(coordinator.session)?.connectionId;
    const ask = () =>
      workCall<WorkSessionAnswer>("session_target", {
        session: coordinator.session,
      });
    const connections = () => store.get().connections;
    const words = { project: projectName(next), session: coordinator.session };
    let placed: ReturnType<typeof placeWorkSession>;
    try {
      let answer = await ask();
      // Its machine just connecting on the server while the page has it
      // ready (a restart): asked once more, a moment later.
      if (
        !answer.target &&
        answer.reason === "offline" &&
        connections().some(
          (each) => each.id === connectionId && each.state === "ready",
        )
      ) {
        await new Promise((resolve) => setTimeout(resolve, 1500));
        if (seq !== followSeq.current) return;
        answer = await ask();
      }
      placed = placeWorkSession(answer, connections(), connectionId ?? "");
    } catch (cause) {
      if (seq !== followSeq.current) return;
      setNotice(
        workSessionMissText("failed", {
          ...words,
          label: connectionId ?? "",
          error: cause instanceof Error ? cause.message : String(cause),
        }),
      );
      return;
    }
    if (seq !== followSeq.current) return;
    if (!("target" in placed)) {
      setNotice(
        workSessionMissText(placed.miss, { ...words, label: placed.label }),
      );
      return;
    }
    const { target } = placed;
    if (
      !workspace ||
      target.connectionId !== workspace.connectionId ||
      target.workspaceId !== workspace.workspaceId
    )
      followWorkBoard({
        connectionId: target.connectionId,
        workspaceId: target.workspaceId,
        project: next,
      });
    showWorkSession(target);
  };

  /** A link's action, from the item's detail. */
  const openLink = useCallback(
    (link: WorkLink, item?: string) => {
      switch (link.kind) {
        case "review": {
          const snapshot = reviews.summaries.get(link.id);
          if (!snapshot) {
            setFailure(
              `review ${link.id.slice(0, 8)} is not loaded on this page`,
            );
            return;
          }
          // A thread of an item: that item's detail, at the thread.
          const target = snapshot.session.target;
          if (target?.kind === "work") {
            if (link.thread)
              requestOpenAt({ review: link.id, thread: link.thread });
            setDetail(target.item);
            setSelected(target.item);
            return;
          }
          // Elsewhere, its review where it lives, at the thread.
          void openReviewAt(
            snapshot.session.connectionId,
            link.id,
            link.thread ? { thread: link.thread } : undefined,
          );
          stepAside();
          return;
        }
        case "effort":
          onOpenEffort?.(link.id);
          return;
        case "pr":
          window.open(link.url, "_blank", "noopener");
          return;
        case "item":
        case "part":
          setDetail(link.id);
          setSelected(link.id);
          return;
        case "commit":
        case "branch":
        case "deploy": {
          // Its review (`SHA^..SHA`, a branch against the default one), in
          // the checkout the server finds it in.
          if (link.kind === "deploy" && link.sha === "decision") return;
          if (!item) return;
          setFailure(null);
          void openWorkLinkReview(item, link, activeConnectionId)
            .then((opened) => {
              if (typeof opened === "string") setFailure(opened);
              else if (opened) {
                requestReviewShown(opened.connectionId, opened.sessionId);
                stepAside();
              }
            })
            .catch((cause) =>
              setFailure(
                cause instanceof Error ? cause.message : String(cause),
              ),
            );
          return;
        }
        case "file":
          if (!item) return;
          setFailure(null);
          // Files shows in the inspector the board is in: the board does
          // not step aside (that would close the inspector, Files too).
          void openWorkFileLink(item, link)
            .then((why) => {
              if (why) setFailure(why);
            })
            .catch((cause) =>
              setFailure(
                cause instanceof Error ? cause.message : String(cause),
              ),
            );
          return;
        case "chat":
          void openWorkChat(link)
            .then((why) => {
              if (why) setFailure(why);
              else stepAside();
            })
            .catch((cause) =>
              setFailure(
                cause instanceof Error ? cause.message : String(cause),
              ),
            );
          return;
        default:
          return;
      }
    },
    [reviews.summaries, stepAside, onOpenEffort, activeConnectionId],
  );
  // The detail's reviews, read whole: a link to a thread is named by its
  // first words.
  const detailLinks = (
    boardItems.find((item) => item.id === detail) ??
    (watching?.id === detail ? watching : null)
  )?.links;
  const detailReviews = useReviewSnapshots(
    detailLinks
      ? {
          ids: detailLinks.flatMap((link) =>
            link.kind === "review" && link.thread ? [link.id] : [],
          ),
        }
      : null,
  );
  /** What names the detail's links: efforts, requests, reviews, items. */
  const linkNames = useMemo<WorkLinkNames>(
    () => ({
      effort: (id) => efforts?.find((each) => each.id === id)?.name,
      pr: (url) => requests?.find((each) => each.url === url)?.title,
      review: (id, thread) => {
        const snapshot = reviews.summaries.get(id);
        if (!snapshot) return undefined;
        const body = thread
          ? detailReviews.get(id)?.threads.find((each) => each.id === thread)
              ?.comments[0]?.body
          : undefined;
        const words = body?.replace(/\s+/g, " ").trim();
        return {
          title: snapshot.session.title,
          ...(words
            ? {
                thread: words.length > 80 ? `${words.slice(0, 79)}...` : words,
              }
            : {}),
        };
      },
      item: (id) => boardItems.find((each) => each.id === id)?.title,
    }),
    [efforts, requests, reviews.summaries, detailReviews, boardItems],
  );

  const selectedItem = items.find((item) => item.id === selected) ?? null;
  const detailItem = detail
    ? (boardItems.find((item) => item.id === detail) ??
      (watching?.id === detail && !watchSeen.current ? watching : null))
    : null;
  // The links to files in the item's text: from the first of the
  // workspace's checkout and the project's roots that holds the file.
  const viewLinks = useContext(FileLinksContext);
  const detailRoots = useMemo(
    () => projects.find((each) => each.id === detailItem?.project)?.roots ?? [],
    [projects, detailItem?.project],
  );
  const detailItemId = detailItem?.id;
  const descriptionFileLinks = useMemo<FileLinks | null>(() => {
    if (!viewLinks || !detailItemId) return viewLinks;
    return {
      ...viewLinks,
      open: (link, how) => {
        setFailure(null);
        const state = store.get();
        const workspaceId = state.workspaces.find(
          (each) => each.focused,
        )?.workspace_id;
        const linkClient = bridge.connection(
          state.activeConnectionId,
          state.connections?.find(
            (each) => each.id === state.activeConnectionId,
          )?.generation ?? null,
        );
        void openDescriptionLink({
          link,
          viewRoot: viewLinks.root,
          roots: detailRoots,
          connectionId: state.activeConnectionId,
          isFile: (absolute) =>
            workspaceId
              ? Promise.resolve(
                  linkClient.call(
                    "file.stat",
                    { workspace_id: workspaceId, path: absolute },
                    15_000,
                  ),
                ).then(isFileStat, () => false)
              : Promise.resolve(false),
          open: (found) => viewLinks.open(found, how),
          openElsewhere: (path, line) =>
            openWorkFileLink(detailItemId, {
              kind: "file",
              path,
              ...(line !== undefined ? { line } : {}),
            }),
        })
          .then((why) => {
            if (why) setFailure(why);
          })
          .catch((cause) =>
            setFailure(cause instanceof Error ? cause.message : String(cause)),
          );
      },
    };
  }, [viewLinks, detailItemId, detailRoots]);
  // The subagents owning the live items shown, and the open one's.
  const ownerSubagentItems = useMemo(() => {
    const owned = items.filter(
      (item) => item.owner?.task && item.state !== "done",
    );
    if (detailItem?.owner?.task && !owned.includes(detailItem))
      owned.push(detailItem);
    return owned;
  }, [items, detailItem]);
  const ownerSubagents = useOwnerSubagents(ownerSubagentItems, enabled);
  // Watching ends when its detail is left (Esc, back, another item); an
  // item that leaves the board while sorted was split or removed: said so.
  useEffect(() => {
    if (!watching) return;
    if (detail !== watching.id) {
      setWatching(null);
      watchSeen.current = false;
      return;
    }
    if (!data) return;
    if (boardItems.some((each) => each.id === watching.id)) {
      watchSeen.current = true;
      return;
    }
    if (!watchSeen.current) return;
    setWatching(null);
    watchSeen.current = false;
    setDetail(null);
    setNotice(
      `"${watching.title}" left the board while being sorted: split into other items, or removed`,
    );
  }, [watching, detail, data, boardItems]);
  /** Another one after this: the form again, the detail left. */
  const addAnother = () => {
    setDetail(null);
    setCompose(null);
    setNotice(null);
    setAdding(true);
  };
  /**
   * The last item marked done, said under the list with Undo: reopened
   * in the state it left, with its ask and answers.
   */
  const [undo, setUndo] = useState<{ label: string; item: WorkItem } | null>(
    null,
  );
  useEffect(() => {
    if (!undo) return;
    const timer = setTimeout(() => setUndo(null), WORK_UNDO_MS);
    return () => clearTimeout(timer);
  }, [undo]);
  const markDone = (item: WorkItem) =>
    void act("done", { item: item.id }).then((ok) => {
      if (ok) setUndo({ label: `Done: "${item.title}"`, item });
    });
  const undoDone = () => {
    if (!undo) return;
    const { item } = undo;
    setUndo(null);
    void act("reopen", {
      item: item.id,
      state: item.state,
      ...(item.ask ? { ask: item.ask } : {}),
      ...(item.answers?.length ? { answers: item.answers } : {}),
    });
  };
  const openDetail = (item: WorkItem, along?: readonly string[]) => {
    setSelected(item.id);
    setDetail(item.id);
    setWalk(along ?? null);
  };
  const closeDetail = () => {
    setDetail(null);
    setCompose(null);
    setWalk(null);
    back();
  };
  const toggleFold = (state: WorkState) =>
    setFolded((current) => {
      const next = new Set(current);
      if (next.has(state)) next.delete(state);
      else next.add(state);
      keepFolded(next);
      return next;
    });
  const placeSelected = (where: "center" | "start" | "end") => {
    if (!selected) return;
    panelRef.current
      ?.querySelector<HTMLElement>(`[data-work-item="${CSS.escape(selected)}"]`)
      ?.closest<HTMLElement>(".mr-reviews-item")
      ?.scrollIntoView({ block: where });
  };

  /** One key in the panel; true when the mode took it. */
  /**
   * The list a card is moved in by the keys: its feature's steps in that
   * feature's lane (By feature), else its column as drawn.
   */
  const orderOf = (item: WorkItem): { ids: string[]; feature?: string } => {
    if (layout === "lanes") {
      const lane = lanes.find((each) =>
        each.byState[item.state].some((step) => step.id === item.id),
      );
      if (lane)
        return {
          ids: lane.byState[item.state].map((each) => each.id),
          ...(lane.feature ? { feature: lane.feature.id } : {}),
        };
    }
    return {
      ids: (places.get(item.state) ?? []).map((place) => place.item.id),
    };
  };
  /**
   * K and J: the card up or down its list (a count moves it as many
   * places), T and G: to its top or bottom. Done keeps its own order.
   */
  const moveByKey = (item: WorkItem, key: "K" | "J" | "T" | "G", count = 1) => {
    const { ids, feature } = orderOf(item);
    if (item.state === "done" && !feature) {
      setNotice("Done keeps the order its items were done in");
      return;
    }
    const at = ids.indexOf(item.id);
    if (at < 0) return;
    const last = ids.length - 1;
    const of = (slot: WorkSlot): WorkSlot =>
      feature ? { ...slot, feature } : slot;
    if ((key === "K" || key === "T") && at === 0) return;
    if ((key === "J" || key === "G") && at === last) return;
    if (key === "K")
      moveTo(item, of({ before: ids[Math.max(0, at - count)]! }));
    else if (key === "J")
      moveTo(item, of({ after: ids[Math.min(last, at + count)]! }));
    else if (key === "T")
      moveTo(item, feature ? of({ before: ids[0]! }) : "top");
    else moveTo(item, feature ? of({ after: ids[last]! }) : "bottom");
  };
  /** Move to top: the card's button and the phone's More. */
  const moveToTop = (item: WorkItem, feature?: string) => {
    if (!feature) return moveByKey(item, "T");
    const first = relationsOf(relations, feature).steps?.[0];
    if (first && first !== item.id) moveTo(item, { before: first, feature });
  };
  const onKey = (event: KeyboardEvent): boolean => {
    if (!enabled) return false;
    const target = event.target instanceof HTMLElement ? event.target : null;
    // A column's handle steps with the arrows, Home and End.
    if (
      target?.classList.contains("work-column-resizer") &&
      /^(Arrow(Left|Right)|Home|End)$/.test(event.key)
    )
      return false;
    const typing = !!target?.closest(
      "input, textarea, select, [contenteditable], .cm-editor",
    );
    if (typing) {
      // The search's tag completions: Tab, the arrows, Enter on one taken.
      if (target === searchRef.current && completions.length) {
        const key = event.ctrlKey ? `C-${event.key}` : event.key;
        if (key === "Tab") return complete(completionAt);
        if (key === "ArrowDown" || key === "C-n") {
          setCompletionAt((at) => (at + 1) % completions.length);
          return true;
        }
        if (key === "ArrowUp" || key === "C-p") {
          setCompletionAt((at) => (at <= 0 ? completions.length : at) - 1);
          return true;
        }
        if (key === "Enter" && completionAt >= 0) return complete(completionAt);
        if (key === "Escape") {
          setCompletionsOff(true);
          setCompletionAt(-1);
          return true;
        }
      }
      // A box keeps its keys; Esc leaves it (the comment editor takes its
      // own Esc: Vim's insert mode ends on it).
      if (event.key === "Escape" && !target?.closest(".cm-editor")) {
        if (target === searchRef.current && query) setQuery("");
        target?.blur?.();
        panelRef.current?.focus({ preventScroll: true });
        return true;
      }
      if (event.key === "Enter" && target === searchRef.current) {
        target?.blur?.();
        panelRef.current?.focus({ preventScroll: true });
        const first = selected ?? nextRow(null, orderedKeys, null, 1);
        if (first) select(first);
        return true;
      }
      return false;
    }
    // The page keys of an item's detail, from out of its list: its list's.
    if (
      detailItem &&
      !adding &&
      event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      /^[dufb]$/.test(event.key) &&
      !target?.closest("[data-work-keys]")
    ) {
      const list = detailListRef.current;
      if (!list) return false;
      list.focus({ preventScroll: true });
      list.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: event.key,
          ctrlKey: true,
          bubbles: true,
          cancelable: true,
        }),
      );
      return true;
    }
    if (event.metaKey || event.ctrlKey || event.altKey) return false;
    if (event.key === "Escape") {
      keyState.current = EMPTY_KEY_STATE;
      if (drag) dragCancel();
      else if (adding) {
        setAdding(false);
        // Opened over an item: back to it (its keys take the focus).
        if (!detail) back();
      } else if (detail) closeDetail();
      else if (focus) focusColumn(null);
      else if (query) setQuery("");
      else if (selected) setSelected(null);
      else return false;
      return true;
    }
    if (adding) return false;
    // The detail's list has the keys when it has the focus (the chat
    // threads' keys, and the detail's own through them).
    if (detailItem && target?.closest("[data-work-keys]")) return false;
    const fed = feedKey(keyState.current, event.key, WORK_KEY_SEQUENCES);
    keyState.current = fed.state;
    if (fed.type === "wait") return true;
    const count = fed.count ?? 1;
    const key = fed.key;
    if (detailItem) {
      const list = detailListRef.current;
      if (
        list &&
        (key === "j" ||
          key === "k" ||
          key === "ArrowDown" ||
          key === "ArrowUp" ||
          key === "gg" ||
          key === "G" ||
          key === "zz" ||
          key === "zt" ||
          key === "zb" ||
          key === "{" ||
          key === "}")
      ) {
        // The keys go to the list, and this one (its count) with them.
        list.focus({ preventScroll: true });
        const typed = [
          ...(fed.count && fed.count > 1 ? String(fed.count) : ""),
          ...(key.startsWith("Arrow") ? [key] : key),
        ];
        for (const each of typed)
          list.dispatchEvent(
            new KeyboardEvent("keydown", { key: each, bubbles: true }),
          );
      } else if (key === "c") setCompose("comment");
      else if (key === "r") setCompose("reply");
      else if (key === "s") stateRef.current?.focus();
      else if (key === "t") tagsRef.current?.focus();
      else if (key === "o") void openOwner(detailItem);
      else if (key === "dd" && detailItem.state !== "done")
        markDone(detailItem);
      else if (key === "a") openAdd();
      else return false;
      return true;
    }
    const current = selectedItem;
    if (
      focus &&
      (key === "h" ||
        key === "l" ||
        key === "ArrowLeft" ||
        key === "ArrowRight" ||
        key === "Tab")
    ) {
      // Focused: the next column is focused in its turn.
      const at = columns.findIndex((column) => column.state === focus);
      const by =
        key === "h" || key === "ArrowLeft" || (key === "Tab" && event.shiftKey)
          ? -count
          : count;
      const next =
        columns[Math.max(0, Math.min(columns.length - 1, at + by))]?.state;
      if (next && next !== focus) focusColumn(next);
    } else if (key === "zf") {
      if (!board) return false;
      focusColumn(
        focus
          ? null
          : (current?.state ??
              columns.find((column) => column.items.length)?.state ??
              columns[0]?.state ??
              null),
      );
    } else if (
      board &&
      (key === "h" ||
        key === "l" ||
        key === "ArrowLeft" ||
        key === "ArrowRight" ||
        key === "Tab")
    ) {
      const next = nextColumn(
        columnKeys,
        selected,
        key === "h" || key === "ArrowLeft" || (key === "Tab" && event.shiftKey)
          ? -count
          : count,
      );
      if (next) select(next);
    } else if (key === "j" || key === "ArrowDown")
      select(nextRow(board ? columnKeys : null, orderedKeys, selected, count));
    else if (key === "k" || key === "ArrowUp")
      select(nextRow(board ? columnKeys : null, orderedKeys, selected, -count));
    else if (key === "gg" || key === "Home") {
      const at = Math.min(orderedKeys.length, count) - 1;
      if (at >= 0) select(orderedKeys[at]!);
    } else if (
      (key === "K" || key === "J" || key === "T" || key === "G") &&
      current
    )
      moveByKey(current, key, count);
    else if (key === "G" || key === "End") {
      const at =
        Math.min(orderedKeys.length, fed.count ?? orderedKeys.length) - 1;
      if (at >= 0) select(orderedKeys[at]!);
    } else if (key === "zz" || key === "zt" || key === "zb")
      placeSelected(key === "zz" ? "center" : key === "zt" ? "start" : "end");
    else if (key === "Enter" || key === "i") {
      if (current) openDetail(current);
      else {
        const first = nextRow(null, orderedKeys, null, 1);
        if (first) select(first);
      }
    } else if (key === "za" || key === "zc" || key === "zo") {
      if (current) toggleFold(current.state);
    } else if (key === "a") openAdd();
    else if (key === "u" && undo) undoDone();
    else if (key === "/") {
      searchRef.current?.focus();
      searchRef.current?.select();
    } else if (key === "r") void reload();
    else if (key === "o" && current) void openOwner(current);
    else if (key === "dd" && current && current.state !== "done")
      markDone(current);
    else if (key === "c" && current) {
      openDetail(current);
      setCompose("comment");
    } else if ((key === "s" || key === "t") && current) {
      pendingFocus.current = key === "s" ? "state" : "tags";
      openDetail(current);
    } else return false;
    return true;
  };

  // :add (:new-item), the inspector's prompt: the form, as a does;
  // :add WORDS starts it with them.
  const addCommand = {
    aliases: [] as string[],
    description:
      "add a work item (a, the + button); :add WORDS starts it with them",
    run: (argument: string) => openAdd(argument || undefined),
  };
  useInspectorCommands(
    enabled
      ? {
          commands: [
            { ...addCommand, name: "add", aliases: ["new-item"] },
            { ...addCommand, name: "new-item" },
          ],
        }
      : null,
  );

  const deployed = data?.deployed;
  const doneRule = useMemo(
    () =>
      workDoneRule(
        projects.find((each) => each.id === scope),
        deployed,
      ),
    [projects, scope, deployed],
  );
  const doneNote = doneRule?.note;
  const inner = adding || !!detailItem;
  // When the workspace has its own filter, the picker names the project.
  const scopeName = !data
    ? null
    : scope === null
      ? projects.length > 1
        ? "All projects"
        : null
      : workspace &&
          ownProject?.id === scope &&
          !(inInspector && workspaceFilter && !inner)
        ? workspace.label
        : projectName(scope);
  const scopeTitle = scope
    ? `${projectName(scope)}${workspace && ownProject?.id === scope ? `: the project of ${workspace.label}` : ""}`
    : "Every project";
  const sameName =
    inInspector &&
    scopeName?.toLowerCase() === workspaceFilter?.label.toLowerCase();
  const meta = (
    <>
      {scopeName && projects.length > 1 ? (
        <WorkProjectPicker
          label={scopeName}
          title={scopeTitle}
          choices={projectChoices}
          scope={scope}
          open={picking}
          onOpenChange={setPicking}
          onChoose={(next) => {
            const coordinator = coordinatorOf(next);
            choose(next, !!coordinator && !coordinator.here);
            setDetail(null);
            setNotice(null);
            void followCoordinator(next);
          }}
          onDone={back}
        />
      ) : scopeName ? (
        <span className="work-scope-name" title={scopeTitle}>
          {scopeName}
        </span>
      ) : null}
      {workspaceFilter && !inner ? (
        workspaceFilter.on ? (
          <button
            type="button"
            className="mr-reviews-chip is-label work-workspace-filter"
            aria-label={`Remove the filter: only the items of ${workspaceFilter.label}`}
            title={`Only the items added from ${workspaceFilter.label} (#${workspaceFilter.tag}): remove to see the whole project`}
            onClick={() => {
              widen(true);
              back();
            }}
          >
            <PanelTop size={12} aria-hidden="true" />
            <span>{sameName ? "This workspace" : workspaceFilter.label}</span>
            <X size={11} aria-hidden="true" />
          </button>
        ) : (
          <button
            type="button"
            className="mr-reviews-chip work-workspace-filter is-off"
            aria-label={`Only ${workspaceFilter.label}`}
            title={`Only the items added from ${workspaceFilter.label} (#${workspaceFilter.tag})`}
            onClick={() => {
              widen(false);
              back();
            }}
          >
            <PanelTop size={12} aria-hidden="true" />
            <span>
              Only {sameName ? "this workspace" : workspaceFilter.label}
            </span>
          </button>
        )
      ) : null}
      {mobile && data && !inInspector ? (
        // A phone's row: the counts alone (For you, open), the words in
        // the tooltip and read out.
        <span
          className="assistant-panel-status work-status is-compact"
          role="status"
          aria-label={status}
          title={status}
        >
          <span className={forYou ? "work-status-you" : undefined}>
            {forYou}
          </span>
          {" | "}
          {openCount}
        </span>
      ) : (
        <span
          className={
            inInspector ? "work-status" : "assistant-panel-status work-status"
          }
          role="status"
        >
          {status}
        </span>
      )}
      <CopyAge
        methods={
          detailItem && !adding
            ? ["bridge.work.board", "bridge.work.threads"]
            : ["bridge.work.board"]
        }
      />
    </>
  );
  /** The list's cards, in order: the one selected, of how many. */
  const cardAt = selected ? orderedKeys.indexOf(selected) + 1 : 0;
  const showsDetail = !!detailItem && !adding;
  /** The list's cards on a phone, from its More: previous and next. */
  const stepCard = useRef<(direction: 1 | -1) => void>(() => {});
  stepCard.current = (direction) =>
    select(
      nextRow(board ? columnKeys : null, orderedKeys, selected, direction),
    );
  const cardTotal = orderedKeys.length;
  const listShown = mobile && !inner && cardTotal > 0;
  /**
   * A phone's Move to top (its More): the item open, else the card
   * selected, first of its column; Done keeps its own order.
   */
  const topTarget = mobile
    ? showsDetail
      ? detailItem
      : !inner
        ? selectedItem
        : null
    : null;
  const canTop = !!topTarget && topTarget.state !== "done";
  const moveTop = useRef<() => void>(() => {});
  moveTop.current = () => {
    if (topTarget) moveToTop(topTarget);
  };
  const more = useMemo<readonly ReviewMenuItem[]>(() => {
    const where = `${cardAt ? `${cardAt} of ` : ""}${cardTotal} cards`;
    const cards: ReviewMenuItem[] = listShown
      ? [
          {
            label: "Previous card",
            hint: "k",
            title: where,
            onSelect: () => stepCard.current(-1),
          },
          {
            label: "Next card",
            hint: "j",
            title: where,
            onSelect: () => stepCard.current(1),
          },
        ]
      : [];
    const order: ReviewMenuItem[] = canTop
      ? [
          {
            label: "Move to top",
            // T in an item's detail is its comments' list.
            ...(showsDetail ? {} : { hint: "T" }),
            title: "First of its column, in your order",
            onSelect: () => moveTop.current(),
          },
        ]
      : [];
    const views: ReviewMenuItem[] =
      mobile && !inner
        ? [
            {
              label:
                layout === "lanes" ? "Steps in their feature" : "By feature",
              title:
                layout === "lanes"
                  ? "The columns again, each step folded in its feature's card"
                  : "One feature at a time, its steps by state",
              onSelect: () =>
                setLayout(layout === "lanes" ? "nested" : "lanes"),
            },
            {
              label: showLinks ? "Hide links" : "Show links",
              title: "Arrows from each item to the items that need it",
              onSelect: () => setShowLinks(!showLinks),
            },
          ]
        : [];
    const sha = doneRule?.sha;
    const done: ReviewMenuItem[] =
      doneRule && !inner
        ? [
            {
              label: doneRule.label,
              title: sha
                ? `${doneRule.note} Click to copy its commit.`
                : doneRule.note,
              disabled: !sha,
              onSelect: () => {
                if (sha) void copyTextWithFeedback(sha);
              },
            },
          ]
        : [];
    const all = [...cards, ...order, ...views, ...done];
    return all.length ? all : NO_MORE;
    // setLayout and setShowLinks keep what they set: only their values count.
  }, [
    canTop,
    showsDetail,
    listShown,
    cardAt,
    cardTotal,
    mobile,
    inner,
    layout,
    showLinks,
    doneRule,
  ]);
  /** Switch workspace: the page's list (a phone's) or its sidebar. */
  const switchWorkspace = useCallback(() => {
    switchedAt.current = Date.now();
    openWorkspaceList();
  }, []);
  /**
   * A phone's item: swiped left or right, the next or previous card of
   * the list it was opened from (its filter, its folded columns), its
   * position shown a moment.
   */
  const swipeKeys =
    walk && detail && walk.includes(detail) ? walk : orderedKeys;
  const detailAt = detail ? swipeKeys.indexOf(detail) : -1;
  const [swipedAt, flashSwipedAt] = useFlash(WORK_SWIPE_AT_MS);
  const swipeRef = useHorizontalSwipe({
    enabled: enabled && mobile && showsDetail && detailAt >= 0,
    onSwipe: (direction) => {
      const next = swipeKeys[detailAt + direction];
      flashSwipedAt();
      if (!next) return;
      // Its detail from its top.
      scrollRef.current[`${next}:body`] = 0;
      setSelected(next);
      setDetail(next);
      setCompose(null);
    },
  });
  /** What the cards and the detail need to draw the items' relations. */
  const relationsView = useMemo<WorkRelationsView>(
    () => ({
      relations,
      byId: itemsById,
      open: (id, along) => {
        setSelected(id);
        setDetail(id);
        setWalk(along ?? null);
        setCompose(null);
      },
      stepsOpen,
      toggleSteps: (id) =>
        setStepsOpen((current) => {
          const next = new Set(current);
          if (next.has(id)) next.delete(id);
          else next.add(id);
          return next;
        }),
    }),
    [relations, itemsById, stepsOpen],
  );
  const arrows = useMemo(
    () => (showLinks ? needArrows(items, relations) : []),
    [showLinks, items, relations],
  );
  /**
   * A card of the board, the lanes or a detail's section; `feature`: it is
   * ordered among that feature's steps (a lane, the detail's Steps).
   */
  const card = (
    item: WorkItem,
    options: {
      dimmed?: boolean;
      walk?: readonly string[];
      remove?: RemoveAction;
      showState?: boolean;
      besides?: string;
      feature?: string;
    } = {},
  ) => (
    <WorkCard
      key={item.id}
      item={item}
      project={item.project === scope ? null : projectName(item.project)}
      selected={item.id === selected}
      drafted={draftItems.has(item.id)}
      queued={queuedItems.get(item.id)}
      dragging={drag?.item.id === item.id}
      dropAt={
        !drag?.slot || drag.slot.feature !== options.feature
          ? null
          : "before" in drag.slot
            ? drag.slot.before === item.id
              ? "before"
              : null
            : drag.slot.after === item.id
              ? "after"
              : null
      }
      {...(options.remove && !options.feature
        ? {}
        : { onDragStart: dragStart(item) })}
      {...((item.state !== "done" || options.feature) &&
      (!options.remove || options.feature)
        ? { onTop: () => moveToTop(item, options.feature) }
        : {})}
      onSelect={() => select(item.id)}
      onOpen={() => openDetail(item, options.walk)}
      onOpenOwner={() => void openOwner(item)}
      ownerSubagent={ownerSubagents.get(item.id)}
      onTag={searchTag}
      onDone={() => markDone(item)}
      mobile={mobile}
      dimmed={!!options.dimmed}
      showState={!!options.showState}
      {...(options.remove ? { remove: options.remove } : {})}
      {...(options.besides ? { besides: options.besides } : {})}
      {...(workReviewBranch(item)
        ? {
            onReview: () => {
              const branch = workReviewBranch(item);
              if (branch) openLink(branch, item.id);
            },
          }
        : {})}
    />
  );
  /** + Add a step of an item: the add form, the item it is part of named. */
  const addStep = (feature: WorkItem) => {
    setDraft(null);
    setAddText(null);
    setStepOf(feature);
    setCompose(null);
    setAddingState(true);
  };
  const relationSections = (item: WorkItem) => (
    <WorkRelationSections
      item={item}
      items={boardItems}
      row={(each, options) =>
        card(each, {
          walk: options.walk,
          showState: true,
          besides: item.id,
          ...(options.remove ? { remove: options.remove } : {}),
          ...(options.feature ? { feature: options.feature } : {}),
        })
      }
      onAddStep={() => addStep(item)}
      onNeed={(needed) =>
        void act("update", {
          item: item.id,
          add_links: [{ kind: "item", id: needed.id }],
        })
      }
      onUnlink={(from, kind, to) =>
        void act("update", {
          item: from,
          remove_links: [{ kind, id: to }],
        })
      }
    />
  );
  const addInToolbar = !mobile && !inner && projectItems.length > 0;
  const addButton = addInToolbar ? (
    <button
      type="button"
      className="board-add"
      title="Add an item (a)"
      onClick={() => openAdd()}
    >
      <Plus size={16} aria-hidden="true" />
      {addHasDraft ? "Continue draft" : "New item"}
    </button>
  ) : (
    <button
      type="button"
      className="assistant-icon-button"
      aria-label={
        addHasDraft ? "Add an item (a): a draft is kept" : "Add an item (a)"
      }
      title={
        addHasDraft
          ? "Add an item (a): what you started writing is kept"
          : "Add an item (a)"
      }
      data-overflow-keep
      aria-pressed={adding}
      onClick={() => openAdd()}
    >
      <Plus size={16} />
      {addHasDraft && <span className="work-draft-dot" aria-hidden="true" />}
    </button>
  );
  const actions = (
    <>
      {mobile && showsDetail ? (
        <button
          type="button"
          className="assistant-icon-button work-head-back"
          data-overflow-keep
          aria-label="Back to the list"
          title="Back to the list (Esc)"
          onClick={closeDetail}
        >
          <ChevronLeft size={16} />
        </button>
      ) : null}
      {mobile && showsDetail ? (
        // The item's threads: its detail draws their control here.
        <span className="work-nav-slot" data-overflow-keep ref={setNavSlot} />
      ) : null}
      {!addInToolbar && addButton}
      {adding ? null : (
        // The page's workspaces (a phone's list over the board, else the
        // sidebar's): one picked shows its own board, from an item too.
        <button
          type="button"
          className="assistant-icon-button work-head-workspaces"
          data-overflow-priority="3"
          aria-label="Switch workspace"
          title="Switch workspace: its board"
          onClick={switchWorkspace}
        >
          <PanelTop size={16} />
        </button>
      )}
      {!inner && !mobile ? (
        <>
          <button
            type="button"
            className="assistant-icon-button"
            aria-label="By feature"
            title={
              layout === "lanes"
                ? "By feature: a row per feature, its steps across the states (click: steps nested in their feature's card)"
                : "By feature: a row per feature, its steps across the states"
            }
            aria-pressed={layout === "lanes"}
            onClick={() => setLayout(layout === "lanes" ? "nested" : "lanes")}
          >
            <Rows3 size={16} />
          </button>
          <button
            type="button"
            className="assistant-icon-button"
            aria-label="Show links"
            title="Show links: arrows from each item to the items that need it"
            aria-pressed={showLinks}
            onClick={() => setShowLinks(!showLinks)}
          >
            <Waypoints size={16} />
          </button>
        </>
      ) : null}
      {mirrorProject ? (
        <button
          type="button"
          className="assistant-icon-button"
          data-overflow-priority="-1"
          aria-label="Mirror to GitHub issues"
          title={`Mirror ${mirrorProject.name}'s items to issues of a private GitHub repository`}
          aria-pressed={mirroring}
          onClick={() => setMirroring(true)}
        >
          <CloudUpload size={16} />
        </button>
      ) : null}
      {mobile ? null : (
        <button
          type="button"
          className="assistant-icon-button"
          data-overflow-priority="2"
          aria-label="Read again (r)"
          title="Read again (r)"
          onClick={() => void reload()}
        >
          <RefreshCw size={16} />
        </button>
      )}
    </>
  );

  /**
   * Show links: the board in an area the arrows are drawn over; hovering
   * a card makes only its own links stand out. Off: the board as it is.
   */
  const linksWrap = (view: ReactNode) =>
    showLinks ? (
      // biome-ignore lint/a11y/noStaticElementInteractions: hover only highlights the arrows
      <div
        className={`work-links-area${board ? " is-board" : ""}`}
        ref={setLinksArea}
        onPointerOver={(event) => {
          const at = (event.target as HTMLElement).closest<HTMLElement>(
            "[data-work-item], [data-work-step], [data-work-lane]",
          );
          setHoveredCard(
            at
              ? (at.dataset.workItem ??
                  at.dataset.workStep ??
                  at.dataset.workLane ??
                  null)
              : null,
          );
        }}
        onPointerLeave={() => setHoveredCard(null)}
      >
        {view}
        <WorkNeedArrows
          container={linksArea}
          arrows={arrows}
          hovered={hoveredCard}
        />
      </div>
    ) : (
      view
    );
  const body = !enabled ? null : (
    <WorkRelationsContext.Provider value={relationsView}>
      {mirroring &&
        mirrorProject &&
        createPortal(
          <WorkMirrorDialog
            key={mirrorProject.id}
            open
            project={mirrorProject.id}
            projectName={mirrorProject.name}
            onClose={() => {
              setMirroring(false);
              back();
            }}
          />,
          document.body,
        )}
      {notice ? (
        <div className="work-notice" role="status">
          <span>{notice}</span>
          <button
            type="button"
            className="ghost"
            onClick={() => setNotice(null)}
          >
            Dismiss
          </button>
        </div>
      ) : null}
      {failure ? (
        <div className="assistant-error" role="alert">
          <span>{failure}</span>
          <button
            type="button"
            className="ghost"
            onClick={() => setFailure(null)}
          >
            Dismiss
          </button>
        </div>
      ) : null}
      {adding && (stepOf?.project ?? addProject) ? (
        <WorkAddForm
          key={stepOf ? `step:${stepOf.id}` : addSeq}
          project={stepOf?.project ?? addProject!}
          {...(addDraft && !stepOf ? { draft: addDraft } : {})}
          {...(stepOf ? { heading: `New step of "${stepOf.title}"` } : {})}
          projectName={projectName(stepOf?.project ?? addProject!)}
          {...(draft
            ? {
                initialText: draft.text,
                owner: draft.ownerName ?? draft.owner,
              }
            : addText
              ? { initialText: addText }
              : {})}
          onCancel={() => {
            setAdding(false);
            // Opened over an item: back to it (its keys take the focus).
            if (!detail) back();
          }}
          // A failure throws: the form says why, until dismissed.
          onAdd={async (params) => {
            setFailure(null);
            const { item } = await workCall<{ item: WorkItem }>(
              "add",
              workAddParams({
                ...params,
                project: stepOf?.project ?? addProject!,
                ...(draft
                  ? {
                      owner: draft.owner,
                      ...(draft.links ? { links: draft.links } : {}),
                    }
                  : {}),
                // A step: part of the item it was added from.
                ...(stepOf
                  ? {
                      links: [
                        ...(draft?.links ?? []),
                        { kind: "part" as const, id: stepOf.id },
                      ],
                    }
                  : {}),
                // Where it was added: that workspace's tag, when it is
                // one of the project's (a chat's: its pane's).
                ...(draft
                  ? { workspace: draftPlace(draft) }
                  : workspace
                    ? {
                        workspace: {
                          connectionId: workspace.connectionId,
                          workspaceId: workspace.workspaceId,
                        },
                      }
                    : {}),
              }),
            );
            // Its detail, until the owner has sorted it (or the user
            // leaves): the owner's title, tags, state and reply show up
            // there as they come.
            watchSeen.current = false;
            setWatching(item);
            setNotice(null);
            setAdding(false);
            setSelected(item.id);
            setDetail(item.id);
          }}
        />
      ) : detailItem ? (
        <>
          {swipedAt && detailAt >= 0 ? (
            <div className="work-swipe-at" role="status">
              <span>
                {detailAt + 1} / {swipeKeys.length}
              </span>
            </div>
          ) : null}
          <FileLinksContext.Provider value={descriptionFileLinks}>
            <WorkDetail
              key={detailItem.id}
              swipeRef={swipeRef}
              item={detailItem}
              project={
                detailItem.project === scope
                  ? null
                  : projectName(detailItem.project)
              }
              doneWhen={workDoneWhen(
                detailItem,
                projects.find((each) => each.id === detailItem.project),
              )}
              compose={compose}
              onCompose={setCompose}
              onComposeDone={() => setCompose(null)}
              onBack={closeDetail}
              onOpenOwner={() => void openOwner(detailItem)}
              ownerSubagent={ownerSubagents.get(detailItem.id)}
              onLink={(link) => openLink(link, detailItem.id)}
              linkNames={linkNames}
              canOpenEffort={!!onOpenEffort}
              onState={(next) =>
                void act("update", { item: detailItem.id, state: next })
              }
              onDone={() => markDone(detailItem)}
              onReopen={() => void act("reopen", { item: detailItem.id })}
              onTags={(next) =>
                void act("update", { item: detailItem.id, tags: next })
              }
              onRemove={() => {
                if (window.confirm(`Delete "${detailItem.title}"?`)) {
                  setDetail(null);
                  void act("remove", { item: detailItem.id });
                }
              }}
              back={back}
              sorting={
                watching?.id === detailItem.id
                  ? {
                      sorter:
                        detailItem.owner?.session ??
                        projects.find((each) => each.id === detailItem.project)
                          ?.coordinator?.session ??
                        null,
                      onAddAnother: addAnother,
                    }
                  : null
              }
              onAdd={() => openAdd()}
              relations={relationSections(detailItem)}
              stateRef={stateRef}
              tagsRef={tagsRef}
              listRef={detailListRef}
              {...(mobile ? { navSlot, headBack: true } : {})}
            />
          </FileLinksContext.Provider>
        </>
      ) : (
        <>
          {data && !items.length ? (
            projectItems.length ? (
              <PanelEmptyState
                icon={Search}
                title="Nothing matches the filter."
                description={
                  query.trim()
                    ? "Try another word, tag or owner."
                    : "This workspace has no items in the current project."
                }
              >
                {query.trim() ? (
                  <button
                    type="button"
                    onClick={() => {
                      setQuery("");
                      setSelected(null);
                      searchRef.current?.focus();
                    }}
                  >
                    Clear search
                  </button>
                ) : workspaceTag ? (
                  <button
                    type="button"
                    onClick={() => {
                      widen(true);
                      back();
                    }}
                  >
                    Show whole project
                  </button>
                ) : null}
              </PanelEmptyState>
            ) : (
              <PanelEmptyState
                icon={ListChecks}
                title="No work items yet"
                description={
                  addProject
                    ? "Track a task or decision here and follow its progress with your agents."
                    : "Choose a workspace with a project to add a work item."
                }
              >
                <button
                  type="button"
                  onClick={() => (addProject ? openAdd() : switchWorkspace())}
                >
                  {addProject
                    ? addHasDraft
                      ? "Continue draft"
                      : "Add work item"
                    : "Choose workspace"}
                </button>
              </PanelEmptyState>
            )
          ) : (
            linksWrap(
              layout === "lanes" ? (
                <WorkLanes
                  lanes={lanes}
                  paged={!board}
                  card={(item, options) => card(item, options)}
                />
              ) : (
                <div
                  className={`${board ? "mr-reviews-board" : "mr-reviews-sections"}${drag ? " is-work-dragging" : ""}`}
                >
                  {drawnColumns.map(({ state, items: inColumn }) => {
                    // A list on a narrow pane leaves empty states out, but a card
                    // being dragged can be dropped in any of them.
                    if (!inColumn.length && !board && !drag) return null;
                    const isFolded = isFoldedColumn(state);
                    const width =
                      board && !focus && !isFolded ? widths[state] : undefined;
                    return (
                      <FoldLane
                        key={state}
                        title={WORK_STATE_TITLE[state]}
                        count={inColumn.length}
                        folded={isFolded}
                        {...(state === "done" && doneNote
                          ? { note: doneNote }
                          : {})}
                        onToggle={() => toggleFold(state)}
                        className={` is-${state}${focus === state ? " is-focused-column" : ""}${width ? " has-width" : ""}${drag?.over === state ? " is-drop-target" : ""}${drag?.item.state === state ? " is-drop-source" : ""}`}
                        data={{ "data-work-column": state }}
                        {...(width
                          ? {
                              style: {
                                "--work-column-width": `${width}px`,
                              } as CSSProperties,
                            }
                          : {})}
                        before={
                          <>
                            {board && !isFolded ? (
                              <button
                                type="button"
                                className="assistant-icon-button work-column-focus"
                                aria-pressed={focus === state}
                                aria-label={
                                  focus === state
                                    ? "Show every column"
                                    : `Focus on ${WORK_STATE_TITLE[state]}`
                                }
                                title={
                                  focus === state
                                    ? "Show every column (zf, Esc)"
                                    : `${WORK_STATE_TITLE[state]} alone, full width (zf)`
                                }
                                onClick={() => {
                                  focusColumn(focus === state ? null : state);
                                  back();
                                }}
                              >
                                {focus === state ? (
                                  <Minimize2 size={12} />
                                ) : (
                                  <Maximize2 size={12} />
                                )}
                              </button>
                            ) : null}
                            {board && !focus && !isFolded ? (
                              <ResizeSeparator
                                className="work-column-resizer"
                                label={`Resize ${WORK_STATE_TITLE[state]}`}
                                title="Drag to resize; double-click to reset"
                                value={width ?? 0}
                                valueMin={WORK_COLUMN_MIN_WIDTH}
                                valueMax={WORK_COLUMN_MAX_WIDTH}
                                {...(width ? { valueNow: width } : {})}
                                at={(clientX, separator) =>
                                  clampWorkColumnWidth(
                                    clientX -
                                      (separator.parentElement?.getBoundingClientRect()
                                        .left ?? 0),
                                  )
                                }
                                step={(key, current, separator) => {
                                  const from =
                                    current ||
                                    separator.parentElement?.getBoundingClientRect()
                                      .width ||
                                    WORK_COLUMN_MIN_WIDTH;
                                  return clampWorkColumnWidth(
                                    key === "Home"
                                      ? WORK_COLUMN_MIN_WIDTH
                                      : key === "End"
                                        ? WORK_COLUMN_MAX_WIDTH
                                        : from +
                                          (key === "ArrowLeft" ? -16 : 16),
                                  );
                                }}
                                onChange={(next) =>
                                  setColumnWidth(state, next, false)
                                }
                                onCommit={(next) =>
                                  setColumnWidth(state, next, true)
                                }
                                onReset={() =>
                                  setColumnWidth(state, null, true)
                                }
                              />
                            ) : null}
                          </>
                        }
                      >
                        <ul
                          className="assistant-task-list"
                          // The user's order: its cards dragged up and down.
                          {...(state === "done"
                            ? {}
                            : { "data-work-order": "" })}
                        >
                          {(places.get(state) ?? []).map(({ item, dimmed }) =>
                            card(item, { dimmed }),
                          )}
                        </ul>
                      </FoldLane>
                    );
                  })}
                </div>
              ),
            )
          )}
          {drag ? (
            <div
              className="work-drag-ghost"
              aria-hidden="true"
              style={{ left: drag.x, top: drag.y }}
            >
              {drag.item.title}
              {drag.over && drag.over !== drag.item.state ? (
                <small>{WORK_STATE_TITLE[drag.over]}</small>
              ) : null}
            </div>
          ) : null}
        </>
      )}
      {undo && !adding ? (
        <BoardUndoToast label={undo.label} onUndo={undoDone} />
      ) : null}
    </WorkRelationsContext.Provider>
  );

  return {
    meta,
    actions,
    addButton: addInToolbar ? addButton : null,
    reload: () => void reload(),
    more,
    query,
    setQuery,
    searchRef,
    completions,
    completionAt,
    complete,
    onSearchFocus: setSearchFocused,
    body,
    inner,
    onKey,
    selected,
    coordinator: isCoordinatorWorkspace(workspace, projects),
  };
}

/**
 * The owner as a chip: its session; a subagent of it shows as one, by its
 * name and status once the session reports it, and opens its chat.
 */
function OwnerChip({
  owner,
  subagent,
  onOpen,
}: {
  owner: NonNullable<WorkItem["owner"]>;
  subagent?: OwnerSubagent;
  onOpen?: () => void;
}) {
  if (!owner.task)
    return (
      <span
        className="mr-reviews-chip is-wait work-owner"
        title={owner.session}
      >
        <Bot size={11} aria-hidden="true" />
        {owner.session}
      </span>
    );
  const found = subagent?.state === "found" ? subagent.task : null;
  const gone = subagent?.state === "gone";
  return (
    <button
      type="button"
      className={`mr-reviews-chip is-wait work-owner is-subagent${gone ? " is-gone" : ""}`}
      title={ownerSubagentTitle(owner, subagent)}
      onClick={(event) => {
        event.stopPropagation();
        onOpen?.();
      }}
    >
      <ForkGlyph />
      <span className="work-owner-name">
        {found ? subagentName(found) : `subagent ${owner.task.slice(0, 8)}`}
      </span>
      {found ? (
        <>
          {" "}
          <SubagentStatus task={found} now={Date.now()} />
        </>
      ) : null}{" "}
      <span className="work-owner-of">of {owner.session}</span>
    </button>
  );
}

/** How an ask was answered on this page: being sent, sent, or not sent. */
export type WorkAnswerState =
  | { phase: "sending" | "sent"; text: string }
  | { phase: "failed"; text: string; error: string };

/**
 * The answers of this page, by item and ask: a card and the item's detail
 * (or a card drawn again by a push) say the same, and a second tap, from
 * either, sends nothing.
 */
const workAnswers = new Map<string, WorkAnswerState>();
const workAnswerListeners = new Set<() => void>();
/** The words of a card's Reply box, kept while the card is drawn again. */
const workReplyBoxes = new Map<string, ThreadBox>();
/** The card's Reply box, among the item's drafts. */
const WORK_ASK_DRAFT = "ask";

function workAnswerKey(item: string, ask: string): string {
  return `${item}\n${ask}`;
}

function setWorkAnswer(key: string, state: WorkAnswerState) {
  workAnswers.set(key, state);
  for (const listener of workAnswerListeners) listener();
}

function subscribeWorkAnswers(listener: () => void): () => void {
  workAnswerListeners.add(listener);
  return () => workAnswerListeners.delete(listener);
}

/** Forgets the page's answers (tests). */
export function resetWorkAnswers() {
  workAnswers.clear();
  workReplyBoxes.clear();
  for (const listener of workAnswerListeners) listener();
}

/**
 * Answers an item's ask once: the user's comment, posted unless an answer
 * to that ask is being sent or was sent already (a double tap, a tap on
 * the card then on the detail). False when it was ignored.
 */
export function answerWorkAsk(
  item: string,
  ask: string,
  text: string,
  id?: string,
  post: (item: string, text: string, id?: string) => Promise<void> = (
    ...args
  ) => postWorkItemComment(...args),
  { reply = false }: { reply?: boolean } = {},
): Promise<boolean> {
  const key = workAnswerKey(item, ask);
  const current = workAnswers.get(key);
  // A tap answers once; a reply in the user's words may follow one.
  if (current?.phase === "sending") return Promise.resolve(false);
  if (current?.phase === "sent" && !reply) return Promise.resolve(false);
  setWorkAnswer(key, { phase: "sending", text });
  return post(item, text, id).then(
    () => {
      setWorkAnswer(key, { phase: "sent", text });
      return true;
    },
    (failure: unknown) => {
      setWorkAnswer(key, {
        phase: "failed",
        text,
        error: failure instanceof Error ? failure.message : String(failure),
      });
      return false;
    },
  );
}

/** The words a status says of an answer: its first line, short. */
function answerWords(text: string): string {
  const line = text.replace(/\s+/g, " ").trim();
  return line.length > 80 ? `${line.slice(0, 79)}...` : line;
}

/**
 * What the user has to do on a For you or Verify item (its `ask`), as a
 * highlighted line that wraps, with its answers as small buttons: a tap
 * posts the answer as the user's comment on the item, which reaches its
 * owner, once (the buttons wait while it is sent, and stay off once it
 * is). Reply opens the comment box right there, for an answer in the
 * user's own words (no "Something else" answer needed): Cmd+Enter or Send
 * posts it the same way, Esc or Cancel puts it away, the card stays
 * closed. Nothing in the other states or without an ask.
 */
export function WorkAsk({
  item,
  className = "",
}: {
  item: Pick<WorkItem, "id" | "state" | "ask" | "answers">;
  className?: string;
}) {
  const asked = workAskOf(item);
  const key = asked ? workAnswerKey(item.id, asked.ask) : "";
  const said = useSyncExternalStore(subscribeWorkAnswers, () =>
    key ? workAnswers.get(key) : undefined,
  );
  const [replying, setReplying] = useState(
    () =>
      !!workReplyBoxes.get(item.id)?.text.trim() ||
      peekReviewDraft(workItemDrafts(item.id), WORK_ASK_DRAFT) !== undefined,
  );
  if (!asked) return null;
  const sending = said?.phase === "sending";
  const answered = said?.phase === "sent";
  const answer = (text: string) => {
    void answerWorkAsk(item.id, asked.ask, text);
  };
  const openReply = () => {
    if (!workReplyBoxes.has(item.id)) workReplyBoxes.set(item.id, { text: "" });
    setReplying(true);
  };
  const closeReply = () => {
    workReplyBoxes.delete(item.id);
    setReplying(false);
  };
  return (
    <AskCard
      ask={asked.ask}
      answers={asked.answers}
      label={item.state === "you" ? "For you: " : "To verify: "}
      chosen={said?.text ?? null}
      sending={sending}
      answered={answered}
      answerTitle={(text) => `Answer "${text}": a comment for the owner`}
      onAnswer={answer}
      reply={
        replying
          ? null
          : {
              label: asked.answers.length ? "Something else" : "Reply",
              title: "Answer in your own words: a comment for the owner",
              onClick: openReply,
            }
      }
      className={`is-${item.state}${className ? ` ${className}` : ""}`}
      attributes={{ "data-work-ask": item.id }}
    >
      {replying ? (
        // The box is the card's, not a way into it: clicks, keys and a
        // drag's press stay in it.
        // biome-ignore lint/a11y/noStaticElementInteractions: keeps its events
        <div
          className="ask-card-reply chat-thread is-draft"
          onClick={(event) => event.stopPropagation()}
          onPointerDown={(event) => event.stopPropagation()}
          onKeyDown={(event) => event.stopPropagation()}
        >
          <ThreadEditor
            placeholder="Your answer, in your own words..."
            kept={workReplyBoxes.get(item.id) ?? { text: "" }}
            draft={workItemDraft(item.id, WORK_ASK_DRAFT)}
            onLeave={() => {}}
            onClose={closeReply}
            onSave={(text, id) =>
              answerWorkAsk(item.id, asked.ask, text, id, undefined, {
                reply: true,
              }).then((sent) => {
                if (sent) closeReply();
              })
            }
          />
        </div>
      ) : null}
      {said ? (
        <small
          className={`ask-card-status${said.phase === "failed" ? " is-error" : ""}`}
          role={said.phase === "failed" ? "alert" : "status"}
        >
          {said.phase === "failed"
            ? `Not sent: ${said.error}`
            : said.phase === "sending"
              ? `Sending: ${answerWords(said.text)}`
              : `Sent: ${answerWords(said.text)}`}
        </small>
      ) : null}
    </AskCard>
  );
}

function WorkCard({
  item,
  project,
  selected,
  drafted = false,
  queued,
  dragging,
  dropAt = null,
  onDragStart,
  onTop,
  onSelect,
  onOpen,
  onOpenOwner,
  ownerSubagent,
  onTag,
  onDone,
  mobile = false,
  dimmed = false,
  showState = false,
  remove,
  besides,
  onReview,
}: {
  item: WorkItem;
  /** Its project's name, when the board shows every project. */
  project: string | null;
  selected: boolean;
  /** A box of it has words not sent yet: "Draft" says so. */
  drafted?: boolean;
  /**
   * Writes on it queued for the desktop (a node page while the desktop is
   * away): "Queued" says so until they are sent, "Not sent" when one
   * waits for the user.
   */
  queued?: { count: number; held: boolean };
  /** Being dragged to another column, or up or down its list. */
  dragging?: boolean;
  /** A card dragged would go right before or after it: the line shows. */
  dropAt?: "before" | "after" | null;
  onDragStart?: (event: ReactPointerEvent<HTMLElement>) => void;
  /** Move to top: first of its column (or of its feature's steps). */
  onTop?: () => void;
  onSelect: () => void;
  onOpen: () => void;
  onOpenOwner: () => void;
  /** The subagent its owner names, as its session reports it. */
  ownerSubagent?: OwnerSubagent;
  /** A tag's chip: the search keeps that tag's items. */
  onTag: (tag: string) => void;
  onDone: () => void;
  /**
   * A phone: Done on every live card, at the end of its last line (no
   * hover to show it); on a desktop, over its corner on hover too.
   */
  mobile?: boolean;
  /** A step shown away from its feature's column: a dimmed copy. */
  dimmed?: boolean;
  /** Its state said on it (a row of a detail's section). */
  showState?: boolean;
  /** Its relation to the item shown removed (a detail's section). */
  remove?: { label: string; run: () => void };
  /** The item whose section shows it: that relation goes unsaid. */
  besides?: string;
  /** Review: its branch's own commits in Changes (it has a branch link). */
  onReview?: () => void;
}) {
  const live = item.state !== "done";
  const branch = workReviewBranch(item);
  const relationsView = useWorkRelationsView();
  const blocked = workBlocked(relationsView, item);
  /** Its part and item links show as their own lines, not as chips. */
  const chipLinks = item.links.filter(
    (link) => link.kind !== "part" && link.kind !== "item",
  );
  return (
    <BoardCard
      selected={selected}
      className={`work-card is-${item.state}${dragging ? " is-dragging" : ""}${dimmed ? " is-copy" : ""}${blocked ? " is-blocked" : ""}${dropAt ? ` is-drop-${dropAt}` : ""}`}
      data={{ "data-work-item": item.id, "data-work-state": item.state }}
      item={onDragStart ? { onPointerDown: onDragStart } : undefined}
      onSelect={onSelect}
      onOpen={onOpen}
      actions={
        selected || (live && !mobile) ? (
          <>
            {selected && item.owner ? (
              <button
                type="button"
                className="assistant-icon-button mr-reviews-action-more"
                aria-label="Open the agent's work (o)"
                title={
                  item.owner.task
                    ? `Open the subagent's work in ${item.owner.session} (o)`
                    : `Open the session ${item.owner.session} (o)`
                }
                onClick={onOpenOwner}
              >
                <Bot size={14} />
              </button>
            ) : null}
            {onTop && !mobile ? (
              <button
                type="button"
                className="assistant-icon-button mr-reviews-action-more work-card-top"
                aria-label="Move to top (T)"
                title="Move to top (T); drag it, or K and J, for another place"
                onClick={(event) => {
                  event.stopPropagation();
                  onTop();
                }}
              >
                <ArrowUpToLine size={14} />
              </button>
            ) : null}
            {live && !mobile ? (
              <button
                type="button"
                className="assistant-icon-button mr-reviews-action-more"
                aria-label="Done (dd)"
                title="Done (dd)"
                onClick={onDone}
              >
                <Check size={14} />
              </button>
            ) : null}
            {remove ? (
              <button
                type="button"
                className="assistant-icon-button mr-reviews-action-more"
                aria-label={remove.label}
                title={remove.label}
                onClick={remove.run}
              >
                <X size={14} />
              </button>
            ) : null}
          </>
        ) : remove ? (
          <button
            type="button"
            className="assistant-icon-button mr-reviews-action-more"
            aria-label={remove.label}
            title={remove.label}
            onClick={remove.run}
          >
            <X size={14} />
          </button>
        ) : null
      }
    >
      <div className="mr-reviews-dense-head">
        <strong>{item.title}</strong>
        <WorkAsk item={item} />
        <span className="mr-reviews-dense-chips" aria-label="Tags and owner">
          {showState ? (
            <span className={`assistant-task-state is-${item.state}`}>
              {WORK_STATE_TITLE[item.state]}
            </span>
          ) : null}
          {blocked ? (
            <span
              className="mr-reviews-chip is-wait work-blocked"
              title="It needs an item not done yet"
            >
              blocked
            </span>
          ) : null}
          {queued ? (
            <span
              className={`mr-reviews-chip is-wait work-queued${queued.held ? " is-held" : ""}`}
              title={
                queued.held
                  ? "A write on it waits for you: open the desktop's status at the top to send it anyway or discard it"
                  : "Written while the desktop was away: sent when it is back"
              }
            >
              {queued.held ? "Not sent" : "Queued"}
              {queued.count > 1 ? ` (${queued.count})` : ""}
            </span>
          ) : null}
          {drafted ? (
            <span
              className="mr-reviews-chip is-wait work-draft"
              title="A comment or reply you started writing is kept: open the item to go on"
            >
              Draft
            </span>
          ) : null}
          {item.questions ? (
            <span
              className="mr-reviews-chip is-wait work-decisions"
              title="Questions on parts of its description still open: answer them in the item"
            >
              {item.questions} question{item.questions === 1 ? "" : "s"} open
            </span>
          ) : null}
          {item.needsTriage ? (
            <span
              className="mr-reviews-chip is-wait work-triage"
              title="Added as free text: its owner gives it a clear title, tags and a state"
            >
              being sorted
            </span>
          ) : null}
          {project ? (
            <span className="mr-reviews-chip is-tree">{project}</span>
          ) : null}
          {item.tags.map((tag) => (
            <button
              key={tag}
              type="button"
              className={`mr-reviews-chip is-label work-tag${isWorkWorkspaceTag(tag) ? " is-workspace" : ""}`}
              title={
                isWorkWorkspaceTag(tag)
                  ? `Added from the workspace ${workTagLabel(tag)}: only its items (#${tag} in the search)`
                  : `Only the items tagged ${tag} (#${tag} in the search)`
              }
              onClick={(event) => {
                event.stopPropagation();
                onTag(tag);
              }}
            >
              {isWorkWorkspaceTag(tag) ? (
                <LayoutGrid size={10} aria-hidden="true" />
              ) : null}
              {workTagLabel(tag)}
            </button>
          ))}
          {item.owner ? (
            <OwnerChip
              owner={item.owner}
              subagent={ownerSubagent}
              onOpen={onOpenOwner}
            />
          ) : null}
        </span>
        <WorkCardRelations item={item} {...(besides ? { besides } : {})} />
      </div>
      <span className="mr-reviews-next">
        {chipLinks.length ? (
          <span
            className="mr-reviews-dense-chips work-link-chips"
            aria-label="Links"
          >
            {summarizeWorkLinks(chipLinks).map((group) => {
              const Icon = WORK_LINK_ICONS[group.kind];
              return (
                <span
                  key={group.kind}
                  className={`mr-reviews-chip is-label work-link-chip is-${group.kind}${group.kind === "deploy" ? " is-good" : ""}`}
                  title={group.title}
                >
                  <Icon size={10} aria-hidden="true" />
                  {group.kind === "file" ? (
                    <span className="work-link-chip-name">{group.label}</span>
                  ) : (
                    group.label
                  )}
                </span>
              );
            })}
          </span>
        ) : null}
        <small className="mr-reviews-dense-meta">
          {ago(
            item.state === "done"
              ? (item.doneAt ?? item.updatedAt)
              : item.updatedAt,
          )}
          {item.by === "agent" ? " (by an agent)" : ""}
        </small>
        {branch && onReview ? (
          <button
            type="button"
            className="work-card-review"
            aria-label={`Review ${branch.name}`}
            title={`Review the commits of ${branch.name} in Changes, against the branch it sits on`}
            onClick={(event) => {
              event.stopPropagation();
              onReview();
            }}
          >
            <FileDiff size={13} aria-hidden="true" />
            Review
          </button>
        ) : null}
        {live && mobile ? (
          <button
            type="button"
            className="work-card-done"
            aria-label="Done (dd)"
            title="Mark it done"
            onClick={(event) => {
              event.stopPropagation();
              onDone();
            }}
          >
            <Check size={14} aria-hidden="true" />
            Done
          </button>
        ) : null}
      </span>
    </BoardCard>
  );
}

/** The branch an item's Review action reviews: its first branch link. */
export function workReviewBranch(item: Pick<WorkItem, "links">) {
  return (
    item.links.find((link): link is WorkBranchLink => link.kind === "branch") ??
    null
  );
}

/**
 * An item's branch as it is now: the branch it sits on in its stack, how
 * many own commits it has (read again while shown, so they follow
 * rebases and the stack's moves), and Review, which opens them in
 * Changes. The commits are listed only once the count is tapped, for
 * this item while it is shown (never remembered).
 */
function WorkBranchCommits({
  item,
  link,
  version,
  onReview,
}: {
  item: string;
  link: WorkBranchLink;
  version: string;
  onReview: () => void;
}) {
  const [open, setOpen] = useState(false);
  const read = useWorkBranch(item, link, version, open);
  const stack = read.state === "ready" ? read.stack : null;
  const count = stack ? stack.count : 0;
  const summary =
    read.state === "loading"
      ? "Reading the branch..."
      : read.state === "failed"
        ? `Cannot read the branch: ${read.message}`
        : !stack
          ? "Not in the item's checkouts"
          : `${count} commit${count === 1 ? "" : "s"} on ${stack.base}`;
  const baseWhy = !stack
    ? undefined
    : stack.baseFrom === "link"
      ? "The branch its link names as its base"
      : stack.baseFrom === "stack"
        ? "The nearest branch below it in its stack"
        : "The repository's default branch";
  return (
    <section
      className="work-branch"
      data-work-branch={link.name}
      aria-label={`Commits of ${link.name}`}
    >
      <div className="work-branch-head">
        <GitBranch size={13} aria-hidden="true" />
        <span className="work-branch-text">
          <strong>{link.name}</strong>
          {stack && count ? (
            <button
              type="button"
              className="work-branch-toggle"
              aria-expanded={open}
              title={`${open ? "Hide" : "Show"} its commits. ${baseWhy}`}
              onClick={() => setOpen((shown) => !shown)}
            >
              {open ? (
                <ChevronDown size={12} aria-hidden="true" />
              ) : (
                <ChevronRight size={12} aria-hidden="true" />
              )}
              <span>{summary}</span>
            </button>
          ) : (
            <small title={baseWhy}>{summary}</small>
          )}
        </span>
        <button
          type="button"
          className="primary work-branch-review"
          title={`Review ${stack ? `${stack.base}..${link.name}` : link.name} in Changes; the review follows the branch`}
          onClick={onReview}
        >
          <FileDiff size={13} aria-hidden="true" /> Review
        </button>
      </div>
      {open && stack && count ? (
        stack.commits ? (
          <ol className="work-branch-commits">
            {stack.commits.map((commit) => (
              <li key={commit.sha}>
                <code title={commit.sha}>{commit.sha.slice(0, 10)}</code>
                <span>{commit.subject}</span>
              </li>
            ))}
            {stack.more ? (
              <li className="is-more">
                <span>
                  and {count - stack.commits.length} more, all in Review
                </span>
              </li>
            ) : null}
          </ol>
        ) : (
          <small className="work-branch-loading">Reading the commits...</small>
        )
      ) : null}
    </section>
  );
}

/** A link chip's icon, by the kind its chip groups. */
const WORK_LINK_ICONS: Record<WorkLinkGroupKind, LucideIcon> = {
  effort: Route,
  pr: GitPullRequest,
  thread: MessageSquare,
  review: FileDiff,
  branch: GitBranch,
  commit: GitCommitHorizontal,
  decision: ListChecks,
  file: FileText,
  part: CornerDownRight,
  item: Link2,
  deploy: Rocket,
  chat: MessageSquareQuote,
};

/** What a link's button does, said on it; null: it does nothing. */
function workLinkAction(link: WorkLink, canOpenEffort: boolean): string | null {
  switch (link.kind) {
    case "review":
      return link.thread ? "Open the thread's review" : "Open the review";
    case "effort":
      return canOpenEffort ? "Open the effort's view" : null;
    case "pr":
      return "Open the request online";
    case "commit":
      return "Review the commit in Changes";
    case "branch":
      return "Review the branch in Changes";
    case "item":
    case "part":
      return "Open that item";
    case "deploy":
      return link.sha === "decision"
        ? null
        : "Review the landed commit in Changes";
    case "decision":
      return null;
    case "file":
      return link.line
        ? `Open the file at line ${link.line} in Files`
        : "Open the file in Files";
    case "chat":
      return link.entry
        ? "Open the message in its session's chat"
        : "Open its session's chat";
  }
}

/**
 * A link in the item's detail: its icon, a label one reads and what it
 * is, the whole row its action (open the effort, the review, the commit,
 * the request online); a commit's sha copied beside.
 */
function WorkLinkRow({
  link,
  names,
  canOpenEffort,
  onOpen,
}: {
  link: WorkLink;
  names: WorkLinkNames;
  canOpenEffort: boolean;
  onOpen: () => void;
}) {
  const { label, detail } = readableWorkLink(link, names);
  const Icon = WORK_LINK_ICONS[workLinkGroupOf(link)];
  const action = workLinkAction(link, canOpenEffort);
  const body = (
    <>
      <Icon size={13} aria-hidden="true" />
      <span className="work-link-text">
        <span className="work-link-label">{label}</span>
        {detail ? <small>{detail}</small> : null}
      </span>
    </>
  );
  return (
    <li className={`work-link-row is-${workLinkGroupOf(link)}`}>
      {action ? (
        <button
          type="button"
          className="work-link-open"
          title={action}
          onClick={onOpen}
        >
          {body}
        </button>
      ) : (
        <span className="work-link-open">{body}</span>
      )}
      {link.kind === "commit" ||
      link.kind === "branch" ||
      (link.kind === "deploy" && link.sha !== "decision") ? (
        <button
          type="button"
          className="assistant-icon-button"
          aria-label={
            link.kind === "branch" ? "Copy the branch's name" : "Copy the sha"
          }
          title={`Copy ${link.kind === "branch" ? link.name : link.sha.slice(0, 10)}`}
          onClick={() =>
            void navigator.clipboard
              ?.writeText(link.kind === "branch" ? link.name : link.sha)
              .catch(() => {})
          }
        >
          <Copy size={13} />
        </button>
      ) : null}
    </li>
  );
}

/** Where the server found a link's commit or branch (link_target). */
export type WorkLinkTarget = { connectionId: string | null; root: string };

/**
 * A commit, branch or landing link of an item, reviewed in Changes: the
 * server finds the checkout that holds it (the link's root, else the
 * project's), the review opens there. Answers the review and its
 * connection, or why it could not (the server's plain words, or another
 * connection to switch to); a failed review open says so itself.
 */
export async function openWorkLinkReview(
  item: string,
  link: Extract<WorkLink, { kind: "commit" | "branch" | "deploy" }>,
  activeConnectionId: string | null,
): Promise<{ sessionId: string; connectionId: string } | string | null> {
  const { target } = await workCall<{ target: WorkLinkTarget }>("link_target", {
    item,
    link,
  });
  if (!activeConnectionId) return "Roamgate is not connected to Herdr";
  if (target.connectionId && target.connectionId !== activeConnectionId)
    return `It is in ${target.root} on ${target.connectionId}: switch to that connection to review it`;
  const { openBranchReview, openCommitReview } = await import("../reviewOpen");
  const sessionId =
    link.kind === "branch"
      ? await openBranchReview(link.name, {
          path: target.root,
          base: link.base,
        })
      : await openCommitReview(link.sha, { path: target.root });
  return sessionId ? { sessionId, connectionId: activeConnectionId } : null;
}

/**
 * A file link of an item, shown in a workspace's Files preview (rendered
 * when it renders, at its line when it names one), as a comment's file
 * link opens: the server says its checkout and connection; on another
 * connection the page switches there first, when it is up. Answers why it
 * could not, or null.
 */
export async function openWorkFileLink(
  item: string,
  link: Extract<WorkLink, { kind: "file" }>,
): Promise<string | null> {
  const { target } = await workCall<{ target: WorkFileTarget }>("link_target", {
    item,
    link,
  });
  const state = store.get();
  const plan = workFileOpen(target, link.line, {
    activeConnectionId: state.activeConnectionId,
    workspaces: state.workspaces,
    connections: state.connections,
    workspacesOf: (id) => state.sessionsByConnectionId[id]?.workspaces ?? null,
  });
  if (typeof plan === "string") return plan;
  let workspaceId = plan.workspaceId;
  if (plan.switching) {
    if (!store.selectConnection(plan.connectionId))
      return `Could not switch to ${plan.connectionId} to open the file`;
    workspaceId ??= await workspacesListed(plan.connectionId).then((listed) =>
      listed ? workFileWorkspace(listed, plan.file) : null,
    );
  }
  if (!workspaceId)
    return `No workspace is open on ${plan.connectionId} to show the file in`;
  const opened = requestFileLinkOpen({
    connectionId: plan.connectionId,
    workspaceId,
    link: plan.link,
    newTab: false,
  });
  return opened ? null : "This page cannot show files";
}

/** A connection just switched to: its workspaces once listed (null: not soon). */
function workspacesListed(
  connectionId: string,
  waitMs = 10_000,
): Promise<readonly WorkFileWorkspace[] | null> {
  return new Promise((resolve) => {
    let stop = () => {};
    const timer = setTimeout(() => {
      stop();
      resolve(null);
    }, waitMs);
    const check = () => {
      const state = store.get();
      if (state.activeConnectionId !== connectionId || !state.workspaces.length)
        return false;
      clearTimeout(timer);
      stop();
      resolve(state.workspaces);
      return true;
    };
    if (!check()) stop = store.subscribe(() => void check());
  });
}

/** How long an added item waits to be sorted before the detail says so. */
export const WORK_SORT_PATIENCE_MS = 2 * 60_000;

/**
 * The detail of an item just added: while its owner (the coordinator)
 * sorts it, says who is giving it a title, tags and a state; after
 * WORK_SORT_PATIENCE_MS with nobody on it, says so plainly instead of
 * waiting on; once sorted, says so (the detail above shows the result,
 * the thread the coordinator's reply). Add another is always there.
 */
export function WorkSortStatus({
  item,
  sorter,
  onAddAnother,
}: {
  item: Pick<WorkItem, "needsTriage" | "owner">;
  sorter: string | null;
  onAddAnother: () => void;
}) {
  const sorting = !!item.needsTriage;
  const [late, setLate] = useState(false);
  useEffect(() => {
    if (!sorting) return;
    setLate(false);
    const timer = setTimeout(() => setLate(true), WORK_SORT_PATIENCE_MS);
    return () => clearTimeout(timer);
  }, [sorting]);
  const phase = !sorting ? "sorted" : late || !sorter ? "unsorted" : "sorting";
  return (
    <div className={`work-sort is-${phase}`} data-work-sort={phase}>
      <p className="work-sort-text" role="status">
        {phase === "sorting" ? (
          <>
            <LoaderCircle
              size={13}
              className="work-sort-spin"
              aria-hidden="true"
            />
            <span>
              Sorting: {sorter} is giving it a title, tags and a state
            </span>
          </>
        ) : phase === "unsorted" ? (
          <>
            <Hand size={13} aria-hidden="true" />
            <span>
              {sorter
                ? "No one has sorted it yet; it stays marked on the board"
                : "The project has no coordinator to sort it; it stays marked on the board"}
            </span>
          </>
        ) : (
          <>
            <Check size={13} aria-hidden="true" />
            <span>
              Sorted
              {item.owner ? ` by ${item.owner.session}` : ""}: its title, tags
              and state are set
            </span>
          </>
        )}
      </p>
      <button type="button" className="ghost" onClick={onAddAnother}>
        <Plus size={13} /> Add another
      </button>
    </div>
  );
}

/**
 * A phone's previous and next card in the board's head, and where it is
 * ("3/12"; "-/12" before the first).
 */
/**
 * An item's detail in the view, as a request's: its title and state, its
 * description (its text when it was added), what one sets (state, tags),
 * its owner (and the agent's work), its project, links and dates, its
 * buttons, then its thread, whose comments go to the owner session. The
 * description and the comments are messages in parts, with the chat
 * threads' keys on the detail (`listRef`: where they are).
 */
function WorkDetail({
  item,
  project,
  doneWhen,
  compose,
  onCompose,
  onComposeDone,
  onBack,
  onOpenOwner,
  ownerSubagent,
  onLink,
  linkNames,
  canOpenEffort,
  onState,
  onDone,
  onReopen,
  onTags,
  onRemove,
  onAdd,
  relations = null,
  back,
  sorting = null,
  stateRef,
  tagsRef,
  listRef,
  navSlot = null,
  headBack = false,
  swipeRef,
}: {
  item: WorkItem;
  project: string | null;
  /** How the item becomes done by itself, when something watches it. */
  doneWhen: string | null;
  compose: "comment" | "reply" | null;
  onCompose: (what: "comment" | "reply") => void;
  onComposeDone: () => void;
  onBack: () => void;
  onOpenOwner: () => void;
  /** The subagent its owner names, as its session reports it. */
  ownerSubagent?: OwnerSubagent;
  onLink: (link: WorkLink) => void;
  /** What names its links better than their ids. */
  linkNames: WorkLinkNames;
  /** An effort link opens the effort's view. */
  canOpenEffort: boolean;
  onState: (state: WorkState) => void;
  onDone: () => void;
  onReopen: () => void;
  onTags: (tags: string[]) => void;
  onRemove: () => void;
  /** a: the add form, over the detail (shown again on Cancel). */
  onAdd: () => void;
  /** Its steps, what it needs and what needs it. */
  relations?: ReactNode;
  back: () => void;
  /**
   * The item was just added: who sorts it (its owner, else the project's
   * coordinator), and Add another.
   */
  sorting?: { sorter: string | null; onAddAnother: () => void } | null;
  stateRef: RefObject<HTMLSelectElement | null>;
  tagsRef: RefObject<HTMLInputElement | null>;
  listRef: RefObject<HTMLDivElement | null>;
  /**
   * A phone's head: the comments' control (open count, previous / next
   * unresolved, the list, unresolved only) is drawn there, Back too
   * (`headBack`: no Back row here).
   */
  navSlot?: HTMLElement | null;
  headBack?: boolean;
  /** Where a swipe goes to the list's next or previous item. */
  swipeRef?: (element: HTMLElement | null) => void;
}) {
  const api = useWorkItemThreads(item.id);
  const relationsView = useWorkRelationsView();
  /** Its issue, when its project is mirrored to GitHub. */
  const issue = useMirroredIssue(item.project, item.id);
  const description = useMemo(
    () => workDescriptionOf(api.threads, item),
    [api.threads, item],
  );
  const owner = item.owner;
  /** Its part and item links: in its relations' sections, not here. */
  const links = item.links.filter(
    (link) => link.kind !== "part" && link.kind !== "item",
  );
  /** Its branches, each with its commits as they are now and Review. */
  const branchLinks = item.links.filter(
    (link): link is WorkBranchLink => link.kind === "branch",
  );
  /** A box closed: the keys go back to the detail. */
  const leave = useCallback(
    () => listRef.current?.focus({ preventScroll: true }),
    [listRef],
  );
  const nav = useWorkItemKeys({
    api,
    description,
    getList: () => listRef.current,
    fallback: (key) => {
      if (key === "c") onCompose("comment");
      else if (key === "r") onCompose("reply");
      else if (key === "s") stateRef.current?.focus();
      else if (key === "t") tagsRef.current?.focus();
      else if (key === "o") onOpenOwner();
      else if (key === "dd") {
        if (item.state !== "done") onDone();
      } else if (key === "a") onAdd();
      else return false;
      return true;
    },
  });
  const setList = useCallback(
    (element: HTMLDivElement | null) => {
      listRef.current = element;
      swipeRef?.(element);
    },
    [listRef, swipeRef],
  );
  // The keys are the detail's as it opens.
  useEffect(() => {
    listRef.current?.focus({ preventScroll: true });
  }, [listRef]);
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: the keys' list
    <div
      className="work-detail-keys"
      data-work-keys=""
      tabIndex={-1}
      ref={setList}
    >
      {navSlot
        ? createPortal(<WorkThreadsStatus api={api} nav={nav} />, navSlot)
        : null}
      {headBack ? null : (
        <div className="assistant-section-heading work-detail-head">
          <button type="button" className="ghost" onClick={onBack}>
            <ChevronLeft size={13} /> Back
          </button>
          {navSlot ? null : <WorkThreadsStatus api={api} nav={nav} />}
        </div>
      )}
      {api.panelOpen ? (
        <WorkThreadsPanel
          api={api}
          nav={nav}
          description={description}
          onLeave={leave}
        />
      ) : null}
      <section
        className="assistant-task-overview mr-reviews-detail work-detail"
        data-work-detail={item.id}
      >
        <div className="assistant-task-heading">
          <h3>{item.title}</h3>
          <span className={`assistant-task-state is-${item.state}`}>
            {WORK_STATE_TITLE[item.state]}
          </span>
        </div>
        {relationsView ? (
          <WorkProgress item={item} view={relationsView} />
        ) : null}
        {sorting ? (
          <WorkSortStatus
            item={item}
            sorter={sorting.sorter}
            onAddAnother={sorting.onAddAnother}
          />
        ) : null}
        <WorkAsk item={item} className="is-detail" />
        {branchLinks.map((link) => (
          <WorkBranchCommits
            key={`${item.id}:${link.root ?? ""}:${link.name}`}
            item={item.id}
            link={link}
            version={item.updatedAt}
            onReview={() => onLink(link)}
          />
        ))}
        {description ? (
          <WorkDescription
            api={api}
            item={item.id}
            thread={description}
            onLeave={leave}
          />
        ) : null}
        {relations}
        <dl className="assistant-task-metadata">
          <div>
            <dt>State</dt>
            <dd>
              <select
                ref={stateRef}
                aria-label="State (s)"
                value={item.state}
                onChange={(event) => {
                  onState(event.target.value as WorkState);
                  back();
                }}
              >
                {WORK_STATES.map((state) => (
                  <option key={state} value={state}>
                    {WORK_STATE_TITLE[state]}
                  </option>
                ))}
              </select>
            </dd>
          </div>
          <div>
            <dt>Tags</dt>
            <dd>
              <input
                ref={tagsRef}
                aria-label="Tags (t)"
                placeholder="tags, space separated"
                defaultValue={item.tags.join(" ")}
                onKeyDown={(event) => {
                  if (event.key !== "Enter") return;
                  event.preventDefault();
                  onTags(
                    event.currentTarget.value.split(/[\s,]+/).filter(Boolean),
                  );
                  back();
                }}
                onBlur={(event) => {
                  const next = event.currentTarget.value
                    .split(/[\s,]+/)
                    .filter(Boolean);
                  if (next.join(" ") !== item.tags.join(" ")) onTags(next);
                }}
              />
            </dd>
          </div>
          <div>
            <dt>Owner</dt>
            <dd className="mr-reviews-own">
              {owner ? (
                <>
                  <OwnerChip
                    owner={owner}
                    subagent={ownerSubagent}
                    onOpen={onOpenOwner}
                  />
                  <button
                    type="button"
                    className="ghost"
                    title={
                      owner.task
                        ? `Open the subagent's chat in ${owner.session} (o)`
                        : `Open the session ${owner.session} (o)`
                    }
                    onClick={onOpenOwner}
                  >
                    {owner.task
                      ? "Open the subagent's chat"
                      : "Open the session"}
                  </button>
                  {owner.task ? (
                    <span className="work-owner-detail">
                      {ownerSubagent?.state === "found"
                        ? subagentTaskLine(ownerSubagent.task)
                        : ownerSubagent?.state === "gone"
                          ? `No longer in ${owner.session}'s tasks: its chat opens only while the session has it.`
                          : `A subagent of ${owner.session}.`}
                    </span>
                  ) : null}
                </>
              ) : (
                "nobody yet"
              )}
            </dd>
          </div>
          {project ? (
            <div>
              <dt>Project</dt>
              <dd>{project}</dd>
            </div>
          ) : null}
          {issue ? (
            <div>
              <dt>GitHub</dt>
              <dd>
                <a href={issue.url} target="_blank" rel="noreferrer noopener">
                  Issue #{issue.number}
                </a>
              </dd>
            </div>
          ) : null}
          {links.length ? (
            <div>
              <dt>Links</dt>
              <dd>
                <ul className="work-link-list">
                  {links.map((link) => (
                    <WorkLinkRow
                      key={`${link.kind}:${describeWorkLink(link)}`}
                      link={link}
                      names={linkNames}
                      canOpenEffort={canOpenEffort}
                      onOpen={() => onLink(link)}
                    />
                  ))}
                </ul>
              </dd>
            </div>
          ) : null}
          {doneWhen ? (
            <div>
              <dt>Done when</dt>
              <dd className="work-done-when">{doneWhen}</dd>
            </div>
          ) : null}
          <div>
            <dt>Added</dt>
            <dd>{formatUiDateTime(item.createdAt)}</dd>
          </div>
          <div>
            <dt>Updated</dt>
            <dd>
              {formatUiDateTime(item.updatedAt)}
              {item.by === "agent" ? " by an agent" : ""}
            </dd>
          </div>
          {item.doneAt ? (
            <div>
              <dt>Done</dt>
              <dd>{formatUiDateTime(item.doneAt)}</dd>
            </div>
          ) : null}
        </dl>
        <div className="assistant-task-buttons">
          {item.state === "done" ? (
            <button type="button" className="ghost" onClick={onReopen}>
              Reopen
            </button>
          ) : (
            <button type="button" className="primary" onClick={onDone}>
              Done (dd)
            </button>
          )}
          {owner ? (
            <button
              type="button"
              className="ghost"
              title="The owner's pane, and its subagent's task (o)"
              onClick={onOpenOwner}
            >
              <Bot size={13} />{" "}
              {owner.task ? "The agent's work" : "Its session"}
            </button>
          ) : null}
          <button
            type="button"
            className="ghost danger-text"
            onClick={onRemove}
          >
            Delete
          </button>
        </div>
      </section>
      <section className="work-detail-threads" aria-label="Comments">
        <WorkItemThreads
          item={item.id}
          api={api}
          description={description}
          compose={compose}
          onComposeDone={onComposeDone}
          onLeave={leave}
        />
      </section>
    </div>
  );
}

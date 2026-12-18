import { ActivityPanel } from "./ActivityPanel";
import { VIEW_TABS } from "./workspaceViews";
import {
  ChevronDown,
  Ellipsis,
  GitFork,
  Maximize2,
  Minimize2,
  X,
} from "lucide-react";
import {
  Suspense,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import type {
  ReviewHead,
  ReviewSnapshot,
  ReviewThread,
  ReviewThreadKind,
} from "../../../shared/review";
import type { ConnectionClient } from "../api";
import { connectionClientScopeKey } from "../useConnectionClient";
import { sameRoot, trimRoot } from "../filesystemPaths";
import { roamgateLocalStorage, subscribeLocalStorage } from "../browserStorage";
import {
  type NewReviewAnnotation,
  type ReviewAnnotation,
  reviewAgentPanes,
} from "../annotations";
import { lazyWithReload, preloadableLazy } from "../lazyWithReload";
import { useSystemBack } from "../systemBack";
import {
  INSPECTOR_VIEW_NAMES,
  inspectorViewNamed,
  isTypingTarget,
} from "../inspectorCommands";
import { useZenEscape, useZenMode } from "../useZenMode";
import { resetKeyMachines, useKeyMachine } from "../keyMachine";
import { store, useStoreSelector } from "../store";
import {
  InspectorCommandsContext,
  InspectorViewContext,
} from "../useInspectorCommands";
import { inspectorSettingCommands } from "../inspectorSettings";
import {
  shortcutLabel,
  shortcutMatches,
  shortcutTitle,
  useShortcutPreferences,
} from "../shortcutPreferences";
import type { GitDiffEntry, Pane, Workspace } from "../types";
import {
  DEFAULT_INSPECTOR_NAVIGATION_RATIO,
  inspectorNavigationRatioAtPosition,
  preferencesStorageKey,
  readInspectorPreferences,
  resourceOwnerKey,
  resourceStateKey,
  writeInspectorNavigationRatio,
  readResourceFileTabs,
  writeResourceFileTabs,
  closeResourceFileTab,
  pinResourceFileTab,
  type InspectorDock,
  type InspectorSplitView,
  type InspectorView,
  isBoardInspectorView,
  type WorkspaceInspectorState,
} from "../workspaceResource";
import { fileLinkAt } from "../reviewFileLinks";
import { AgentHistoryDrawer } from "./AgentHistoryDrawer";
import { paneHasAgentHistory } from "./agentSession";
import { FileLinksContext, type FileLinks } from "./ReviewNoteBody";
import {
  type ActiveDiffSelection,
  DiffViewerPanel,
  type DiffViewerPanelHandle,
  type DiffViewerPanelProps,
  orderByStatus,
} from "./DiffViewerPanel";
import { FileExplorerPanel } from "./FileExplorerDialog";
import {
  type ActiveFilePreviewSelection,
  FilePreviewContent,
} from "./FilePreviewContent";
import { FilePreviewTabs } from "./FilePreviewTabs";
import {
  FileSplitView,
  splitShortcut,
  useFilePathCompletion,
  useFileSplit,
} from "./FileSplitView";
import { type FileSplitActions, fileSplitCommands } from "../fileSplitCommands";
import { otherFileSplitSide } from "../fileSplit";
import {
  focusContentOnArrival,
  inspectorViewContent,
  watchTabSteps,
} from "./contentFocus";
import { workspaceInspectorLayout } from "./workspaceInspectorLayout";
import { PullRequestCard } from "./PullRequestCard";
import { InspectorSplitResizer } from "./InspectorSplitResizer";
import { useInspectorCommandFrame } from "./useInspectorCommandFrame";
import {
  fileViewerCommandOf,
  pressedFileViewerCommand,
} from "../fileViewerShortcuts";
import {
  FILES_LEADER_BINDINGS,
  leaderSequence,
  useLeaderKey,
} from "../leaderKey";
import type { FinderOpen } from "../fileFinder";
import { FileFinder, useCheckoutPaths } from "./FileFinder";
import {
  ChangesFrameButtons,
  changesFrameCommands,
  ReviewOnlyEnd,
  useChangesTreeHidden,
  useStoredFlag,
} from "./changesFrame";
import { useLiveClient } from "../useReloadOnReconnect";
import { ZenDock } from "./ZenIsland";
import {
  ChangesScopeBar,
  type ChangesRecentReview,
  changesReviewShortLabel,
  shownAgo,
  workspaceReviewLabel,
  useChangesRepos,
  useChangesSeries,
  useWorkspaceRepoDirs,
} from "./ChangesScopeBar";
import type { CompareRefs } from "../compareRefs";
import { openCompareReview } from "../reviewOpen";
import { useReviewFileMarks } from "../useReviewFileMarks";
import {
  lastChangesRepo,
  rememberChangesRepo,
  repoResourceKey,
} from "../changesRepo";
import { type ChangesScope, stepTarget, WORKING_SCOPE } from "../changesReview";
import type { GitDiffSummaryMode } from "../gitDiffSummaryStore";
import { loadedReviewConnections, reviewCall, useReviewState } from "../review";
import {
  liveWorkspaceReviews,
  readWorkspaceReviews,
  reviewPinKey,
  withoutReview,
  withShownReview,
  writeWorkspaceReviews,
} from "../reviewPins";
import type { ReviewActivity } from "../../../shared/review";
import { ReviewMenu, type ReviewMenuItem } from "./ReviewMenu";
import {
  InspectorHeaderControls,
  InspectorHeaderSlotContext,
} from "./inspectorHeaderSlot";
import { useLayoutPreferences } from "../layoutPreferences";
import { workBadgeTitle } from "../workBadge";
import "./WorkspaceInspectorHost.css";

const DiffContentView = lazyWithReload("diff-content-view", () =>
  import("./DiffContentView").then((module) => ({
    default: module.DiffContentView,
  })),
);
/**
 * The Work and Reviews tabs' board, loaded when first shown, or ahead when
 * the page is asked for it as it starts (preloadInspectorBoard).
 */
const InspectorBoard = preloadableLazy("mr-reviews", () =>
  import("./InspectorBoard").then((module) => ({
    default: module.InspectorBoard,
  })),
);

/** Loads the board ahead: it then shows without waiting for its code. */
export function preloadInspectorBoard(): Promise<void> {
  return InspectorBoard.preload();
}
const GitCommitHistory = lazyWithReload("git-commit-history", () =>
  import("./GitCommitHistory").then((module) => ({
    default: module.GitCommitHistory,
  })),
);

function changedCount(workspace?: Workspace) {
  const status = workspace?.worktree?.git_status;
  return status
    ? status.staged + status.unstaged + status.untracked + status.conflicted
    : 0;
}

function checkoutLabel(workspace?: Workspace) {
  if (!workspace) return "Unavailable checkout";
  return (
    workspace.worktree?.git_status?.branch ||
    workspace.worktree?.repo_name ||
    workspace.label ||
    workspace.workspace_id
  );
}

const INSPECTOR_RESOURCE_HORIZONTAL_PADDING = 16;
const VIEW_NOTES: Record<InspectorView, string> = {
  files: "the checkout's files",
  changes: "the working tree's changes",
  commits: "the commit history",
  history: "the agent's history",
  work: "the Work board: your work items by state",
  reviews: "the reviews inbox: merge and pull requests",
  activity: "activity across workspaces and hours to report",
};
const FILES_TREE_HIDDEN_KEY = "inspectorFilesTreeHidden";
/** How long Changes waits, at most, for a review being opened. */
const REVIEW_OPENING_MS = 10_000;

/** No threads given: the review's files read from none. */
const NO_FEEDBACK_THREADS: readonly ReviewThread[] = [];

/**
 * Files' Review: the file (absolute or relative) and line Changes' cursor
 * goes to; `at` tells requests apart.
 */
export type ChangesGoTo = {
  path?: string;
  line?: number;
  scope?: GitDiffSummaryMode;
  /**
   * A review shown as Changes' scope (a range or compare opened by name,
   * an older step): its session.
   */
  review?: string;
  /** The repository to show ("": the workspace's own). */
  root?: string;
  /**
   * Of a repository the workspace does not hold (its workspace gone, an
   * agent's review without one): shown here, marked "from elsewhere".
   */
  elsewhere?: boolean;
  /** Commits' Review this commit: that commit in the Branch scope. */
  commit?: string;
  at: number;
};

/** A repository as a go-to names it: "" for the checkout's own. */
function rootArg(root: string, ownRoot: string | undefined): string {
  const trimmed = trimRoot(root);
  return trimmed === ownRoot ? "" : trimmed;
}

/** A diff entry's path (from the checkout) and a path Files gave. */
export function sameDiffPath(entryPath: string, path: string): boolean {
  const relative = entryPath.replace(/^\.?\//, "");
  return (
    path === entryPath || path === relative || path.endsWith(`/${relative}`)
  );
}

/**
 * A review shown as the scope, named by its title; one titled by its range
 * of shas (an agent's, Review this commit) as what it shows instead.
 */
function shownReviewName(snapshot: ReviewHead): string {
  const { title, target } = snapshot.session;
  return target.kind === "range" &&
    !target.compare &&
    title === `${target.base}..${target.head}`
    ? workspaceReviewLabel(snapshot)
    : title;
}

export function WorkspaceInspectorHost({
  state,
  onReady,
  visible,
  workspace,
  historyPane,
  fileSelection,
  onSelectFileTab,
  previewRequestRef,
  diffSelection,
  connectionClient: givenClient,
  onFileSelectionChange,
  onDiffSelectionChange,
  onOpenDiffFile,
  annotations,
  feedbackThreads,
  onCreateAnnotation,
  onAddReviewImage,
  onShowInReview,
  onReviewCommit,
  onReviewGone,
  onFocusAgentPane,
  reviewGoTo = null,
  reviewOpening = null,
  onReanchorFileAnnotations,
  onReanchorDiffAnnotations,
  onEditAnnotation,
  onOpenDocument,
  onRefreshFile,
  onViewChange,
  onDockChange,
  onExpandedChange,
  onClose,
  onCloseReview,
  onShowReviews,
  onBack,
  workForYou = 0,
  workForYouAll = workForYou,
  onStepAside,
}: {
  state: WorkspaceInspectorState;
  onReady?: () => void;
  visible: boolean;
  workspace?: Workspace;
  historyPane?: Pane;
  fileSelection: ActiveFilePreviewSelection;
  onSelectFileTab: (path: string) => void;
  previewRequestRef: React.MutableRefObject<number>;
  diffSelection: ActiveDiffSelection;
  connectionClient: ConnectionClient;
  onFileSelectionChange: Parameters<
    typeof FileExplorerPanel
  >[0]["onPreviewChange"];
  onDiffSelectionChange: DiffViewerPanelProps["onSelectionChange"];
  onOpenDocument: (path: string, fragment?: string) => void;
  onRefreshFile: () => void;
  /**
   * A changed file in Files: at a line, rendered (the review's Open);
   * `root`, the repository its path is in when Changes shows another one
   * than the checkout's; `newTab`, in a tab of its own (a comment's link
   * middle-clicked).
   */
  onOpenDiffFile: (
    entry: ActiveDiffSelection["entry"],
    at?: {
      line?: number;
      rendered?: boolean;
      root?: string;
      newTab?: boolean;
      lspVersionNote?: string;
    },
  ) => void;
  annotations: readonly ReviewAnnotation[];
  /** The threads the annotations written as comments are, by their id. */
  feedbackThreads?: readonly ReviewThread[];
  /** `root`: the repository the comment is on, when not the checkout's. */
  onCreateAnnotation: (
    input: NewReviewAnnotation,
    capture?: { root?: string; kind?: ReviewThreadKind },
  ) => void;
  /**
   * Stores an image pasted in the review's comment box in Changes; `root`:
   * the repository shown.
   */
  onAddReviewImage?: (file: File, root?: string) => Promise<string>;
  /** Shows a file of a checkout (absolute path) in its code review. */
  onShowInReview?: (path: string, line?: number) => void;
  /** Where Changes' cursor goes (Files' Review, the toggle). */
  reviewGoTo?: ChangesGoTo | null;
  /**
   * A review being opened here (the toggle, an agent's): when it was
   * asked. Changes shows no diff until a go-to as late is applied, so the
   * scope shown before (the worktree's files) is never drawn first.
   */
  reviewOpening?: number | null;
  /** Commits' Review this commit. */
  onReviewCommit?: (sha: string) => void;
  /**
   * A review shown in Changes whose code is gone from its checkout: it is
   * no longer the one the toggle shows (its pin let go).
   */
  onReviewGone?: (sessionId: string) => void;
  /** The review's agent menu: Go to the agent's pane, the review kept. */
  onFocusAgentPane?: (paneId: string) => void;
  onReanchorFileAnnotations: (path: string, text: string) => void;
  onReanchorDiffAnnotations: (
    path: string,
    kind: GitDiffEntry["kind"],
    patch: string,
  ) => void;
  onEditAnnotation: (id: string) => void;
  onViewChange: (view: InspectorView) => void;
  onDockChange: (dock: InspectorDock) => void;
  onExpandedChange: (expanded: boolean) => void;
  onClose: () => void;
  /**
   * The review in Changes closed (`:q`, Esc with nothing else to leave):
   * as the review toggle closes it; absent, `:q` closes the inspector.
   */
  onCloseReview?: (how: "command" | "escape") => void;
  /** `:reviews` in Changes: the board's Local reviews. */
  onShowReviews?: () => void;
  onBack: () => void;
  /**
   * The Work items waiting on the user on the board the workspace shows
   * (its project and subprojects): the Work tab's badge.
   */
  workForYou?: number;
  /** The Work items waiting on the user on every board: its tooltip says so. */
  workForYouAll?: number;
  /**
   * The board opened a session, a workspace or a review: the inspector,
   * filling the window or a phone's screen, steps aside (hidden, the focus
   * left where that went).
   */
  onStepAside?: () => void;
}) {
  const { mobile } = useLayoutPreferences();
  // Its views load again once the connection is back.
  const connectionClient = useLiveClient(givenClient);
  const hostRef = useRef<HTMLElement | null>(null);
  /** The Work tab's badge in words: here, and on every board. */
  const workTitle = workBadgeTitle({ here: workForYou, all: workForYouAll });
  const [fileTabs, setFileTabs] = useState(() =>
    readResourceFileTabs(roamgateLocalStorage, state.scope),
  );
  /*
   * The fuzzy finder (`<leader>e`, `:findfile`) or the open files'
   * switcher (`<leader>b`, `:buffers`), with where the focus was.
   */
  const [fileFinder, setFileFinder] = useState<{
    kind: "files" | "buffers";
    from: HTMLElement | null;
  } | null>(null);
  /** The files shown lately here, most recent first: the finder's first. */
  const [recentFiles, setRecentFiles] = useState<string[]>([]);
  useEffect(() => {
    const path = fileSelection.entry?.path;
    if (!path) return;
    setRecentFiles((current) =>
      current[0] === path
        ? current
        : [path, ...current.filter((each) => each !== path)].slice(0, 50),
    );
  }, [fileSelection.entry?.path]);
  useLayoutEffect(() => {
    setFileTabs(readResourceFileTabs(roamgateLocalStorage, state.scope));
  }, [fileSelection.entry?.path, state.scope]);
  // A scope can first open on Changes or History. Restore its active file when
  // entering Files, without requiring another explorer selection.
  useEffect(() => {
    if (state.view === "files" && !fileSelection.entry && fileTabs.activePath)
      onSelectFileTab(fileTabs.activePath);
  }, [state.view, fileSelection.entry, fileTabs.activePath, onSelectFileTab]);
  const onCloseFileTab = (path: string, directory = false) => {
    const current = readResourceFileTabs(roamgateLocalStorage, state.scope);
    const tabs = closeResourceFileTab(current, path, directory);
    writeResourceFileTabs(roamgateLocalStorage, state.scope, tabs);
    setFileTabs(tabs);
    if (current.activePath === tabs.activePath) return;
    previewRequestRef.current += 1;
    if (tabs.activePath) onSelectFileTab(tabs.activePath);
    else
      onFileSelectionChange?.({
        entry: null,
        preview: null,
        loading: false,
        error: null,
      });
  };
  const onPinFileTab = (path: string) => {
    const current = readResourceFileTabs(roamgateLocalStorage, state.scope);
    // A file double-clicked before it has loaded is not its tab yet: it
    // gets a permanent tab of its own, the one its load then shows.
    const tabs = pinResourceFileTab(current, path);
    if (tabs === current) return;
    writeResourceFileTabs(roamgateLocalStorage, state.scope, tabs);
    setFileTabs(tabs);
  };

  useLayoutEffect(() => {
    onReady?.();
  }, [onReady]);
  /*
   * Arriving in a view gives the keys to its content (contentFocus): a view
   * shown (a tab, a phone's view switcher, the view restored), a file
   * opened in Files, the inspector's tab focused by a shortcut or a command.
   */
  const arrivalViewRef = useRef(state.view);
  arrivalViewRef.current = state.view;
  const fileShownRef = useRef(false);
  fileShownRef.current = !!fileSelection.entry || !!fileTabs.activePath;
  const arrivalRef = useRef<(() => void) | null>(null);
  const arriveInView = () => {
    arrivalRef.current?.();
    arrivalRef.current = focusContentOnArrival({
      document,
      scope: () => hostRef.current,
      target: () =>
        hostRef.current
          ? inspectorViewContent(hostRef.current, arrivalViewRef.current, {
              file: fileShownRef.current,
            })
          : null,
      requestFrame: (callback) => requestAnimationFrame(callback),
      cancelFrame: (id) => cancelAnimationFrame(id),
      now: () => performance.now(),
    });
  };
  /** A file picked in Changes' tree: the keys go on to its diff. */
  const arriveFromChangesTree = () => {
    const active = document.activeElement;
    if (
      !active ||
      active === document.body ||
      active.closest(
        ".inspector-changes-resource .workspace-inspector-navigation",
      )
    )
      arriveInView();
  };
  const arriveInViewRef = useRef(arriveInView);
  arriveInViewRef.current = arriveInView;
  useEffect(() => {
    watchTabSteps(document);
    return () => arrivalRef.current?.();
  }, []);
  const fileArrival =
    state.view === "files"
      ? [
          fileSelection.entry?.path,
          fileSelection.fragment,
          fileSelection.line,
          fileSelection.rendered,
        ].join("\n")
      : "";
  useEffect(() => {
    if (visible && state.open) arriveInViewRef.current();
  }, [visible, state.open, state.view, fileArrival]);
  const filesTabRef = useRef<HTMLButtonElement | null>(null);
  const changesTabRef = useRef<HTMLButtonElement | null>(null);
  const commitsTabRef = useRef<HTMLButtonElement | null>(null);
  const historyTabRef = useRef<HTMLButtonElement | null>(null);
  const workTabRef = useRef<HTMLButtonElement | null>(null);
  const reviewsTabRef = useRef<HTMLButtonElement | null>(null);
  const activityTabRef = useRef<HTMLButtonElement | null>(null);
  const diffViewerRef = useRef<DiffViewerPanelHandle | null>(null);
  const splitId = useId();
  const [hostWidth, setHostWidth] = useState(0);
  const [fileDiffState, setFileDiffState] = useState<{
    resourceKey: string;
    entries: GitDiffEntry[];
  }>(() => ({ resourceKey: "", entries: [] }));
  /** The file tree beside a previewed file, hidden by `:files` or its button. */
  const [filesTreeHidden, toggleFilesTree] = useStoredFlag(
    FILES_TREE_HIDDEN_KEY,
  );
  /** Changes' tree beside the diff, hidden by `:files`. */
  const [changesTreeHidden, toggleChangesTree] = useChangesTreeHidden();
  /** Review only in Changes (`:only`): the diff alone, Esc brings all back. */
  const [changesOnly, toggleChangesOnly] = useZenMode();
  useZenEscape(changesOnly, toggleChangesOnly);
  /** The files in the tree's groups when Changes is the review. */
  const resourceKey = resourceOwnerKey(state.scope);
  /*
   * The repository Changes shows: the workspace's own, or another of its
   * repositories picked in the scope line (p, ( and )); the review toggle
   * shows the last one again.
   */
  const [changesRepo, setChangesRepo] = useState<{
    key: string;
    root: string | undefined;
  }>(() => ({
    key: resourceKey,
    root: lastChangesRepo(resourceKey) || undefined,
  }));
  const changesRoot =
    changesRepo.key === resourceKey
      ? changesRepo.root
      : lastChangesRepo(resourceKey) || undefined;
  const ownRootRef = useRef<{ key: string; root?: string }>({
    key: resourceKey,
  });
  if (ownRootRef.current.key !== resourceKey)
    ownRootRef.current = { key: resourceKey };
  if (!changesRoot && diffSelection.root)
    ownRootRef.current.root = diffSelection.root;
  const ownRoot =
    ownRootRef.current.root ??
    (state.scope.kind === "worktree" ? state.scope.checkoutPath : undefined);
  const shownRoot = changesRoot ?? ownRoot;
  /** Its comments only: another repository's threads of a same path stay off. */
  const changesRepoShown = useMemo(
    () =>
      shownRoot
        ? { root: shownRoot, own: !changesRoot || changesRoot === ownRoot }
        : undefined,
    [changesRoot, ownRoot, shownRoot],
  );
  /**
   * One review across Files and Changes: the review's files and
   * ticks in Files' tree and preview; an Other file picked in Changes' tree.
   */
  const reviewFiles = useReviewFileMarks({
    client: connectionClient,
    workspaceId: workspace?.workspace_id,
    resourceKey,
    threads: feedbackThreads ?? NO_FEEDBACK_THREADS,
    enabled: !!workspace,
  });
  const [otherFileGoTo, setOtherFileGoTo] = useState<{
    path: string;
    at: number;
  } | null>(null);
  /** The workspace's agent panes: the review's agent when none is bound. */
  const allPanes = useStoreSelector((current) => current.panes);
  const agentPanes = useMemo(
    () =>
      reviewAgentPanes(allPanes, workspace?.workspace_id ?? "").map((pane) => ({
        paneId: pane.pane_id,
        agent: pane.agent ?? "agent",
      })),
    [allPanes, workspace?.workspace_id],
  );
  const repoDirs = useWorkspaceRepoDirs(workspace?.workspace_id ?? "");
  const changesRepos = useChangesRepos(
    connectionClient.connectionId,
    workspace?.workspace_id ?? "",
    ownRoot,
    visible && state.open && state.view === "changes",
    repoDirs,
  );
  /**
   * The keys to Changes' diff; with `frames`, to the one drawn anew (another
   * repository's), within that many frames.
   */
  const focusChangesDiff = (frames = 1) => {
    const query = () =>
      hostRef.current?.querySelector<HTMLElement>(
        ".inspector-changes-resource .diff-content-view[data-review-cursor]",
      );
    const before = frames > 1 ? query() : null;
    let left = frames;
    const step = () => {
      const diff = query();
      if (diff && diff !== before) diff.focus({ preventScroll: true });
      else if (--left > 0) requestAnimationFrame(step);
      else
        (
          diff ??
          hostRef.current?.querySelector<HTMLElement>(
            ".inspector-changes-resource .diff-content-view",
          )
        )?.focus({ preventScroll: true });
    };
    requestAnimationFrame(step);
  };
  const pickChangesRepo = (root: string) => {
    const other = root && root !== ownRoot ? root : undefined;
    // The diff is drawn again for the repository: the keys stay on it.
    const active = document.activeElement;
    if (
      active === document.body ||
      !!active?.closest(
        ".inspector-changes-resource, [data-radix-popper-content-wrapper]",
      )
    )
      focusChangesDiff(180);
    rememberChangesRepo(resourceKey, other);
    setChangesRepo({ key: resourceKey, root: other });
    // A review of another repository is not shown under this one's name:
    // the picked repository's own scope is (a go-to to a review of it sets
    // that review once the repository is shown).
    setShownReview((shown) => {
      const review = shown ? reviewSessionsRef.current.get(shown) : undefined;
      return review && !sameRoot(review.session.root, other ?? ownRoot ?? "")
        ? null
        : shown;
    });
  };
  const pickChangesRepoRef = useRef(pickChangesRepo);
  pickChangesRepoRef.current = pickChangesRepo;
  // A repository with only uncommitted work shows its Working scope.
  const series = useChangesSeries({
    repos: changesRepos,
    shownRoot,
    onPick: (root, worktree) => {
      if (!worktree) {
        pickChangesRepo(root);
        return;
      }
      setPendingGoTo({
        root: rootArg(root, ownRoot),
        scope: "working",
        at: Date.now(),
      });
    },
  });
  const repoPickerOpen = series.pickerOpen;
  const setRepoPickerOpen = series.setPickerOpen;
  /**
   * The workspace's reviews in this browser (reviewPins.ts): the one
   * shown, back after a reload or a server restart, and those opened here
   * lately, offered by the scope picker.
   */
  const reviewsKey = reviewPinKey(connectionClient.connectionId, resourceKey);
  const [workspaceReviews, setWorkspaceReviews] = useState(() =>
    readWorkspaceReviews(reviewsKey),
  );
  /**
   * A review shown as Changes' scope (a range or compare opened by name,
   * an older step), until a scope is picked.
   */
  const [shownReview, setShownReview] = useState<string | null>(
    () => workspaceReviews.shown,
  );
  /** The review last shown as the scope: a scope that fails offers it back. */
  const [leftReview, setLeftReview] = useState<string | null>(null);
  useEffect(() => {
    if (shownReview) setLeftReview(shownReview);
  }, [shownReview]);
  /** A repository the workspace does not hold, shown from elsewhere. */
  const [elsewhereRoot, setElsewhereRoot] = useState<string | null>(null);
  const { summaries: reviewSessions } = useReviewState();
  const reviewSessionsRef = useRef(reviewSessions);
  reviewSessionsRef.current = reviewSessions;
  const shownReviewSnapshot = shownReview
    ? reviewSessions.get(shownReview)
    : undefined;
  /*
   * The review shown and the repository named are one: a review of another
   * of the workspace's repositories (picked in the scope picker, the one
   * shown back after a reload) shows that repository, never under another's
   * name with the other's tree, commits and threads.
   */
  const shownReviewRoot = shownReviewSnapshot?.session.root;
  useEffect(() => {
    if (!shownReviewRoot || !shownRoot || sameRoot(shownReviewRoot, shownRoot))
      return;
    pickChangesRepoRef.current(rootArg(shownReviewRoot, ownRoot));
  }, [shownReviewRoot, shownRoot, ownRoot]);
  /*
   * A changed file opens in Files from its own repository: the shown
   * review's, or the one picked in the scope line, which need not be the
   * workspace's checkout (a review of another repository shown here).
   */
  const shownFilesRoot = shownReviewSnapshot?.session.root ?? changesRoot;
  const diffFileRoot =
    shownFilesRoot &&
    !sameRoot(shownFilesRoot, workspace?.worktree?.checkout_path ?? "")
      ? shownFilesRoot
      : undefined;
  const openDiffFile = useCallback(
    (
      entry: ActiveDiffSelection["entry"],
      at?: { line?: number; rendered?: boolean; lspVersionNote?: string },
    ) =>
      onOpenDiffFile(entry, diffFileRoot ? { ...at, root: diffFileRoot } : at),
    [onOpenDiffFile, diffFileRoot],
  );
  /*
   * The files comments link to (ReviewNoteBody) open in Files: from the
   * repository the comment's review is on, else the one the view shows
   * (Changes' review's, or the checkout); by their absolute path, from any
   * of those.
   */
  const workspaceCheckout = workspace?.worktree?.checkout_path;
  const previewRoot = fileSelection.preview?.root;
  const fileLinks = useMemo<FileLinks>(() => {
    const viewRoot =
      (state.view === "changes" ? shownFilesRoot : undefined) ??
      workspaceCheckout ??
      previewRoot;
    return {
      ...(viewRoot ? { root: viewRoot } : {}),
      checkouts: [shownFilesRoot, workspaceCheckout, previewRoot].filter(
        (each): each is string => !!each,
      ),
      open: (link, how) =>
        onOpenDiffFile(
          {
            path: link.path,
            kind: "unstaged",
            status: "M",
            additions: 0,
            deletions: 0,
          } as GitDiffEntry,
          fileLinkAt(link, how),
        ),
    };
  }, [
    state.view,
    shownFilesRoot,
    workspaceCheckout,
    previewRoot,
    onOpenDiffFile,
  ]);
  /** The review's view Changes shows when not the scope's own files. */
  const [viewTree, setViewTree] = useState<{
    label: string;
    entries: readonly GitDiffEntry[];
    title?: string;
  } | null>(null);
  // The review shown is remembered first of the workspace's, named as its
  // commit once read; the workspace's own scope, as none.
  const shownTitle = shownReview ? viewTree?.title : undefined;
  useEffect(() => {
    setWorkspaceReviews((value) => {
      const next = withShownReview(value, shownReview, Date.now(), shownTitle);
      writeWorkspaceReviews(reviewsKey, next);
      return next;
    });
  }, [reviewsKey, shownReview, shownTitle]);
  /**
   * Reviews whose code is gone from their checkout (review.activity, read
   * once Changes shows with reviews remembered; a review shown found gone).
   */
  const [goneReviews, setGoneReviews] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const rememberedCount = workspaceReviews.reviews.length;
  const activityRead = useRef(false);
  const changesInView = visible && state.open && state.view === "changes";
  useEffect(() => {
    if (!changesInView || !rememberedCount || activityRead.current) return;
    activityRead.current = true;
    void reviewCall<{ activity: ReviewActivity[] }>(
      connectionClient.connectionId,
      "review.activity",
    ).then(
      ({ activity }) => {
        const gone = activity.filter((each) => each.gone);
        if (gone.length)
          setGoneReviews(
            (known) =>
              new Set([...known, ...gone.map((each) => each.sessionId)]),
          );
      },
      () => {},
    );
  }, [changesInView, rememberedCount, connectionClient.connectionId]);
  // Obsolete reviews forgotten as they are found: discarded, gone, their
  // request merged or closed, idle with no thread. One with open threads
  // stays, outdated; the one shown, gone, gives Changes its own scope back.
  const recentStanding = useMemo(
    () =>
      liveWorkspaceReviews(workspaceReviews, reviewSessions, {
        loaded: loadedReviewConnections().has(connectionClient.connectionId),
        gone: goneReviews,
        now: Date.now(),
      }),
    [workspaceReviews, reviewSessions, goneReviews, connectionClient],
  );
  useEffect(() => {
    const { value } = recentStanding;
    if (value === workspaceReviews) return;
    if (workspaceReviews.shown && !value.shown) {
      setShownReview(null);
      store.notify({
        kind: "info",
        message: "The review Changes showed is gone: back on its own scope",
        autoDismissMs: 4000,
      });
    }
    setWorkspaceReviews(value);
    writeWorkspaceReviews(reviewsKey, value);
  }, [recentStanding, workspaceReviews, reviewsKey]);
  /** The scope picker's other reviews: the latest first. */
  const recentReviews = useMemo<ChangesRecentReview[]>(() => {
    const now = Date.now();
    return recentStanding.value.reviews
      .filter((each) => each.id !== shownReview)
      .map((each) => ({
        id: each.id,
        label: workspaceReviewLabel(reviewSessions.get(each.id), each.label),
        when: shownAgo(each.at, now),
        ...(recentStanding.outdated.has(each.id) ? { outdated: true } : {}),
      }));
  }, [recentStanding, shownReview, reviewSessions]);
  const [viewGoTo, setViewGoTo] = useState<{
    path: string;
    at: number;
  } | null>(null);
  /** A view's key: drawn anew for another client, checkout or branch. */
  const workspaceScopeKey = (each: Workspace) =>
    connectionClientScopeKey(
      connectionClient,
      connectionClient.serverRuntimeGeneration,
      contentResourceKey,
      each.workspace_id,
      each.worktree?.checkout_path,
      each.cwd,
      each.worktree?.git_status?.branch,
    );
  /** The workspace's pull or merge request, as a compact card. */
  const requestCard = (each: Workspace) => (
    <PullRequestCard
      key={workspaceScopeKey(each)}
      client={connectionClient}
      workspaceId={each.workspace_id}
      branch={each.worktree?.git_status?.branch}
      compact
      onRequest={setCardRequest}
    />
  );
  const changesScopeBar = () => (
    <ChangesScopeBar
      repos={changesRepos}
      root={shownRoot}
      repoName={diffSelection.repoName ?? workspace?.worktree?.repo_name}
      mode={diffSelection.scopeMode ?? "working"}
      branch={diffSelection.branch ?? workspace?.worktree?.git_status?.branch}
      base={diffSelection.scopeBase}
      baseBranch={diffSelection.baseBranch ?? ""}
      baseBranches={diffSelection.baseBranches ?? []}
      commits={diffSelection.commits}
      files={diffSelection.entries.length}
      untracked={diffSelection.untracked}
      pickerOpen={repoPickerOpen}
      onPickerOpen={setRepoPickerOpen}
      onPickRepo={series.pick}
      elsewhere={!!elsewhereRoot && elsewhereRoot === shownRoot}
      {...(workspace &&
      !changesOnly &&
      // The checkout's request, over the checkout's own review only: never
      // the workspace's pull request over another repository's review.
      (!changesRoot || changesRoot === ownRoot) &&
      !(elsewhereRoot && elsewhereRoot === shownRoot) &&
      (!shownReviewSnapshot ||
        !ownRoot ||
        shownReviewSnapshot.session.root === ownRoot)
        ? {
            request: (
              <span className="changes-request-chip">
                {requestCard(workspace)}
              </span>
            ),
          }
        : {})}
      {...(shownReviewSnapshot
        ? {
            review: {
              // A review of one commit: named as its commit, not SHA^..SHA.
              label: viewTree?.title ?? shownReviewName(shownReviewSnapshot),
              files: viewTree?.entries.length,
              short: changesReviewShortLabel(shownReviewSnapshot.mergeRequest),
            },
          }
        : {})}
      reviews={recentReviews}
      onReview={(sessionId) =>
        setPendingGoTo({ review: sessionId, at: Date.now() })
      }
      {...(workspace
        ? {
            loadRefs: () =>
              connectionClient.call("git.refs", {
                workspace_id: workspace.workspace_id,
                ...(shownRoot && shownRoot !== ownRoot
                  ? { root: shownRoot }
                  : {}),
              }) as Promise<CompareRefs>,
            onCompare: (head: string, base: string | undefined) =>
              void openCompareReview(head, base, {
                workspaceId: workspace.workspace_id,
                ...(shownRoot ? { path: shownRoot } : {}),
              }).then((sessionId) => {
                if (sessionId)
                  setPendingGoTo({ review: sessionId, at: Date.now() });
              }),
          }
        : {})}
      onScope={(mode) => {
        setShownReview(null);
        diffViewerRef.current?.showScope(mode);
      }}
      onBase={(branch) => {
        setShownReview(null);
        diffViewerRef.current?.showBase(branch);
      }}
      onDone={() => focusChangesDiff()}
    />
  );
  /**
   * The Local / GitLab switch: the merge request's review
   * shown as Changes' review scope, on its repository; back, the checkout's
   * branch review.
   */
  /** The request the card shows, its remote as chosen there. */
  const [cardRequest, setCardRequest] = useState<string | null>(null);
  const forgeHost = useMemo(
    () => ({
      ...(cardRequest ? { requestUrl: cardRequest } : {}),
      onShowReview: (snapshot: ReviewSnapshot) => {
        const same = sameRoot(snapshot.session.root, shownRoot ?? "");
        setPendingGoTo({
          review: snapshot.session.id,
          ...(same ? {} : { root: rootArg(snapshot.session.root, ownRoot) }),
          at: Date.now(),
        });
      },
      onOpenLocal: (root: string) => {
        setPendingGoTo({
          scope: "branch-main",
          root: rootArg(root, ownRoot),
          at: Date.now(),
        });
      },
    }),
    [ownRoot, shownRoot, cardRequest],
  );
  const contentResourceKey = repoResourceKey(
    resourceStateKey(state.scope),
    changesRoot,
  );
  // Files' Review: that file's entry picked in the tree.
  const lastGoTo = useRef(0);
  const [pendingGoTo, setPendingGoTo] = useState<typeof reviewGoTo>(null);
  /** The latest go-to whose scope is shown. */
  const [appliedGoTo, setAppliedGoTo] = useState(0);
  // A review being opened: no diff till its scope is shown (at most a few
  // seconds, should the go-to never come; drawn again then).
  const [, setOpeningExpired] = useState(0);
  const openingLeft =
    reviewOpening === null
      ? 0
      : REVIEW_OPENING_MS - (Date.now() - reviewOpening);
  useEffect(() => {
    if (openingLeft <= 0) return;
    const timer = window.setTimeout(
      () => setOpeningExpired((count) => count + 1),
      openingLeft,
    );
    return () => window.clearTimeout(timer);
  }, [openingLeft]);
  const opening =
    reviewOpening !== null && openingLeft > 0 && appliedGoTo < reviewOpening;
  useEffect(() => {
    if (!reviewGoTo || reviewGoTo.at === lastGoTo.current) return;
    if (Date.now() - reviewGoTo.at > 10_000) return;
    lastGoTo.current = reviewGoTo.at;
    setPendingGoTo(reviewGoTo);
  }, [reviewGoTo]);
  useEffect(() => {
    if (!pendingGoTo) return;
    if (pendingGoTo.root !== undefined)
      setElsewhereRoot(
        pendingGoTo.elsewhere && pendingGoTo.root ? pendingGoTo.root : null,
      );
    if (
      pendingGoTo.root !== undefined &&
      (pendingGoTo.root || ownRoot) !== shownRoot
    ) {
      pickChangesRepoRef.current(pendingGoTo.root);
      return;
    }
    if (pendingGoTo.review !== undefined) setShownReview(pendingGoTo.review);
    else if (pendingGoTo.scope) {
      setShownReview(null);
      diffViewerRef.current?.showScope(pendingGoTo.scope);
    }
    setAppliedGoTo(pendingGoTo.at);
    if (pendingGoTo.commit)
      setShowCommit({ sha: pendingGoTo.commit, at: pendingGoTo.at });
    const path = pendingGoTo.path;
    if (path === undefined) {
      setPendingGoTo(null);
      return;
    }
    const target = diffSelection.entries.find((entry) =>
      sameDiffPath(entry.path, path),
    );
    if (!target) {
      if (diffSelection.summaryLoading) return;
      store.notify({
        kind: "info",
        message: "This file has no change: it is not in Changes",
        autoDismissMs: 3000,
      });
      setPendingGoTo(null);
      return;
    }
    diffViewerRef.current?.selectWorkingEntry(target);
    setPendingGoTo(null);
  }, [
    pendingGoTo,
    diffSelection.entries,
    diffSelection.summaryLoading,
    shownRoot,
    ownRoot,
  ]);
  /** Review this commit: the commit the Branch scope's bar shows. */
  const [showCommit, setShowCommit] = useState<{
    sha: string;
    at: number;
  } | null>(null);
  /**
   * A commit the Branch scope does not hold (older than the branch, on
   * another one): its own review, `SHA^..SHA`, shown as Changes' scope.
   */
  const reviewCommitApart = useCallback(
    (sha: string) => {
      void import("../reviewOpen").then(async ({ openCommitReview }) => {
        // Of the repository shown, whose commits the bar steps through.
        const sessionId = await openCommitReview(sha, {
          workspaceId: workspace?.workspace_id,
          ...(shownRoot ? { path: shownRoot } : {}),
        });
        if (sessionId) setPendingGoTo({ review: sessionId, at: Date.now() });
      });
    },
    [workspace?.workspace_id, shownRoot],
  );
  /**
   * The review shown cannot be read, its code gone from the checkout: no
   * longer pinned; one with no thread goes, Changes back on its own
   * scope (its threads keep one shown, with Retry). It stays in Reviews.
   */
  const reviewGone = useCallback(
    (sessionId: string, message: string) => {
      onReviewGone?.(sessionId);
      const snapshot = reviewSessions.get(sessionId);
      setGoneReviews((known) =>
        known.has(sessionId) ? known : new Set([...known, sessionId]),
      );
      if (snapshot?.counts.threads) return;
      setWorkspaceReviews((value) => {
        const next = withoutReview(value, sessionId);
        writeWorkspaceReviews(reviewsKey, next);
        return next;
      });
      setShownReview((shown) => (shown === sessionId ? null : shown));
      setLeftReview((left) => (left === sessionId ? null : left));
      store.notify({
        kind: "info",
        message: `${snapshot?.session.title ?? "This review"}: nothing to show`,
        detail: `${message.replace(/^Cannot load the diff: /, "")}. It stays in Reviews.`,
      });
    },
    [onReviewGone, reviewSessions, reviewsKey],
  );
  /** The review the scope shown is: a read-only binding. */
  const changesScope = useMemo<ChangesScope>(
    () =>
      shownReview
        ? { kind: "review", sessionId: shownReview }
        : diffSelection.scopeMode === "branch-main"
          ? {
              kind: "branch",
              ...(diffSelection.pickedBase
                ? { base: diffSelection.pickedBase }
                : diffSelection.scopeBase
                  ? { automaticBase: diffSelection.scopeBase }
                  : {}),
            }
          : diffSelection.scopeMode === "last-step" && diffSelection.step
            ? { kind: "step", step: diffSelection.step }
            : WORKING_SCOPE,
    [
      shownReview,
      diffSelection.scopeMode,
      diffSelection.pickedBase,
      diffSelection.scopeBase,
      diffSelection.step,
    ],
  );
  const shownDiffEntries = useMemo(
    () => orderByStatus(diffSelection.entries),
    [diffSelection.entries],
  );
  const [drillInByView, setDrillInByView] = useState<
    Record<InspectorView, boolean>
  >(() => ({
    files:
      state.view === "files" &&
      state.initialDirectory === undefined &&
      !!fileSelection.entry,
    changes: false,
    commits: false,
    history: false,
    work: false,
    reviews: false,
    activity: false,
  }));
  const [commitsVisitedKey, setCommitsVisitedKey] = useState("");
  useEffect(() => {
    if (state.view === "commits") setCommitsVisitedKey(contentResourceKey);
  }, [contentResourceKey, state.view]);
  const fileDiffEntries =
    fileDiffState.resourceKey === contentResourceKey
      ? fileDiffState.entries
      : [];
  const setFileDiffEntries = useCallback(
    (entries: GitDiffEntry[]) =>
      setFileDiffState({ resourceKey: contentResourceKey, entries }),
    [contentResourceKey],
  );
  const [navigationPreferences, setNavigationPreferences] = useState(() =>
    readInspectorPreferences(roamgateLocalStorage, state.scope),
  );
  useShortcutPreferences();
  const defaultNavigationRatio = state.expanded
    ? inspectorNavigationRatioAtPosition(
        300,
        hostWidth - INSPECTOR_RESOURCE_HORIZONTAL_PADDING,
      )
    : DEFAULT_INSPECTOR_NAVIGATION_RATIO;
  const navigationRatios = {
    files: state.expanded
      ? (navigationPreferences.expandedNavigationRatios.files ??
        defaultNavigationRatio)
      : navigationPreferences.filesNavigationRatio,
    changes: state.expanded
      ? (navigationPreferences.expandedNavigationRatios.changes ??
        defaultNavigationRatio)
      : navigationPreferences.changesNavigationRatio,
  };
  const { compact, splitEnabled } = workspaceInspectorLayout(hostWidth);
  // The navigation/detail split is draggable whenever both panes fit side by
  // side, not only in the expanded layout, so docked inspectors can resize
  // the Files/Changes list too.
  const navigationIds = {
    files: `${splitId}-files-navigation`,
    changes: `${splitId}-changes-navigation`,
  };
  const detailIds = {
    files: `${splitId}-files-detail`,
    changes: `${splitId}-changes-detail`,
  };

  const setNavigationRatio = (view: InspectorSplitView, ratio: number) => {
    setNavigationPreferences((current) =>
      state.expanded
        ? {
            ...current,
            expandedNavigationRatios: {
              ...current.expandedNavigationRatios,
              [view]: ratio,
            },
          }
        : {
            ...current,
            [view === "files"
              ? "filesNavigationRatio"
              : "changesNavigationRatio"]: ratio,
          },
    );
  };
  const commitNavigationRatio = (view: InspectorSplitView, ratio: number) => {
    writeInspectorNavigationRatio(
      roamgateLocalStorage,
      state.scope,
      view,
      ratio,
      state.expanded,
    );
  };
  const splitStyle = (view: InspectorSplitView) =>
    ({
      "--workspace-inspector-navigation-width": `${navigationRatios[view] * 100}%`,
    }) as CSSProperties;
  const changeCount = changedCount(workspace);
  const historyAvailable = paneHasAgentHistory(historyPane);
  const repoName =
    workspace?.worktree?.repo_name || workspace?.label || "Workspace";
  const checkout = checkoutLabel(workspace);
  // Changes' diff: a file of its scope, or of the review's view (a
  // branch, commit or range review lists its own files).
  const changesDetail = !!diffSelection.entry || !!viewTree?.entries.length;
  const detailAvailable =
    state.view === "files"
      ? !!fileSelection.entry
      : state.view === "changes"
        ? changesDetail
        : false;
  const hasDetail = detailAvailable && drillInByView[state.view];
  // Compact layouts show the tree or the file, never both.
  const treeHideable = !compact && !!fileSelection.entry;
  const changesTreeHideable = !compact;
  /*
   * The Files view split in two (FileSplitView): the file shown and a
   * second side; its button, `:split` / `:vsplit`, its shortcuts, the
   * tree's Open beside, Ctrl/Cmd-click on a link and a file dropped.
   */
  const fileSplit = useFileSplit(
    state.scope,
    fileSelection.entry?.path ?? null,
    onOpenDocument,
  );
  const fileSplitRef = useRef(fileSplit);
  fileSplitRef.current = fileSplit;
  const completeSplitPath = useFilePathCompletion(
    workspace?.workspace_id,
    connectionClient,
  );
  /** Splits (or not) and focuses the new side, as Vim does. */
  const toggleFileSplit = () => {
    const opening = !fileSplit.state.open;
    fileSplit.toggle();
    if (opening) fileSplit.focusSide("secondary");
  };
  /** A file on the split's other side; a phone shows the file view. */
  const openBeside = (path: string) => {
    setDrillInByView((current) => ({ ...current, files: true }));
    fileSplit.open({ path, focus: "secondary" });
    fileSplit.focusSide("secondary");
  };
  const fileSplitActions: FileSplitActions = {
    split: (orientation, path) => {
      const named = path.trim();
      setDrillInByView((current) => ({ ...current, files: true }));
      if (named) fileSplit.open({ path: named, orientation });
      else if (fileSplit.state.open) fileSplit.setOrientation(orientation);
      else fileSplit.open({ orientation });
      fileSplit.focusSide("secondary");
    },
    only: () => fileSplit.close(otherFileSplitSide(fileSplit.state.focus)),
    close: () => fileSplit.close(fileSplit.state.focus),
    swap: fileSplit.swap,
    other: () => fileSplit.focusSide(),
  };
  const fileSplitShown = state.view === "files" && fileSplit.state.open;
  const openFileFinder = (kind: "files" | "buffers") =>
    setFileFinder({
      kind,
      from:
        document.activeElement instanceof HTMLElement
          ? document.activeElement
          : null,
    });
  const closeFileFinder = () => {
    const from = fileFinder?.from;
    setFileFinder(null);
    if (from?.isConnected) from.focus({ preventScroll: true });
  };
  /** A file picked in the finder: here, beside or under, as Vim's `:e`. */
  const openFoundFile = (path: string, where: FinderOpen) => {
    setFileFinder(null);
    if (where !== "here") {
      fileSplitActions.split(where, path);
      return;
    }
    setDrillInByView((current) => ({ ...current, files: true }));
    onSelectFileTab(path);
    onPinFileTab(path);
  };
  const checkoutPaths = useCheckoutPaths(
    connectionClient,
    workspace?.workspace_id,
    fileFinder?.kind === "files",
  );
  /** Changes' tree hidden or shown (`:files`, the head's button): the keys
   * go to the diff when they were in the tree that goes. */
  const changesTreeToggle = changesTreeHideable
    ? () => {
        const navigation = document.getElementById(navigationIds.changes);
        const leaving =
          !changesTreeHidden && !!navigation?.contains(document.activeElement);
        toggleChangesTree();
        if (leaving)
          document
            .getElementById(detailIds.changes)
            ?.focus({ preventScroll: true });
      }
    : null;
  const fileChangesEntries = fileSelection.entry
    ? fileDiffEntries.filter(
        (entry) => entry.path === fileSelection.entry?.path,
      )
    : [];
  const primaryFileChangesEntry =
    fileChangesEntries[fileChangesEntries.length - 1] ?? null;
  const fileDiffSelectionMatches = fileChangesEntries.some(
    (entry) =>
      diffSelection.entry?.path === entry.path &&
      diffSelection.entry.kind === entry.kind,
  );
  const fileChangesKey = fileChangesEntries
    .map((entry) => `${entry.kind}:${entry.status}:${entry.path}`)
    .join("|");

  useEffect(() => {
    if (state.view !== "files") return;
    if (state.initialDirectory !== undefined) {
      // Explicit directory navigation returns compact layouts to the tree,
      // while the saved preview and tabs remain available on desktop.
      if (!fileSelection.entry)
        setDrillInByView((current) => ({ ...current, files: false }));
      return;
    }
    if (fileSelection.entry)
      setDrillInByView((current) => ({ ...current, files: true }));
  }, [fileSelection.entry, state.view, state.initialDirectory]);

  /*
   * `gt` / `gT`: the next and previous view (Vim's tab keys), anywhere in
   * the inspector but where keys are typed text; `2gt` is the second view.
   * Read before the views (capture), which go on reading `g` as theirs.
   */
  const viewKeys = useKeyMachine(["gt", "gT"]);
  /** The keys the board gave first: not fed again on their way up. */
  const fedFirst = useRef(new WeakSet<Event>());
  /** gt, gT from the board, before its own keys: true when taken. */
  const boardViewKey = (event: KeyboardEvent): boolean => {
    let taken = false;
    onViewKey({
      ctrlKey: event.ctrlKey,
      metaKey: event.metaKey,
      altKey: event.altKey,
      key: event.key,
      target: event.target,
      nativeEvent: event,
      preventDefault: () => {
        taken = true;
      },
      stopPropagation: () => {},
    } as unknown as ReactKeyboardEvent<HTMLElement>);
    fedFirst.current.add(event);
    return taken;
  };
  const onViewKey = (event: ReactKeyboardEvent<HTMLElement>) => {
    if (
      (event.target as Element).closest?.('[role="dialog"]') ||
      fedFirst.current.has(event.nativeEvent) ||
      commandFrame.busy ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      isTypingTarget(event.target)
    )
      return;
    const result = viewKeys.feed(event.key);
    if (result.type !== "command") return;
    if (result.key !== "gt" && result.key !== "gT") return;
    const views = viewNames;
    const at = Math.max(0, views.indexOf(state.view));
    const next =
      result.key === "gt" && result.count
        ? views[Math.min(views.length, result.count) - 1]!
        : views[
            (at +
              (result.key === "gt" ? 1 : -(result.count ?? 1)) +
              views.length * 10) %
              views.length
          ]!;
    event.preventDefault();
    event.stopPropagation();
    // The views had begun reading the `g`: they forget it.
    resetKeyMachines();
    onViewChange(next);
    tabRefs[next].current?.focus({ preventScroll: true });
  };

  const handleTabKeyDown = (event: ReactKeyboardEvent<HTMLButtonElement>) => {
    if (state.view === "activity" && event.key === "Escape") {
      event.preventDefault();
      onClose();
      return;
    }
    if (event.key === "ArrowDown" && state.view === "files") {
      const treeItem = hostRef.current?.querySelector<HTMLElement>(
        ".inspector-files-resource .file-row[role='treeitem'][tabindex='0']",
      );
      if (treeItem) {
        event.preventDefault();
        treeItem.focus({ preventScroll: true });
        treeItem.scrollIntoView({ block: "nearest" });
      }
      return;
    }
    const views = viewNames;
    const currentIndex = Math.max(0, views.indexOf(state.view));
    const nextView: InspectorView | undefined =
      event.key === "Home"
        ? views[0]
        : event.key === "End"
          ? views[views.length - 1]
          : event.key === "ArrowLeft"
            ? views[(currentIndex - 1 + views.length) % views.length]
            : event.key === "ArrowRight"
              ? views[(currentIndex + 1) % views.length]
              : undefined;
    if (!nextView) return;
    event.preventDefault();
    onViewChange(nextView);
    tabRefs[nextView].current?.focus();
  };

  /** A phone's view switcher (its tabs' place): the focus goes back there. */
  const viewSwitcherRef = useRef<HTMLDivElement>(null);
  const tabRefs = {
    files: filesTabRef,
    changes: changesTabRef,
    commits: commitsTabRef,
    history: historyTabRef,
    work: workTabRef,
    reviews: reviewsTabRef,
    activity: activityTabRef,
  };
  const viewNames = INSPECTOR_VIEW_NAMES.filter(
    (view) => view !== "history" || historyAvailable,
  );
  const activeFileTab = state.view === "files" ? fileTabs.activePath : null;
  /*
   * The `:` prompt, the inspector's one: `:` anywhere in it (the tab strip,
   * a view's tree, toolbar or content) but where it is typed text; the
   * view's parts' commands, then the inspector's own.
   */
  const commandFrame = useInspectorCommandFrame({
    view: state.view,
    back: () =>
      tabRefs[state.view].current ??
      viewSwitcherRef.current?.querySelector<HTMLElement>("button") ??
      null,
    commands: (openShortcuts) => [
      {
        name: "view",
        aliases: ["v"],
        usage: "NAME",
        description: `go to a view: ${viewNames.join(", ")} (the tabs)`,
        complete: () => viewNames.map((view) => [view, VIEW_NOTES[view]]),
        run: (argument) => {
          const view = inspectorViewNamed(viewNames, argument);
          if (!view) {
            store.notify({
              kind: "info",
              message: argument
                ? `Not a view here: ${argument} (${viewNames.join(", ")})`
                : `Which view? :view ${viewNames.join(" | ")}`,
              autoDismissMs: 2500,
            });
            return;
          }
          onViewChange(view);
          tabRefs[view].current?.focus({ preventScroll: true });
        },
      },
      ...(["work", "reviews", "activity"] as const).map((view) => ({
        name: view,
        ...(view === "reviews" ? { aliases: ["inbox"] } : {}),
        description: `the ${VIEW_TABS[view].label} tab: ${VIEW_NOTES[view]}`,
        run: () => {
          onViewChange(view);
          tabRefs[view].current?.focus({ preventScroll: true });
        },
      })),
      ...(state.view === "files" && treeHideable
        ? [
            {
              name: "files",
              description: "show / hide the file tree",
              run: () => {
                const navigation = document.getElementById(navigationIds.files);
                const leaving =
                  !filesTreeHidden &&
                  !!navigation?.contains(document.activeElement);
                toggleFilesTree();
                if (leaving)
                  document
                    .getElementById(detailIds.files)
                    ?.focus({ preventScroll: true });
              },
            },
          ]
        : []),
      ...(state.view === "changes"
        ? [
            ...series.commands,
            ...(["working", "branch", "last"] as const).map((name) => ({
              name,
              description:
                name === "working"
                  ? "the working tree: uncommitted changes"
                  : name === "branch"
                    ? "the branch against its base"
                    : "the agent's last step",
              run: () =>
                diffViewerRef.current?.showScope(
                  name === "working"
                    ? "working"
                    : name === "branch"
                      ? "branch-main"
                      : "last-step",
                ),
            })),
          ]
        : []),
      ...(state.view === "changes"
        ? changesFrameCommands({
            toggleTree: changesTreeToggle,
            only: changesOnly,
            toggleOnly: toggleChangesOnly,
          })
        : []),
      ...(state.view === "files"
        ? fileSplitCommands(
            fileSplitActions,
            fileSplit.state.open,
            completeSplitPath,
          )
        : []),
      ...(state.view === "files"
        ? [
            {
              name: "findfile",
              aliases: ["ff"],
              description: `find a file by fuzzy name, in the checkout (${shortcutLabel("files.finder")}, Leader e)`,
              run: () => openFileFinder("files"),
            },
            {
              name: "buffers",
              aliases: ["ls"],
              description: `switch among the open files (${shortcutLabel("files.buffers")}, Leader b)`,
              run: () => openFileFinder("buffers"),
            },
            {
              name: "tree",
              description: `the file tree, focused (${shortcutLabel("files.tree")})`,
              run: () => {
                if (filesTreeHidden) toggleFilesTree();
                requestAnimationFrame(() =>
                  hostRef.current
                    ?.querySelector<HTMLElement>(
                      ".inspector-files-resource .file-row[role='treeitem'][tabindex='0']",
                    )
                    ?.focus({ preventScroll: true }),
                );
              },
            },
            ...(fileTabs.paths.length > 1
              ? (["tabnext", "tabprevious"] as const).map((name) => ({
                  name,
                  aliases:
                    name === "tabnext" ? ["tabn"] : ["tabp", "tabNext", "tabN"],
                  description: `the ${name === "tabnext" ? "next" : "previous"} file tab (${shortcutLabel(name === "tabnext" ? "files.nextTab" : "files.previousTab")})`,
                  run: () => {
                    const { paths, activePath } = fileTabs;
                    const at = activePath ? paths.indexOf(activePath) : -1;
                    const step = name === "tabnext" ? 1 : -1;
                    const next =
                      paths[(at + step + paths.length) % paths.length];
                    if (!next) return;
                    setDrillInByView((current) => ({
                      ...current,
                      files: true,
                    }));
                    onSelectFileTab(next);
                  },
                }))
              : []),
          ]
        : []),
      {
        name: "dock",
        usage: "[right | bottom]",
        description: "dock at right or at bottom (the dock button)",
        complete: () => [
          ["right", "dock at right"],
          ["bottom", "dock at bottom"],
        ],
        run: (argument) => {
          const word = argument.toLowerCase();
          onDockChange(
            word === "right" || word === "bottom"
              ? word
              : state.dock === "right"
                ? "bottom"
                : "right",
          );
        },
      },
      {
        name: "expand",
        description: state.expanded
          ? "restore the inspector's dock (the expand button)"
          : "expand the inspector (the expand button)",
        run: () => onExpandedChange(!state.expanded),
      },
      ...inspectorSettingCommands(openShortcuts),
      {
        name: "q",
        aliases: fileSplitShown ? ["quit"] : ["quit", "close"],
        description: fileSplitShown
          ? "close the focused side"
          : activeFileTab
            ? "close the file's tab"
            : "close the inspector",
        run: () => {
          if (fileSplitShown) fileSplitActions.close();
          else if (activeFileTab) onCloseFileTab(activeFileTab);
          else onClose();
        },
      },
    ],
  });
  /*
   * The phone's Back over the review in Changes: the
   * prompt, then the conversations (Changes' diff), Review only, the diff
   * back to its tree, then the view (App).
   */
  const changesShown = visible && state.open && state.view === "changes";
  useSystemBack(
    changesShown && commandFrame.commandLineOpen,
    commandFrame.leaveCommandLine,
    "popup",
  );
  useSystemBack(changesShown && changesOnly, toggleChangesOnly, "navigation");
  useSystemBack(
    changesShown && compact && !!drillInByView.changes && changesDetail,
    () => {
      setDrillInByView((current) => ({ ...current, changes: false }));
      onBack();
    },
    "navigation",
  );

  // The leader key (Preferences), and its sequence as keys come.
  const leaderKey = useLeaderKey();
  const leaderKeyRef = useRef(leaderKey);
  leaderKeyRef.current = leaderKey;
  const leaderRef = useRef(leaderSequence(FILES_LEADER_BINDINGS));
  // The split's shortcuts, with the keys in the inspector showing Files.
  const filesKeysLive = visible && state.open && state.view === "files";
  useEffect(() => {
    if (!filesKeysLive) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      const host = hostRef.current;
      if (!host || !(event.target instanceof Node)) return;
      if (!host.contains(event.target)) return;
      // The leader's sequences (`<leader>e`): in the file shown, not while
      // typing, nor in the tree (Space selects there).
      if (
        !isTypingTarget(event.target) &&
        !document.getElementById(navigationIds.files)?.contains(event.target)
      ) {
        const pressed = leaderRef.current.press(event, leaderKeyRef.current);
        if (pressed) {
          event.preventDefault();
          event.stopPropagation();
          if (pressed === "leader") return;
          const command = fileViewerCommandOf(pressed.id);
          if (command && commandFrame.registry.has(command))
            commandFrame.registry.run(command);
          return;
        }
      }
      // The viewer's shortcuts: each runs its command, where the view has
      // it now; not while typing (a comment, a search box, the prompt).
      if (!isTypingTarget(event.target)) {
        const registry = commandFrame.registry;
        const command = pressedFileViewerCommand(
          (id) => shortcutMatches(event, id),
          registry.has,
        );
        if (command) {
          event.preventDefault();
          event.stopPropagation();
          registry.run(command);
          return;
        }
      }
      const toggle = shortcutMatches(event, "files.split");
      const other = !toggle && shortcutMatches(event, "files.splitFocus");
      if (!toggle && !other) return;
      const split = fileSplitRef.current;
      if (other && !split.state.open) return;
      event.preventDefault();
      event.stopPropagation();
      if (other) {
        split.focusSide();
        return;
      }
      const opening = !split.state.open;
      split.toggle();
      if (opening) split.focusSide("secondary");
    };
    window.addEventListener("keydown", onKey, { capture: true });
    return () =>
      window.removeEventListener("keydown", onKey, { capture: true });
  }, [filesKeysLive, commandFrame.registry, navigationIds.files]);

  useEffect(() => {
    const refresh = () =>
      setNavigationPreferences(
        readInspectorPreferences(roamgateLocalStorage, state.scope),
      );
    refresh();
    return subscribeLocalStorage((key) => {
      if (key === null || key === preferencesStorageKey(state.scope)) refresh();
    });
  }, [contentResourceKey, state.scope]);

  useLayoutEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const update = () => setHostWidth(host.clientWidth);
    update();
    const observer = new ResizeObserver(update);
    observer.observe(host);
    return () => observer.disconnect();
  }, []);

  /** The header row's slot: the shown view's own controls go there. */
  const [headerSlotTarget, setHeaderSlotTarget] = useState<HTMLElement | null>(
    null,
  );
  /** The views' own entries for More (a phone's Work: Read again, Keys). */
  const [viewMoreItems, setViewMoreItems] = useState<
    Partial<Record<InspectorView, readonly ReviewMenuItem[]>>
  >({});
  const setMoreItems = useCallback(
    (view: InspectorView, items: readonly ReviewMenuItem[] | null) =>
      setViewMoreItems((current) => {
        const next = { ...current };
        if (items) next[view] = items;
        else delete next[view];
        return next;
      }),
    [],
  );
  /** The inspector's own More: the view's entries, docking, the prompt. */
  const moreTitle = `More: dock, keys and commands (${
    repoName !== checkout ? `${repoName} ` : ""
  }${checkout})`;
  const moreItems = [
    ...(viewMoreItems[state.view] ?? []),
    {
      label: state.dock === "right" ? "Dock at bottom" : "Dock at right",
      hint: ":dock",
      onSelect: () => onDockChange(state.dock === "right" ? "bottom" : "right"),
    },
    !mobile && {
      label: state.expanded ? "Restore Inspector dock" : "Expand Inspector",
      hint: ":expand",
      onSelect: () => onExpandedChange(!state.expanded),
    },
    {
      label: "Commands",
      hint: ":",
      onSelect: () => commandFrame.registry.run("help"),
    },
  ].filter((item): item is ReviewMenuItem => !!item);
  /*
   * The same entries for a view's row that takes More in (its one menu):
   * drawn anew only when they read otherwise, each running the latest.
   */
  const moreItemsRef = useRef(moreItems);
  moreItemsRef.current = moreItems;
  const moreKey = `${moreTitle}\n${moreItems
    .map((item) => `${item.label}\u0001${item.hint ?? ""}`)
    .join("\n")}`;
  const slotMoreRef = useRef<{
    key: string;
    value: { title: string; items: readonly ReviewMenuItem[] };
  } | null>(null);
  if (slotMoreRef.current?.key !== moreKey)
    slotMoreRef.current = {
      key: moreKey,
      value: {
        title: moreTitle,
        items: moreItems.map((item) => ({
          ...item,
          onSelect: () =>
            moreItemsRef.current
              .find((each) => each.label === item.label)
              ?.onSelect(),
        })),
      },
    };
  const slotMore = slotMoreRef.current.value;
  /** The views whose row took More in: the header draws none of its own. */
  const [moreClaims, setMoreClaims] = useState<
    Partial<Record<InspectorView, number>>
  >({});
  const claimMore = useCallback(
    (view: InspectorView, claimed: boolean) =>
      setMoreClaims((current) => ({
        ...current,
        [view]: Math.max(0, (current[view] ?? 0) + (claimed ? 1 : -1)),
      })),
    [],
  );
  const headerSlot = useMemo(
    () => ({
      target: headerSlotTarget,
      view: state.view,
      setMoreItems,
      more: slotMore,
      claimMore,
    }),
    [headerSlotTarget, state.view, setMoreItems, slotMore, claimMore],
  );
  /*
   * The view tabs behind one button (a phone's) while the view's row has no
   * room even for the controls it keeps; the tabs again once it has room
   * for them. Measured by the row (its data-overflow-slack), never by a
   * width guessed in advance.
   */
  const tabsRef = useRef<HTMLDivElement | null>(null);
  const tabsWidth = useRef(0);
  const [tabsFolded, setTabsFolded] = useState(false);
  useLayoutEffect(() => {
    if (!tabsFolded && tabsRef.current)
      tabsWidth.current = tabsRef.current.getBoundingClientRect().width;
  });
  useLayoutEffect(() => {
    const slot = headerSlotTarget;
    if (mobile || !slot) return;
    const check = () => {
      const said = slot.getAttribute("data-overflow-slack");
      const slack = said === null ? Number.POSITIVE_INFINITY : Number(said);
      setTabsFolded((folded) => {
        if (!folded) return slack < 0;
        const button =
          viewSwitcherRef.current?.getBoundingClientRect().width ?? 0;
        return slack < tabsWidth.current - button + 8;
      });
    };
    check();
    const watch = new MutationObserver(check);
    watch.observe(slot, {
      attributes: true,
      attributeFilter: ["data-overflow-slack"],
    });
    return () => watch.disconnect();
  }, [headerSlotTarget, mobile]);

  const body = (
    <aside
      ref={hostRef}
      className={`workspace-inspector workspace-inspector-${state.dock} ${
        state.expanded ? "is-expanded" : ""
      } ${compact ? "is-compact" : ""} ${hasDetail ? "has-detail" : ""} ${
        // Classes, not :has(): typing in a comment restyles nothing.
        changesOnly && state.view === "changes" ? "is-review-only" : ""
      }`}
      aria-label="Workspace Inspector"
      data-view={state.view}
      onKeyDownCapture={onViewKey}
      onKeyDown={commandFrame.onKeyDown}
    >
      <InspectorCommandsContext.Provider value={commandFrame.registry}>
        {/* One row: the checkout, the view tabs, the shown view's own
            controls (its slot), the inspector's Expand, More and Close. */}
        <header className="workspace-inspector-head">
          {/* One line: the repository when the checkout is not named after
              it, the checkout; its path in the tooltip. */}
          <div
            className="workspace-inspector-identity"
            title={workspace?.worktree?.checkout_path ?? workspace?.cwd}
          >
            {repoName !== checkout ? (
              <span className="workspace-inspector-repo">{repoName}</span>
            ) : null}
            <span className="workspace-inspector-checkout">{checkout}</span>
            {workspace?.worktree?.is_linked_worktree ? (
              <span className="workspace-inspector-wt" title="Linked worktree">
                <GitFork size={11} aria-hidden="true" /> Worktree
              </span>
            ) : null}
          </div>
          {mobile || tabsFolded ? (
            // A phone (or a row with no room for its tabs): the views
            // behind one button (the view shown, its icon and name), the
            // row left to the view's own controls.
            <div className="workspace-inspector-views" ref={viewSwitcherRef}>
              <ReviewMenu
                className="workspace-inspector-view-menu"
                title={`${VIEW_TABS[state.view].label}: switch views`}
                buttonLabel={`Views: ${VIEW_TABS[state.view].label}`}
                label={(() => {
                  const Icon = VIEW_TABS[state.view].icon;
                  const elsewhere = state.view !== "work" && workForYou > 0;
                  return (
                    <>
                      <Icon size={15} aria-hidden="true" />
                      <span className="workspace-inspector-tab-label">
                        {VIEW_TABS[state.view].label}
                      </span>
                      <ChevronDown size={12} aria-hidden="true" />
                      {elsewhere ? (
                        <span
                          className="workspace-inspector-views-dot"
                          aria-hidden="true"
                        />
                      ) : null}
                    </>
                  );
                })()}
                items={INSPECTOR_VIEW_NAMES.map((view) => {
                  const tab = VIEW_TABS[view];
                  const Icon = tab.icon;
                  const count =
                    view === "changes"
                      ? changeCount
                      : view === "work"
                        ? workForYou
                        : 0;
                  return {
                    label: tab.label,
                    icon: <Icon size={15} />,
                    checked: state.view === view,
                    ...(count ? { count } : {}),
                    ...(view === "work" && workTitle
                      ? { title: workTitle }
                      : {}),
                    ...(view === "history" && !historyAvailable
                      ? {
                          disabled: state.view !== view,
                          title: "Select an active agent pane to view history",
                        }
                      : {}),
                    onSelect: () => onViewChange(view),
                  };
                })}
              />
            </div>
          ) : (
            <div
              ref={tabsRef}
              className="workspace-inspector-tabs"
              role="tablist"
              // A tab picked, or focused by a shortcut (gt, the inspector's
              // own) or a command (:view): the keys go on to its view.
              onFocus={arriveInView}
            >
              {INSPECTOR_VIEW_NAMES.map((view) => {
                const tab = VIEW_TABS[view];
                const Icon = tab.icon;
                const unavailable =
                  view === "history" &&
                  !historyAvailable &&
                  state.view !== view;
                const badge =
                  view === "changes"
                    ? changeCount
                    : view === "work"
                      ? workForYou
                      : 0;
                return (
                  <button
                    key={view}
                    ref={tabRefs[view]}
                    type="button"
                    role="tab"
                    aria-selected={state.view === view}
                    tabIndex={state.view === view ? 0 : -1}
                    className={state.view === view ? "is-active" : ""}
                    title={
                      view === "history"
                        ? historyAvailable
                          ? "Agent history"
                          : "Select an active agent pane to view history"
                        : [
                            tab.shortcut
                              ? shortcutTitle(tab.label, tab.shortcut)
                              : tab.label,
                            view === "work" ? workTitle : undefined,
                          ]
                            .filter(Boolean)
                            .join("\n")
                    }
                    {...(view === "work" && workTitle
                      ? {
                          "aria-description": workTitle,
                        }
                      : {})}
                    disabled={unavailable}
                    onClick={() => {
                      if (view !== "history" || historyAvailable)
                        onViewChange(view);
                    }}
                    onKeyDown={handleTabKeyDown}
                  >
                    <Icon size={14} aria-hidden="true" />
                    <span className="workspace-inspector-tab-label">
                      {tab.label}
                    </span>
                    {badge > 0 ? (
                      <span className="workspace-inspector-count">{badge}</span>
                    ) : null}
                  </button>
                );
              })}
            </div>
          )}
          <div
            ref={setHeaderSlotTarget}
            className="workspace-inspector-view-controls"
            // An OverflowRow in it says so here (data-overflow-fits).
            data-overflow-host=""
            data-view={state.view}
          />
          <div className="workspace-inspector-actions">
            <button
              type="button"
              className="workspace-inspector-expand-action"
              title={shortcutTitle(
                state.expanded ? "Restore Inspector dock" : "Expand Inspector",
                "inspector.expand",
              )}
              aria-label={
                state.expanded ? "Restore Inspector dock" : "Expand Inspector"
              }
              aria-pressed={state.expanded}
              onClick={() => onExpandedChange(!state.expanded)}
            >
              {state.expanded ? (
                <Minimize2 size={15} />
              ) : (
                <Maximize2 size={15} />
              )}
            </button>
            {moreClaims[state.view] ? null : (
              <ReviewMenu
                className="workspace-inspector-more"
                title={moreTitle}
                label={<Ellipsis size={15} aria-label="More" />}
                items={moreItems}
              />
            )}
            <button
              type="button"
              title="Close Inspector"
              aria-label="Close Workspace Inspector"
              onClick={onClose}
            >
              <X size={16} />
            </button>
            {/* Expanded, it is the screen's top in Zen: the way out joins it
                (History's head had it docked too: its controls are here). */}
            {state.expanded || state.view === "history" ? (
              <ZenDock iconSize={15} />
            ) : null}
          </div>
        </header>

        {!workspace ? (
          <div className="workspace-inspector-unavailable">
            <strong>Checkout unavailable</strong>
            <span>
              The workspace used to route this Inspector is no longer open.
            </span>
          </div>
        ) : (
          <div className="workspace-inspector-body">
            <InspectorViewContext.Provider value="files">
              <div
                className={`workspace-inspector-resource inspector-files-resource ${
                  state.view === "files" ? "" : "is-hidden"
                } ${splitEnabled ? "has-split-resizer" : ""} ${
                  treeHideable && filesTreeHidden ? "files-tree-hidden" : ""
                }`}
                style={splitEnabled ? splitStyle("files") : undefined}
              >
                <div
                  id={navigationIds.files}
                  className="workspace-inspector-navigation"
                >
                  <FileExplorerPanel
                    open
                    workspaceId={workspace.workspace_id}
                    resourceKey={resourceKey}
                    initialDirectory={state.initialDirectory}
                    activePath={fileSelection.entry?.path}
                    previewRequestRef={previewRequestRef}
                    keyboardActive={
                      state.view === "files" && (!compact || !hasDetail)
                    }
                    onClose={onClose}
                    onPreviewChange={(selection, meta) => {
                      if (meta?.deletedEntry) {
                        onCloseFileTab(
                          meta.deletedEntry.path,
                          meta.deletedEntry.type === "directory",
                        );
                        return;
                      }
                      if (selection.entry && meta?.userInitiated) {
                        setDrillInByView((current) => ({
                          ...current,
                          files: true,
                        }));
                      }
                      onFileSelectionChange?.(selection, meta);
                    }}
                    onPinFileTab={onPinFileTab}
                    onActiveDiffEntriesChange={setFileDiffEntries}
                    onOpenBeside={(entry) => openBeside(entry.path)}
                    reviewMarks={{
                      root: reviewFiles.root,
                      marks: reviewFiles.marks,
                    }}
                  />
                </div>
                {splitEnabled ? (
                  <InspectorSplitResizer
                    ratio={navigationRatios.files}
                    resetRatio={defaultNavigationRatio}
                    navigationId={navigationIds.files}
                    detailId={detailIds.files}
                    onChange={(ratio) => setNavigationRatio("files", ratio)}
                    onCommit={(ratio) => commitNavigationRatio("files", ratio)}
                  />
                ) : null}
                <div
                  id={detailIds.files}
                  className="workspace-inspector-detail workspace-inspector-file-detail"
                  role="tabpanel"
                  aria-label={fileTabs.activePath ?? "File preview"}
                  tabIndex={-1}
                >
                  {workspace ? (
                    <FileSplitView
                      split={fileSplit}
                      compact={compact}
                      workspaceId={workspace.workspace_id}
                      connectionClient={connectionClient}
                      placeScope={contentResourceKey}
                      primaryPath={fileSelection.entry?.path ?? null}
                      onOpenPrimary={onOpenDocument}
                      previewProps={{
                        annotations,
                        onCreateAnnotation,
                        ...(onAddReviewImage ? { onAddReviewImage } : {}),
                        onShowInReview,
                        reviewFiles,
                        onReanchorAnnotations: onReanchorFileAnnotations,
                      }}
                      primary={(openFile, openBeside) => (
                        <>
                          <FilePreviewTabs
                            tabs={fileTabs}
                            panelId={detailIds.files}
                            onSelect={(path) => {
                              setDrillInByView((current) => ({
                                ...current,
                                files: true,
                              }));
                              onSelectFileTab(path);
                            }}
                            onPin={onPinFileTab}
                            onClose={onCloseFileTab}
                            onEmptyFocus={() =>
                              (
                                hostRef.current?.querySelector<HTMLElement>(
                                  ".inspector-files-resource .file-row[role='treeitem'][tabindex='0']",
                                ) ?? filesTabRef.current
                              )?.focus()
                            }
                          />
                          <FilePreviewContent
                            entry={fileSelection.entry}
                            preview={fileSelection.preview}
                            loading={fileSelection.loading}
                            error={fileSelection.error}
                            fragment={fileSelection.fragment}
                            line={fileSelection.line}
                            rendered={fileSelection.rendered}
                            lspVersionNote={fileSelection.lspVersionNote}
                            snippet={fileSelection.snippet}
                            placeScope={contentResourceKey}
                            onOpenFile={openFile}
                            onOpenFileBeside={openBeside}
                            split={{
                              open: fileSplit.state.open,
                              onToggle: toggleFileSplit,
                              keys: splitShortcut("files.split"),
                            }}
                            onRefresh={onRefreshFile}
                            onToggleTree={
                              treeHideable ? toggleFilesTree : undefined
                            }
                            treeHidden={filesTreeHidden}
                            backAction={
                              compact &&
                              drillInByView.files &&
                              fileSelection.entry
                                ? {
                                    label: "Files",
                                    onClick: () => {
                                      setDrillInByView((current) => ({
                                        ...current,
                                        files: false,
                                      }));
                                      onBack();
                                    },
                                  }
                                : undefined
                            }
                            annotations={annotations}
                            onCreateAnnotation={onCreateAnnotation}
                            onKeepOpen={() => {
                              const path = fileSelection.entry?.path;
                              if (path) onPinFileTab(path);
                            }}
                            {...(onAddReviewImage ? { onAddReviewImage } : {})}
                            onShowInReview={onShowInReview}
                            reviewFiles={reviewFiles}
                            onReanchorAnnotations={onReanchorFileAnnotations}
                            onOpenChanges={
                              primaryFileChangesEntry
                                ? () => {
                                    // Never away from a review shown (Files'
                                    // selectWorkingEntries).
                                    if (shownReview) return;
                                    diffViewerRef.current?.selectWorkingEntries(
                                      fileChangesEntries,
                                    );
                                  }
                                : undefined
                            }
                            changesKey={fileChangesKey || undefined}
                            changesContent={
                              primaryFileChangesEntry ? (
                                <Suspense
                                  fallback={
                                    <div className="diff-content-state">
                                      <span className="file-loading-spinner" />
                                      Loading diff viewer
                                    </div>
                                  }
                                >
                                  <DiffContentView
                                    key={`${contentResourceKey}:file-changes`}
                                    entry={
                                      fileDiffSelectionMatches
                                        ? diffSelection.entry
                                        : primaryFileChangesEntry
                                    }
                                    file={
                                      fileDiffSelectionMatches
                                        ? diffSelection.file
                                        : null
                                    }
                                    loading={
                                      !fileDiffSelectionMatches ||
                                      diffSelection.loading
                                    }
                                    error={
                                      fileDiffSelectionMatches
                                        ? diffSelection.error
                                        : null
                                    }
                                    entries={fileChangesEntries}
                                    files={
                                      fileDiffSelectionMatches
                                        ? diffSelection.files
                                        : {}
                                    }
                                    fileErrors={
                                      fileDiffSelectionMatches
                                        ? diffSelection.fileErrors
                                        : {}
                                    }
                                    resourceKey={`${contentResourceKey}:file:${fileChangesKey}`}
                                    mobile={compact}
                                    connectionClient={connectionClient}
                                    annotations={annotations}
                                    threads={feedbackThreads}
                                    onCreateAnnotation={onCreateAnnotation}
                                    {...(onAddReviewImage
                                      ? { onAddReviewImage }
                                      : {})}
                                    onReanchorAnnotations={
                                      onReanchorDiffAnnotations
                                    }
                                    onEditAnnotation={onEditAnnotation}
                                    onSelectFile={(entry) =>
                                      diffViewerRef.current?.selectWorkingEntry(
                                        entry,
                                      )
                                    }
                                    embedded
                                  />
                                </Suspense>
                              ) : undefined
                            }
                          />
                        </>
                      )}
                    />
                  ) : null}
                </div>
              </div>
            </InspectorViewContext.Provider>
            <InspectorViewContext.Provider value="changes">
              <div
                className={`workspace-inspector-resource inspector-changes-resource ${
                  state.view === "changes" ? "" : "is-hidden"
                } ${splitEnabled ? "has-split-resizer" : ""} ${
                  changesTreeHideable && changesTreeHidden
                    ? "files-tree-hidden"
                    : ""
                } ${changesOnly ? "is-review-only" : ""}`}
                style={splitEnabled ? splitStyle("changes") : undefined}
              >
                <div
                  id={navigationIds.changes}
                  className="workspace-inspector-navigation"
                >
                  <DiffViewerPanel
                    ref={diffViewerRef}
                    workspaceId={workspace.workspace_id}
                    resourceKey={resourceKey}
                    {...(changesRoot ? { repoRoot: changesRoot } : {})}
                    groupByStatus
                    review
                    viewFiles={viewTree}
                    onScopeChange={() => setShownReview(null)}
                    onPickViewFile={(path) => {
                      setViewGoTo({ path, at: Date.now() });
                      arriveFromChangesTree();
                      // A phone shows the file's diff, as Working's pick.
                      setDrillInByView((current) => ({
                        ...current,
                        changes: true,
                      }));
                    }}
                    onPickOtherFile={(path) => {
                      setOtherFileGoTo({ path, at: Date.now() });
                      arriveFromChangesTree();
                      setDrillInByView((current) => ({
                        ...current,
                        changes: true,
                      }));
                    }}
                    onOpenFile={openDiffFile}
                    onSelectionChange={(selection, meta) => {
                      if (selection.entry && meta?.userInitiated) {
                        setDrillInByView((current) => ({
                          ...current,
                          changes: true,
                        }));
                        arriveFromChangesTree();
                      }
                      onDiffSelectionChange?.(selection, meta);
                    }}
                  />
                </div>
                {splitEnabled ? (
                  <InspectorSplitResizer
                    ratio={navigationRatios.changes}
                    resetRatio={defaultNavigationRatio}
                    navigationId={navigationIds.changes}
                    detailId={detailIds.changes}
                    onChange={(ratio) => setNavigationRatio("changes", ratio)}
                    onCommit={(ratio) =>
                      commitNavigationRatio("changes", ratio)
                    }
                  />
                ) : null}
                <div
                  id={detailIds.changes}
                  className="workspace-inspector-detail"
                >
                  {state.view === "changes" && opening ? (
                    <div className="diff-content-view">
                      <div className="diff-content-state">
                        <span className="file-loading-spinner" />
                        Opening the review
                      </div>
                    </div>
                  ) : state.view === "changes" ? (
                    <Suspense
                      fallback={
                        <div className="diff-content-view">
                          <div className="diff-content-state">
                            <span className="file-loading-spinner" />
                            Loading Diff Viewer
                          </div>
                        </div>
                      }
                    >
                      <DiffContentView
                        key={contentResourceKey}
                        showFileSelector={false}
                        selectionRevision={diffSelection.selectionRevision}
                        cursorGoTo={
                          viewGoTo &&
                          (reviewGoTo?.path === undefined ||
                            viewGoTo.at > reviewGoTo.at)
                            ? viewGoTo
                            : reviewGoTo?.path === undefined
                              ? null
                              : {
                                  path: reviewGoTo.path,
                                  at: reviewGoTo.at,
                                  ...(reviewGoTo.line !== undefined
                                    ? { line: reviewGoTo.line }
                                    : {}),
                                }
                        }
                        onViewEntries={setViewTree}
                        showCommit={showCommit}
                        onCommitAbsent={reviewCommitApart}
                        onReviewGone={reviewGone}
                        entry={diffSelection.entry}
                        file={diffSelection.file}
                        loading={diffSelection.loading}
                        error={diffSelection.error}
                        entries={shownDiffEntries}
                        files={diffSelection.files}
                        fileErrors={diffSelection.fileErrors}
                        loadingKeys={diffSelection.loadingKeys}
                        summaryLoading={diffSelection.summaryLoading}
                        mobile={compact}
                        resourceKey={contentResourceKey}
                        connectionClient={connectionClient}
                        annotations={annotations}
                        threads={feedbackThreads}
                        {...(changesRepoShown
                          ? { repo: changesRepoShown }
                          : {})}
                        onCreateAnnotation={(input, written) =>
                          onCreateAnnotation(
                            input.source === "diff"
                              ? {
                                  ...input,
                                  ...(input.kind === "branch" &&
                                  diffSelection.pickedBase
                                    ? { base: diffSelection.pickedBase }
                                    : {}),
                                  // The Last step's own review.
                                  ...(input.kind === "last-step" &&
                                  diffSelection.step &&
                                  !input.target
                                    ? {
                                        target: stepTarget(diffSelection.step),
                                      }
                                    : {}),
                                  // Drawn only on its repository's diff.
                                  ...(changesRoot ? { root: changesRoot } : {}),
                                }
                              : input,
                            // The comments go to the review of the
                            // repository shown, its own too: the
                            // workspace's directory may hold checkouts
                            // without being one. A question asked is a
                            // discussion.
                            shownRoot || written?.kind
                              ? {
                                  ...(shownRoot ? { root: shownRoot } : {}),
                                  ...(written?.kind
                                    ? { kind: written.kind }
                                    : {}),
                                }
                              : undefined,
                          )
                        }
                        onReanchorAnnotations={onReanchorDiffAnnotations}
                        onEditAnnotation={onEditAnnotation}
                        onSelectFile={(target) =>
                          diffViewerRef.current?.selectEntry(target)
                        }
                        onRetry={() => diffViewerRef.current?.refresh()}
                        {...(leftReview && !shownReview
                          ? {
                              errorBack: {
                                label: "Back to the review",
                                run: () => setShownReview(leftReview),
                              },
                            }
                          : {})}
                        onNearbyFilesChange={(targets) =>
                          diffViewerRef.current?.loadNearbyEntries(targets)
                        }
                        onVisibleFileChange={(target) =>
                          diffViewerRef.current?.highlightEntry(target)
                        }
                        onOpenFile={openDiffFile}
                        reviewCursor
                        reviewScope={changesScope}
                        scopeControls={changesScopeBar()}
                        headStart={
                          <ChangesFrameButtons
                            treeHidden={changesTreeHidden}
                            toggleTree={changesTreeToggle}
                            only={changesOnly}
                            toggleOnly={toggleChangesOnly}
                          />
                        }
                        {...(changesOnly
                          ? {
                              headEnd: (
                                <ReviewOnlyEnd
                                  onShowAll={toggleChangesOnly}
                                  onCloseReview={() =>
                                    onCloseReview
                                      ? onCloseReview("command")
                                      : onClose()
                                  }
                                />
                              ),
                            }
                          : {})}
                        onGitAction={(action, path) =>
                          diffViewerRef.current?.runFileAction(action, path) ??
                          false
                        }
                        forgeHost={forgeHost}
                        onCloseReview={
                          onCloseReview ??
                          ((how) => {
                            if (how === "command") onClose();
                          })
                        }
                        {...(onShowReviews ? { onShowReviews } : {})}
                        reviewOnly={changesOnly}
                        agentPanes={agentPanes}
                        {...(onFocusAgentPane ? { onFocusAgentPane } : {})}
                        {...(onAddReviewImage
                          ? {
                              // Kept with the shown repository's review.
                              onAddReviewImage: (file: File) =>
                                onAddReviewImage(file, shownRoot),
                            }
                          : {})}
                        onSearchMatchesChange={(paths) =>
                          diffViewerRef.current?.markSearchMatches(paths)
                        }
                        onReviewProgress={(progress) =>
                          diffViewerRef.current?.markReviewProgress(progress)
                        }
                        onOtherFiles={(files) =>
                          diffViewerRef.current?.markOtherFiles(
                            files.map((each) => ({
                              path: each.path,
                              reviewed: each.reviewed,
                              threads: each.threads.length,
                            })),
                          )
                        }
                        otherFileGoTo={otherFileGoTo}
                        backAction={
                          compact && hasDetail
                            ? {
                                label: "Changed files",
                                onClick: () => {
                                  setDrillInByView((current) => ({
                                    ...current,
                                    changes: false,
                                  }));
                                  onBack();
                                },
                              }
                            : undefined
                        }
                      />
                    </Suspense>
                  ) : null}
                </div>
              </div>
            </InspectorViewContext.Provider>
            <InspectorViewContext.Provider value="commits">
              <div
                className={`workspace-inspector-resource inspector-commits-resource ${state.view === "commits" ? "" : "is-hidden"}`}
              >
                {visible && state.open ? (
                  // The checkout's request, a chip in the header's row
                  // (Changes has it in its scope, for its own review only).
                  <InspectorHeaderControls
                    className="inspector-commits-head"
                    label="Commits"
                    fallback={(card) => card}
                  >
                    <span className="changes-request-chip">
                      {requestCard(workspace)}
                    </span>
                  </InspectorHeaderControls>
                ) : null}
                {state.view === "commits" ||
                commitsVisitedKey === contentResourceKey ? (
                  <Suspense
                    fallback={
                      <div className="workspace-inspector-unavailable">
                        Loading commits
                      </div>
                    }
                  >
                    <GitCommitHistory
                      key={workspaceScopeKey(workspace)}
                      client={connectionClient}
                      workspaceId={workspace.workspace_id}
                      resourceKey={contentResourceKey}
                      compact={compact || hostWidth < 960}
                      active={visible && state.open && state.view === "commits"}
                      {...(onReviewCommit ? { onReviewCommit } : {})}
                    />
                  </Suspense>
                ) : null}
              </div>
            </InspectorViewContext.Provider>
            <InspectorViewContext.Provider value="history">
              <div
                className={`workspace-inspector-resource inspector-history-resource ${
                  state.view === "history" ? "" : "is-hidden"
                }`}
              >
                {historyAvailable && historyPane ? (
                  <AgentHistoryDrawer
                    pane={historyPane}
                    open={visible && state.open && state.view === "history"}
                    embedded
                    wide={!compact}
                    onOpenChange={(open) => {
                      if (!open) onClose();
                    }}
                  />
                ) : (
                  <div className="workspace-inspector-unavailable">
                    <strong>No active agent session</strong>
                    <span>Select an agent pane to inspect its history.</span>
                  </div>
                )}
              </div>
            </InspectorViewContext.Provider>
            {state.open && (
              <InspectorViewContext.Provider value="activity">
                <ActivityPanel
                  visible={visible && state.view === "activity"}
                  request={state.activityRequest}
                  onClose={onClose}
                />
              </InspectorViewContext.Provider>
            )}
            <InspectorViewContext.Provider value={state.view}>
              <div
                className={`workspace-inspector-resource inspector-board-resource ${
                  isBoardInspectorView(state.view) ? "" : "is-hidden"
                }`}
              >
                {visible && state.open && isBoardInspectorView(state.view) ? (
                  <Suspense fallback={null}>
                    <InspectorBoard
                      view={state.view}
                      expanded={state.expanded || mobile}
                      onView={(view) => {
                        onViewChange(view);
                      }}
                      onExpand={() => onExpandedChange(true)}
                      onClose={onClose}
                      onStepAside={() => {
                        if (state.expanded || mobile) onStepAside?.();
                      }}
                      onKeyFirst={boardViewKey}
                    />
                  </Suspense>
                ) : null}
              </div>
            </InspectorViewContext.Provider>
          </div>
        )}
        {commandFrame.overlays}
        {fileFinder && state.view === "files" ? (
          <FileFinder
            key={fileFinder.kind}
            title={fileFinder.kind === "files" ? "Find a file" : "Open files"}
            paths={
              fileFinder.kind === "files" ? checkoutPaths.paths : fileTabs.paths
            }
            first={[
              ...(fileTabs.activePath ? [fileTabs.activePath] : []),
              ...recentFiles,
              ...fileTabs.paths,
            ]}
            loading={fileFinder.kind === "files" && checkoutPaths.loading}
            error={fileFinder.kind === "files" ? checkoutPaths.error : null}
            onOpen={openFoundFile}
            onClose={closeFileFinder}
          />
        ) : null}
      </InspectorCommandsContext.Provider>
    </aside>
  );
  // Around the views, not in them: their comments' links to files.
  return (
    <FileLinksContext.Provider value={fileLinks}>
      <InspectorHeaderSlotContext.Provider value={headerSlot}>
        {body}
      </InspectorHeaderSlotContext.Provider>
    </FileLinksContext.Provider>
  );
}

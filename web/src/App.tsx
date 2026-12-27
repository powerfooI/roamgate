import {
  readWorkspaceSheetAll,
  saveWorkspaceSheetAll,
} from "./workspaceSheetView";
import { useLimitPausesSync } from "./limitPauses";
import {
  MobileBottomBar,
  mobileBottomBarHidden,
} from "./components/MobileBottomBar";
import { withWaitsOn } from "./needsYou";
import { usePaneJumpLanding } from "./paneJumpLanding";
import { useMarkAgentsSeen } from "./agentSeen";
import { useActivityPresence } from "./useActivityPresence";
import { createPortal, flushSync } from "react-dom";
import { bridge } from "./api";
import { WorkspaceModeSwitch } from "./components/WorkspaceModeSwitch";
import {
  listenForTaskNotificationActivation,
  isNotificationTarget,
  isRangerTaskNotificationTarget,
  type NotificationTarget,
  type RangerTaskNotificationTarget,
} from "./taskNotifications";
import type { TaskInboxTarget } from "../../shared/taskInbox";
import type {
  ReviewHead,
  ReviewSnapshot,
  ReviewThread,
} from "../../shared/review";
import { useReviewAnnotationDraft } from "./useReviewAnnotationDraft";
import { useHeldFeedback } from "./useHeldFeedback";
import { pendingFeedback } from "./feedbackPending";
import {
  feedbackThreadsTrailer,
  migrateFeedback,
  paneChat,
  workspaceFeedback,
  addFeedbackImage,
  writeFeedback,
  type FeedbackCapture,
  type FeedbackPlace,
} from "./workspaceFeedback";
import {
  annotationDraftStorageKey,
  compileReviewFeedback,
  createReviewAnnotation,
  moveReviewAnnotation,
  parseReviewAnnotation,
  removeDeliveredReviewAnnotations,
  reanchorDiffReviewAnnotations,
  reanchorFileReviewAnnotations,
  reviewAgentPanes,
  type NewReviewAnnotation,
  type ReviewAnnotation,
} from "./annotations";
import { roamgateLocalStorage, subscribeLocalStorage } from "./browserStorage";
import { askCompanion, callCompanion } from "./companionCallOpen";
import {
  ACTIVITY_INSPECTOR_EVENT,
  type ActivityInspectorRequest,
  handleActivityShortcut,
  openActivityTimeline,
} from "./activityTimelineOpen";
import { handleUsageShortcut } from "./usageViewOpen";
import { UsageChip } from "./components/UsageChip";
import {
  listenForBoardRequests,
  type BoardInspectorRequest,
  handleMrReviewsShortcut,
  onMrFileOpen,
  openLocalReviews,
  openMrEffort,
  openMrReviews,
  takeBoardOpen,
  takeMrFileOpen,
  toggleLocalReviews,
} from "./mrReviewsOpen";
import {
  handleWorkShortcut,
  openWork,
  WORK_FOLLOW_EVENT,
  type WorkFollow,
  WORKSPACES_OPEN_EVENT,
  watchWorkHash,
} from "./workOpen";
import { workSwitchLine, workWorkspaceOf } from "./workSwitcher";
import { watchReviewHash } from "./reviewOpenAt";
import { latestWorkBoard } from "./work";
import { useWorkBadge, workBadgeTitle } from "./workBadge";
import {
  CompanionChip,
  CompanionStrip,
  useCompanionCallOpen,
} from "./components/CompanionChip";
import { voiceFronting } from "./voiceFrontFlag";
import { passwordManagerIgnore } from "./passwordManagerIgnore";
import {
  getReviewSummary,
  rememberReviewSnapshot,
  reviewCall,
  loadedReviewConnections,
  loadReviews,
  startReviewClient,
  useReviewSnapshots,
  useReviewState,
} from "./review";
import {
  followedPin,
  livePins,
  pinHolds,
  pinTime,
  pinTimeValue,
  readReviewMemory,
  reviewPinKey as makeReviewPinKey,
  withLatest,
  writeReviewMemory,
} from "./reviewPins";
import { takeVoiceArrival } from "./voiceArrival";
import {
  inspectorOpensExpanded,
  LAYOUT_CHANGE_EVENT,
  useLayoutPreferences,
} from "./layoutPreferences";
import { useSystemBack } from "./systemBack";
import {
  frontendFreshnessState,
  reloadForNewerBuild,
  startFrontendFreshness,
  subscribeFrontendFreshness,
} from "./frontendFreshness";
import {
  defaultPaneView,
  paneView,
  setPaneView,
  storedPaneView,
  togglePaneView,
  usePaneView,
} from "./paneView";
import { agentChatSnapshot, useAgentChat } from "./agentChat";
import { modeView, paneShownView } from "./agentChatOwnership";
import {
  ModeSwitchDialog,
  offerModeSwitch,
} from "./components/ModeSwitchDialog";
import {
  shortcutLabel,
  shortcutMatches,
  shortcutTitle,
  useShortcutPreferences,
} from "./shortcutPreferences";
import { OVERLAY_TAB_DEFAULT_LABEL, overlayTabOf } from "./overlayTabs";
import { OverlayTabFrame } from "./components/OverlayTab";
import { NodeHomeStatus } from "./components/NodeHomeStatus";
import { requestOverlayFullscreenToggle } from "./overlayGeometry";
import { SHORTCUT_NUMBERS } from "./shortcutBindings";
import { activeTerminalInput, blurActiveInput } from "./activeTerminalInput";
import { focusShownOverlay, overlayPaneInput } from "./overlayFocus";
import { reviewKeyRoute } from "./reviewKeys";
import { appKeyInMessageBox } from "./messageBoxKeys";
import {
  Activity,
  CheckCircle2,
  ChevronDown,
  Focus,
  Keyboard,
  PanelLeft,
  CircleAlert,
  ClipboardList,
  Compass,
  FileDiff,
  FolderTree,
  GitGraph,
  Inbox,
  GitPullRequest,
  GitPullRequestArrow,
  History,
  Info,
  ListTree,
  LoaderCircle,
  MessageSquareText,
  MessagesSquare,
  Minimize2,
  PanelTop,
  PictureInPicture2,
  Search,
  Settings,
  SquarePlus,
  SquareTerminal,
} from "lucide-react";
import {
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import type { ITheme } from "@xterm/xterm";
import { ActivityPanel } from "./components/ActivityPanel";
import { WorkspaceNavigation } from "./components/WorkspaceNavigation";
import { VIEW_TABS } from "./components/workspaceViews";
import { workspaceDisplayName } from "./workspaceTreeBadges";
import {
  type AccentColor,
  normalizeAccentColor,
  normalizeTerminalFontFamily,
  normalizeTerminalFontScale,
  terminalFontFamilyStack,
  normalizeThemePreference,
  normalizeUiScale,
  normalizeBlackBackground,
  normalizeZenMode,
  serializeBlackBackground,
  serializeZenMode,
  UI_SCALE_DEFAULT,
  type ResolvedTheme,
  resolveSystemTheme,
  SYSTEM_THEME_QUERY,
  type ThemePreference,
} from "./appearance";
import { AgentIcon } from "./components/AgentIcon";
import {
  PaneJumpStatusDot,
  PaneJumpStatusLabel,
  usePaneJumpBackground,
} from "./components/PaneJumpAgentStatus";
import { agentStateKind, paneHasAgentHistory } from "./components/agentSession";
import { CloseButton } from "./components/CloseButton";
import { Toast } from "./components/Toast";
import { lastChangesRepo } from "./changesRepo";
import {
  focusIfUnchanged,
  focusReturnTarget,
  holdFocus,
} from "./components/dialogFocus";
import {
  COMMAND_MENU_OPENING,
  CommandCombobox,
} from "./components/CommandCombobox";
import { CONFIG_MENU_ID, ConfigMenu } from "./components/ConfigMenu";
import { openConfiguration } from "./configurationOpen";
import { ZenIsland } from "./components/ZenIsland";
import {
  Popover,
  PopoverAnchor,
  PopoverTrigger,
} from "./components/ui/popover";
import type { ConfigurationSection } from "./components/ConfigurationPage";
import { ConnectionSwitcher } from "./components/ConnectionSwitcher";
import {
  type ActiveDiffSelection,
  clearDiffViewerResourceCache,
  prefetchDiffViewerWorkspace,
} from "./components/DiffViewerPanel";
import { clearDiffContentResourceState } from "./components/diffContentState";
import {
  clearFileExplorerResourceCache,
  prefetchFileExplorerWorkspace,
  requestFilePreview,
} from "./components/fileExplorerResources";
import { type ActiveFilePreviewSelection } from "./components/FilePreviewContent";
import { AnnotationPanel } from "./components/AnnotationPanel";
import { WorkspaceConversations } from "./components/FileThreads";
import { FileLinksContext, type FileLinks } from "./components/ReviewNoteBody";
import { onFileLinkOpen } from "./fileLinkOpen";
import { fileLinkAt } from "./reviewFileLinks";
import {
  assistantActionExecuting,
  onAssistantOpenRequest,
  onAssistantShow,
  useAssistantState,
} from "./assistant";

import type { AssistantSource } from "../../shared/assistant";
import { isConversationAgent } from "../../shared/agentChat";
import { GlobalTooltip } from "./components/GlobalTooltip";
import "./components/MobileTabSheet.css";
import {
  requestClosePane,
  requestCloseTab,
  TabBar,
  tabName,
} from "./components/TabBar";
import type { TerminalWorkspaceFileRequest } from "./components/TerminalView";
import type { ChangesGoTo } from "./components/WorkspaceInspectorHost";
import { SearchHighlight } from "./components/SearchHighlight";
import { WorkspaceSearchField } from "./components/WorkspaceSearchField";
import { WorkspaceTree } from "./components/WorkspaceTree";
import { CreateWorkspaceDialog } from "./components/CreateWorkspaceDialog";
import { inspectorWasShown, rememberInspectorShown } from "./inspectorShown";
import { AGENT_LIST_SCOPE_STORAGE_KEY } from "./workspaceAgentLayout";
import { isIosDevice } from "./downloadFile";
import { lazyWithReload, preloadableLazy } from "./lazyWithReload";
import {
  LEGACY_MOBILE_TERMINAL_SHORTCUTS_STORAGE_KEY,
  MOBILE_TERMINAL_SHORTCUTS_STORAGE_KEY,
  MOBILE_TERMINAL_SIDE_SHORTCUTS_STORAGE_KEY,
  type MobileTerminalShortcutRows,
  type MobileTerminalSideShortcuts,
  parseMobileTerminalShortcutRows,
  parseMobileTerminalSideShortcuts,
  serializeMobileTerminalShortcutRows,
  serializeMobileTerminalSideShortcuts,
} from "./mobileTerminalShortcuts";
import {
  CUSTOM_TERMINAL_THEMES_STORAGE_KEY,
  type CustomTerminalTheme,
  parseCustomTerminalThemes,
  parseTerminalThemeSelection,
  resolveTerminalTheme,
  serializeCustomTerminalThemes,
  serializeTerminalThemeSelection,
  TERMINAL_THEME_SELECTION_STORAGE_KEY,
  type TerminalThemeSelection,
} from "./terminalThemes";
import {
  activePaneIdForSnapshot,
  overlayActivePaneId,
  type PaneJumpEntry,
  paneJumpConnectionTarget,
  paneJumpDefaultIndex,
  paneJumpEntries,
  paneJumpLocation,
  type PaneJumpRoundTrip,
  type PaneJumpScope,
  paneJumpTargetId,
  paneSearchEntries,
  paneSearchHighlights,
  serverPaneSearchEntries,
  serverSessionPaneEntries,
  needsYouFirst,
  NEEDS_YOU_QUERY,
  otherConnectionLabel,
  parseWorkspaceHistory,
  parseWorkspaceVisitTimes,
  type PointerPosition,
  pointerLeftOrigin,
  recordWorkspaceVisit,
  recordWorkspaceVisitTime,
  workspaceHistoryKey,
  type WorkspaceVisitTimes,
} from "./paneJump";
import { sortAgentPanes } from "./agentOrder";
import { markAgentOpened } from "./agentRecency";
import {
  openServerSession,
  useAllServerAgentSessions,
} from "./useAllServerAgentSessions";
import { usePaneJumpScope } from "./paneJumpScope";
import {
  type PaneScope,
  PaneScopeContext,
  scopedPaneState,
  usePaneScope,
} from "./paneScope";
import { useConnectionSessions } from "./components/useConnectionSessions";
import {
  type Notice,
  noticeAutoDismissDelay,
  shallowEqual,
  store,
  TASK_NOTIFICATION_ACTIVATE_EVENT,
  taskNotificationTargetFromNotice,
  taskNotificationTargetIsCurrent,
  useStoreSelector,
  WORKTREE_REMOVED_EVENT,
  type WorktreeRemovedTarget,
} from "./store";
import { paneShortcutAction } from "./paneShortcuts";
import {
  adjacentTabId,
  closeShortcutTarget,
  tabShortcutAction,
} from "./tabShortcuts";
import { orderTabsForDisplay, tabPinsFor } from "./tabPins";
import { copyTextFromUserGesture } from "./terminalClipboard";
import { terminalPasteRequest } from "./terminalPaste";
import {
  activateTerminalComposerDraftScope,
  appendToPaneComposerDraft,
  terminalComposerDraftKey,
} from "./terminalComposer";
import { sendTerminalComposerText } from "./terminalComposerSend";
import { terminalMountKey } from "./terminalConnection";
import type { FileExplorerEntry, GitDiffEntry, Pane } from "./types";
import {
  connectionClientScopeKey,
  useConnectionClient,
} from "./useConnectionClient";
import {
  INSPECTOR_MIN_BOTTOM,
  INSPECTOR_DOCK_WIDTH,
  INSPECTOR_MIN_RIGHT,
  type InspectorDock,
  type InspectorView,
  inspectorMaximumSize,
  isWorkspaceInspectorShortcut,
  preferencesStorageKey,
  readInspectorPreferences,
  keptFilePath,
  readResourceFileSelection,
  readResourceFileTabs,
  pinResourceFileTab,
  renameResourceFileTab,
  writeResourceFileTabs,
  pathInRepository,
  relativePathWithinCheckout,
  resolveWorkspaceForScope,
  resourceOwnerKey,
  resourceScopeForWorkspace,
  resourceStateKey,
  sameResourceOwner,
  WORKSPACE_INSPECTOR_REQUEST_EVENT,
  type ResourceScope,
  WORKSPACE_ANNOTATION_REQUEST_EVENT,
  type WorkspaceAnnotationRequest,
  type WorkspaceInspectorRequest,
  type WorkspaceInspectorState,
  writeInspectorPreferences,
  writeResourceFileSelection,
} from "./workspaceResource";
import "./styles/layout/app.css";
import "./styles/layout/topbar.css";
import "./styles/layout/sidebar.css";
import "./styles/layout/toast.css";
import "./styles/layout/mobile-nav.css";
import "./components/AssistantPanel.css";
import "./components/markdown.css";
import "./styles/layout/flat.css";

const MobileTabSheet = lazyWithReload("mobile-tabs", () =>
  import("./components/MobileTabSheet").then((module) => ({
    default: module.MobileTabSheet,
  })),
);
// Dictate on the focused box: loaded after the page, out of its first bundle.
const FieldDictation = lazyWithReload(
  "field-dictation",
  () => import("./components/FieldDictation"),
);
const AssistantPanel = lazyWithReload("assistant", () =>
  import("./components/AssistantPanel").then((module) => ({
    default: module.AssistantPanel,
  })),
);
const TaskInbox = lazyWithReload("task-inbox", () =>
  import("./components/TaskInboxPopover").then((module) => ({
    default: module.TaskInbox,
  })),
);

const ConfigurationPage = lazyWithReload("configuration", () =>
  import("./components/ConfigurationPage").then((module) => ({
    default: module.ConfigurationPage,
  })),
);

/** The review pinned to each workspace's Changes. */
const CHANGES_PINS_KEY = "reviewChangesPins";
/** When each pin was set: a newer review active since then takes over. */
const CHANGES_PIN_TIMES_KEY = "reviewChangesPinsAt";

/** After the page shows: the review's code is fetched then. */
const REVIEW_PRELOAD_DELAY_MS = 3000;
/** How long the review toggle waits for a large review's diff to draw. */
const REVIEW_DRAWN_WAIT_MS = 60_000;

/** The review's code, the comments' highlighter included, loading ahead. */
function preloadReviewCode() {
  void import("./reviewOpen").catch(() => {});
  void import("./changesReviewOpen").catch(() => {});
  // Changes itself: a review shown first waits on no download.
  void import("./components/WorkspaceInspectorHost").catch(() => {});
  void import("./components/syntaxHighlighting")
    .then(({ preloadSyntaxHighlighter }) => preloadSyntaxHighlighter())
    .catch(() => {});
}

const ShortcutCheatSheet = lazyWithReload("shortcut-cheatsheet", () =>
  import("./components/KeyboardShortcutSettings").then((module) => ({
    default: module.ShortcutCheatSheet,
  })),
);

const WorkspaceInspectorHost = preloadableLazy("workspace-inspector", () =>
  import("./components/WorkspaceInspectorHost").then((module) => ({
    default: module.WorkspaceInspectorHost,
  })),
);

/**
 * The inspector and its board loaded ahead, while the page starts (a
 * notification's item): the board shows once the workspaces are read,
 * without waiting for its code then.
 */
let inspectorBoardLoading: Promise<void> | null = null;
function preloadInspectorBoard() {
  inspectorBoardLoading ??= WorkspaceInspectorHost.preload()
    .then(() => import("./components/WorkspaceInspectorHost"))
    .then((module) => module.preloadInspectorBoard())
    .catch(() => {});
}

/** The review toggle's request: where Changes goes, or `close` to leave. */
type ReviewToggleGoTo = Pick<
  ChangesGoTo,
  "path" | "line" | "root" | "commit"
> & {
  scope?: "working" | "branch-main";
  /** This review, shown as the toggle shows one (a review picked). */
  sessionId?: string;
  /**
   * Close the review (`:q`, Esc in Changes): back to what the inspector
   * showed when the toggle showed it, else nothing.
   */
  close?: boolean;
};

const MIN_SIDEBAR = 180;
const MAX_SIDEBAR = 560;
const DEFAULT_SIDEBAR = 284;
const THEME_KEY = "theme";
const ACCENT_COLOR_KEY = "accentColor";
const UI_SCALE_KEY = "uiScale";
const TERMINAL_FONT_SCALE_KEY = "terminalFontScale";
const TERMINAL_FONT_FAMILY_KEY = "terminalFontFamily";
const ZEN_MODE_KEY = "zenMode";
const BLACK_BACKGROUND_KEY = "blackBackground";
// Agent chats show their saved history at once after a reload: read it early,
// outside the first bundle.
const agentHistoryCache = import("./agentHistoryCache");
void agentHistoryCache.then((cache) => cache.loadAgentHistoryCache());

const LazyTerminalView = lazyWithReload("terminal-view", () =>
  import("./components/TerminalView").then((module) => ({
    default: module.TerminalView,
  })),
);

// xterm.js is heavy; keep the overlay's own copy out of the initial bundle the
// same way LazyTerminalView does, since most sessions never open a popup.
const LazyPopupOverlay = lazyWithReload("popup-overlay", () =>
  import("./components/PopupOverlay").then((module) => ({
    default: module.PopupOverlay,
  })),
);

function PopupOverlay({
  terminalTheme,
  terminalFontFamily,
  terminalFontScale,
}: {
  terminalTheme: ITheme;
  terminalFontFamily: string;
  terminalFontScale: number;
}) {
  // Gate the dynamic import on popup presence, not just its content, so a
  // session that never opens one never fetches xterm.js for it.
  const hasPopup = useStoreSelector((s) => s.popup !== null);
  const moving = useStoreSelector((s) => s.popupMoving);
  // Fetched once the page is idle, so the first popup does not wait for it.
  useEffect(() => {
    const timer = window.setTimeout(
      () => void import("./components/PopupOverlay").catch(() => {}),
      5000,
    );
    return () => window.clearTimeout(timer);
  }, []);
  // Asked to close: gone at once; asked to open: its frame, at once.
  if (moving === "closing") return null;
  if (!hasPopup) return moving === "opening" ? <PopupOpening /> : null;
  return (
    <Suspense fallback={null}>
      <LazyPopupOverlay
        terminalTheme={terminalTheme}
        terminalFontFamily={terminalFontFamily}
        terminalFontScale={terminalFontScale}
      />
    </Suspense>
  );
}

/** The popup's frame while Herdr opens it, before its terminal comes. */
function PopupOpening() {
  return (
    <div className="popup-overlay-backdrop is-opening" role="status">
      <div className="popup-overlay-body">
        <span className="terminal-loading-dot" />
        Opening…
      </div>
    </div>
  );
}

type TerminalViewProps = {
  paneId?: string;
  visible?: boolean;
  mobileInputTarget?: HTMLElement | null;
  onActivateTerminalSurface?: () => void;
  terminalTheme: ITheme;
  terminalFontFamily: string;
  terminalFontScale: number;
  showMobileKeys?: boolean;
  mobileShortcuts?: MobileTerminalShortcutRows;
  mobileSideShortcuts?: MobileTerminalSideShortcuts;
  composerOpen?: boolean;
  onComposerOpenChange?: (open: boolean) => void;
  agentHistoryOpen?: boolean;
  onAgentHistoryOpenChange?: (open: boolean) => void;
  onOpenWorkspaceFile?: (request: TerminalWorkspaceFileRequest) => void;
  zenMode?: boolean;
  onExitZenMode?: () => void;
};

function TerminalLoadingFallback({
  label = "Loading terminal",
}: {
  label?: string;
}) {
  return (
    <div className="terminal-loading" role="status">
      <span className="terminal-loading-dot" />
      {label}
    </div>
  );
}

function TerminalView(props: TerminalViewProps) {
  const scope = usePaneScope();
  // A pane that opens as a chat never says it loads a terminal; nor does one
  // not known yet, which may be one when agents open as a chat.
  const chat = useStoreSelector((state) => {
    const scoped = scopedPaneState(state, scope);
    if (scoped.panes.length === 0) return defaultPaneView() === "chat";
    const selected =
      scoped.selectedPaneId &&
      scoped.layout?.panes.some((p) => p.pane_id === scoped.selectedPaneId)
        ? scoped.selectedPaneId
        : null;
    const paneId =
      props.paneId ?? selected ?? scoped.layout?.focused_pane_id ?? null;
    const pane = scoped.panes.find((p) => p.pane_id === paneId);
    if (!paneHasAgentHistory(pane)) return false;
    // A Claude pane shows its mode's view, the last one seen until known.
    return (
      paneShownView({
        agent: true,
        claude: isConversationAgent(pane.agent),
        chat: agentChatSnapshot(state.activeConnectionId, pane.pane_id),
        stored: storedPaneView(state.activeConnectionId, pane.pane_id),
        chosen: paneView(state.activeConnectionId, pane.pane_id),
      }).view === "chat"
    );
  });
  return (
    <Suspense fallback={chat ? null : <TerminalLoadingFallback />}>
      <LazyTerminalView {...props} />
    </Suspense>
  );
}

function NoticeDetail({ notice }: { notice: Notice }) {
  if (!notice.detail) return null;
  if (notice.detailMode === "output") {
    return (
      <div className="toast-output">
        {notice.detailTitle ? (
          <div className="toast-output-title">{notice.detailTitle}</div>
        ) : null}
        <pre>{notice.detail}</pre>
      </div>
    );
  }
  return <p>{notice.detail}</p>;
}

function ToastMark({
  kind,
  loading = false,
}: {
  kind: Notice["kind"];
  loading?: boolean;
}) {
  const Mark = loading
    ? LoaderCircle
    : kind === "success"
      ? CheckCircle2
      : kind === "error"
        ? CircleAlert
        : Info;

  return (
    <span className="toast-mark" aria-hidden="true">
      <Mark size={16} strokeWidth={2.1} />
    </span>
  );
}

export type Theme = ThemePreference;
type MobileView =
  "workspaces" | "session" | "annotations" | "assistant" | InspectorView;
type OpenInspectorOptions = {
  activityRequest?: ActivityInspectorRequest;
  entry?: FileExplorerEntry;
  path?: string;
  fragment?: string;
  /** Line to show in the file preview. */
  line?: number;
  /** At that line as rendered, not in its source (Show rendered). */
  rendered?: boolean;
  /** Opened from a review of another version than the working tree's. */
  lspVersionNote?: string;
  initialDirectory?: string;
  originPaneId?: string;
  focusInspector?: boolean;
};

function normalizeSidebarWidth(value: number): number {
  return Number.isFinite(value) && value >= MIN_SIDEBAR && value <= MAX_SIDEBAR
    ? value
    : DEFAULT_SIDEBAR;
}

function loadSidebarWidth(): number {
  return normalizeSidebarWidth(
    Number(roamgateLocalStorage.getItem("sidebarWidth")),
  );
}

function loadTheme(): Theme {
  return normalizeThemePreference(roamgateLocalStorage.getItem(THEME_KEY));
}

function loadSystemTheme(): ResolvedTheme {
  return resolveSystemTheme(window.matchMedia(SYSTEM_THEME_QUERY));
}

function loadAccentColor(): AccentColor {
  return normalizeAccentColor(roamgateLocalStorage.getItem(ACCENT_COLOR_KEY));
}

function loadUiScale(): number {
  return normalizeUiScale(roamgateLocalStorage.getItem(UI_SCALE_KEY));
}

function loadTerminalFontScale(): number {
  return normalizeTerminalFontScale(
    roamgateLocalStorage.getItem(TERMINAL_FONT_SCALE_KEY),
    roamgateLocalStorage.getItem(UI_SCALE_KEY),
  );
}

function loadTerminalFontFamily(): string {
  return normalizeTerminalFontFamily(
    roamgateLocalStorage.getItem(TERMINAL_FONT_FAMILY_KEY),
  );
}

function loadBlackBackground(): boolean {
  return normalizeBlackBackground(
    roamgateLocalStorage.getItem(BLACK_BACKGROUND_KEY),
  );
}

function loadZenMode(): boolean {
  return normalizeZenMode(roamgateLocalStorage.getItem(ZEN_MODE_KEY));
}

function loadTerminalThemeSelection(): TerminalThemeSelection {
  return parseTerminalThemeSelection(
    roamgateLocalStorage.getItem(TERMINAL_THEME_SELECTION_STORAGE_KEY),
  );
}

function loadCustomTerminalThemes(): CustomTerminalTheme[] {
  return parseCustomTerminalThemes(
    roamgateLocalStorage.getItem(CUSTOM_TERMINAL_THEMES_STORAGE_KEY),
  );
}

function loadMobileTerminalShortcuts(): MobileTerminalShortcutRows {
  const current = roamgateLocalStorage.getItem(
    MOBILE_TERMINAL_SHORTCUTS_STORAGE_KEY,
  );
  if (current !== null) return parseMobileTerminalShortcutRows(current);
  const legacy = roamgateLocalStorage.getItem(
    LEGACY_MOBILE_TERMINAL_SHORTCUTS_STORAGE_KEY,
  );
  const migrated = parseMobileTerminalShortcutRows(legacy);
  if (legacy !== null) {
    roamgateLocalStorage.setItem(
      MOBILE_TERMINAL_SHORTCUTS_STORAGE_KEY,
      serializeMobileTerminalShortcutRows(migrated),
    );
  }
  return migrated;
}

function loadMobileTerminalSideShortcuts(): MobileTerminalSideShortcuts {
  return parseMobileTerminalSideShortcuts(
    roamgateLocalStorage.getItem(MOBILE_TERMINAL_SIDE_SHORTCUTS_STORAGE_KEY),
  );
}

function emptyActiveDiffSelection(): ActiveDiffSelection {
  return {
    entry: null,
    file: null,
    loading: false,
    error: null,
    entries: [],
    files: {},
    fileErrors: {},
    summaryLoading: false,
  };
}

function inspectorFileEntry(path: string): FileExplorerEntry {
  const name = path.split("/").filter(Boolean).pop() ?? path;
  return {
    name,
    path,
    type: "file",
    size: 0,
    mtime_ms: 0,
    hidden: name.startsWith("."),
  };
}

function emptyActiveFilePreviewSelection(): ActiveFilePreviewSelection {
  return {
    entry: null,
    preview: null,
    loading: false,
    error: null,
  };
}

const ViewportDebugOverlay = lazyWithReload(
  "viewport-debug",
  () => import("./components/ViewportDebugOverlay"),
);

const viewportDebugEnabled =
  typeof window !== "undefined" &&
  new URLSearchParams(window.location.search).has("debugViewport");

// Mobile browsers can over-report keyboard occlusion by including an input
// accessory or browser-control strip. Keep enough visual viewport lift to
// expose the composer, but trim the platform-specific overshoot.
const usesIosKeyboardViewportLift =
  typeof navigator !== "undefined" && isIosDevice(navigator);
// ?kbdTrim=<px> overrides the default for device-specific experiments.
const defaultKeyboardInsetTrim = usesIosKeyboardViewportLift ? 30 : 0;
const keyboardInsetTrim =
  typeof window !== "undefined"
    ? Math.max(
        0,
        Number.parseInt(
          new URLSearchParams(window.location.search).get("kbdTrim") ??
            String(defaultKeyboardInsetTrim),
          10,
        ) || 0,
      )
    : 0;

function useVisualViewportCssVars(uiScale: number) {
  useEffect(() => {
    const root = document.documentElement;
    // CSS zoom scales every computed px length, so emit viewport geometry in
    // pre-zoom units to keep the rendered shell matching the real viewport.
    const geometryScale = uiScale / 100;
    let pollTimer: number | undefined;
    let settleTimers: number[] = [];

    const measure = () => {
      const viewport = window.visualViewport;
      const height = viewport?.height ?? window.innerHeight;
      const offsetTop = viewport?.offsetTop ?? 0;
      const keyboardInset = Math.max(
        0,
        window.innerHeight - height - offsetTop,
      );
      const keyboardOpen = keyboardInset > 24;
      root.classList.toggle("keyboard-open", keyboardOpen);
      root.style.setProperty(
        "--app-viewport-height",
        `${Math.round(height / geometryScale)}px`,
      );
      // Keep the app surface at the full layout height, even while the
      // keyboard is open. iOS can over-report the keyboard occlusion (the
      // floating keyboard accessory bar counts as covered area), so sizing
      // the app to the visual viewport leaves an unpainted strip above the
      // keyboard. Instead the app stays full-height and content is lifted
      // with padding-bottom in the mobile styles.
      root.style.setProperty(
        "--app-height",
        `calc(${Math.round(window.innerHeight / geometryScale)}px + env(safe-area-inset-bottom, 0px))`,
      );
      root.style.setProperty(
        "--app-viewport-offset-top",
        `${Math.round(offsetTop / geometryScale)}px`,
      );
      root.style.setProperty(
        "--keyboard-inset-bottom",
        `${Math.round(keyboardInset / geometryScale)}px`,
      );
      // Both platforms need the visual viewport lift here; without it some
      // Android browsers place the composer behind the software keyboard.
      const contentInset = Math.max(0, keyboardInset - keyboardInsetTrim);
      root.style.setProperty(
        "--keyboard-inset-content",
        `${Math.round(contentInset / geometryScale)}px`,
      );
      root.style.setProperty(
        "--keyboard-inset-composer-gap",
        `${Math.round(
          (usesIosKeyboardViewportLift
            ? Math.max(0, keyboardInset - contentInset)
            : 0) / geometryScale,
        )}px`,
      );
      return keyboardOpen;
    };

    const stopPolling = () => {
      if (pollTimer !== undefined) {
        window.clearInterval(pollTimer);
        pollTimer = undefined;
      }
    };

    // Third-party iOS keyboards can change height (toolbars, candidate rows)
    // without firing visualViewport events, leaving the app sized for a
    // stale keyboard inset and exposing a blank strip above the keyboard.
    // Poll the geometry while the keyboard is open so those changes apply.
    const syncPolling = (keyboardOpen: boolean) => {
      if (keyboardOpen && pollTimer === undefined) {
        pollTimer = window.setInterval(() => {
          if (!measure()) stopPolling();
        }, 500);
      } else if (!keyboardOpen) {
        stopPolling();
      }
    };

    const update = () => {
      syncPolling(measure());
    };

    // iOS reports keyboard geometry in stages during the show/hide animation,
    // so re-measure after it settles to catch the final values.
    const updateWhenSettled = () => {
      update();
      for (const timer of settleTimers) window.clearTimeout(timer);
      settleTimers = [250, 600].map((delay) =>
        window.setTimeout(update, delay),
      );
    };

    update();
    window.visualViewport?.addEventListener("resize", updateWhenSettled);
    window.visualViewport?.addEventListener("scroll", update);
    window.addEventListener("resize", update);
    window.addEventListener("orientationchange", updateWhenSettled);
    window.addEventListener("focusin", updateWhenSettled);
    window.addEventListener("focusout", updateWhenSettled);
    return () => {
      stopPolling();
      for (const timer of settleTimers) window.clearTimeout(timer);
      window.visualViewport?.removeEventListener("resize", updateWhenSettled);
      window.visualViewport?.removeEventListener("scroll", update);
      window.removeEventListener("resize", update);
      window.removeEventListener("orientationchange", updateWhenSettled);
      window.removeEventListener("focusin", updateWhenSettled);
      window.removeEventListener("focusout", updateWhenSettled);
      root.classList.remove("keyboard-open");
      root.style.removeProperty("--app-viewport-height");
      root.style.removeProperty("--app-height");
      root.style.removeProperty("--app-viewport-offset-top");
      root.style.removeProperty("--keyboard-inset-bottom");
      root.style.removeProperty("--keyboard-inset-content");
      root.style.removeProperty("--keyboard-inset-composer-gap");
    };
  }, [uiScale]);
}

function isEditableElement(target: EventTarget | null) {
  if (!(target instanceof HTMLElement)) return false;
  if (target.closest(".xterm")) return false;
  if (["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName)) return true;
  if (target.closest(".file-preview-code .cm-editor")) return false;
  return target.isContentEditable;
}

/**
 * Typing where the navigation shortcuts (switching panes, tabs and
 * workspaces) must not fire. An agent chat's message box stands for the
 * agent's terminal, which takes them, so it does too.
 */
function blocksNavigationShortcuts(
  target: EventTarget | null,
  event?: KeyboardEvent,
) {
  if (
    target instanceof HTMLElement &&
    target.closest(".agent-history-composer")
  )
    return false;
  return event ? blocksAppShortcut(event) : isEditableElement(target);
}

/**
 * Typing where an app shortcut must not fire: an editable field, but not a
 * message box (composer, review comment) for a key that edits nothing there.
 */
function blocksAppShortcut(event: KeyboardEvent) {
  return isEditableElement(event.target) && !appKeyInMessageBox(event);
}

function tabShortcutIndex(e: KeyboardEvent) {
  const number = SHORTCUT_NUMBERS.find((n) => shortcutMatches(e, `tab.${n}`));
  return number === undefined ? null : number - 1;
}

// Herdr reports pane rectangles in terminal-cell coordinates. The GUI maps
// those rectangles into CSS percentages so panes scale with the browser.
function rectPercent(value: number, start: number, size: number) {
  if (size <= 0) return 0;
  return ((value - start) / size) * 100;
}

/** How long a workspace must stay displayed to count as visited. */
const WORKSPACE_VISIT_SETTLE_MS = 1000;
const WORKSPACE_HISTORY_STORAGE_KEY = "workspaceSwitcherHistory";

function readWorkspaceHistory(): readonly string[] {
  try {
    return parseWorkspaceHistory(
      roamgateLocalStorage.getItem(WORKSPACE_HISTORY_STORAGE_KEY),
    );
  } catch {
    return [];
  }
}

const WORKSPACE_VISIT_TIMES_STORAGE_KEY = "workspaceSwitcherVisitTimes";

function readWorkspaceVisitTimes(): WorkspaceVisitTimes {
  try {
    return parseWorkspaceVisitTimes(
      roamgateLocalStorage.getItem(WORKSPACE_VISIT_TIMES_STORAGE_KEY),
    );
  } catch {
    return {};
  }
}

/** The connection a row lives on, when not the displayed one. */
function ConnectionBadge({ label }: { label?: string }) {
  return label ? (
    <span className="pane-jump-server-badge" title={label}>
      {label}
    </span>
  ) : null;
}

function PaneJumpOverlay({
  entries,
  scope,
  work = false,
  selectedIndex,
  search,
  onSearchChange,
  onSelectIndex,
  onCommit,
  onClose,
}: {
  entries: PaneJumpEntry[];
  scope: PaneJumpScope;
  /** Opened on the Work board: a pick opens that workspace's board. */
  work?: boolean;
  selectedIndex: number;
  search: string | null;
  onSearchChange: (value: string) => void;
  onSelectIndex: (index: number) => void;
  onCommit: (index: number) => void;
  onClose: () => void;
}) {
  const selectedItemRef = useRef<HTMLButtonElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const backgroundOf = usePaneJumpBackground();
  // Where the pointer rested when the switcher opened; rows only follow the
  // pointer once it has left that spot.
  const pointerOriginRef = useRef<PointerPosition | null>(null);
  const [pointerActive, setPointerActive] = useState(false);
  const searching = search !== null;
  const selectedEntryKey = entries[selectedIndex]?.key;
  const workspaces = scope === "workspaces";
  const noun = workspaces ? "Workspace" : "Pane";
  const plural = workspaces ? "workspaces" : "panes";

  useEffect(() => {
    selectedItemRef.current?.scrollIntoView({ block: "nearest" });
  }, [selectedIndex, selectedEntryKey]);
  useEffect(() => {
    if (searching) searchInputRef.current?.focus();
  }, [searching]);

  if (entries.length === 0 && !searching) return null;
  const listId = "pane-jump-list";
  return (
    <div className="pane-jump-backdrop">
      <div className="pane-jump-popover">
        <div className="pane-jump-head">
          <strong>
            {work
              ? "Switch the Work board"
              : `${searching ? "Find" : "Switch"} ${noun}`}
          </strong>
          <span>
            {searching
              ? `${NEEDS_YOU_QUERY} first: what needs you | Up / Down, Enter`
              : "K to search; Enter or release modifier to switch"}
          </span>
        </div>
        {searching ? (
          <div className="pane-jump-search-field">
            <Search size={15} aria-hidden="true" />
            <input
              ref={searchInputRef}
              className="pane-jump-search"
              value={search}
              spellCheck={false}
              autoComplete="off"
              {...passwordManagerIgnore}
              placeholder="Workspace, tab, server, directory, or agent"
              role="combobox"
              aria-label={`Search ${plural}`}
              aria-expanded={true}
              aria-autocomplete="list"
              aria-controls={listId}
              aria-activedescendant={
                selectedEntryKey
                  ? `${listId}-${encodeURIComponent(selectedEntryKey)}`
                  : undefined
              }
              onChange={(event) => onSearchChange(event.target.value)}
              onBlur={() => onClose()}
            />
          </div>
        ) : null}
        {entries.length === 0 ? (
          <p className="pane-jump-empty" role="status">
            {`No ${plural} match this search.`}
          </p>
        ) : null}
        <div
          className={`pane-jump-list ${pointerActive ? "is-pointer-active" : ""}`}
          id={listId}
          role="listbox"
          aria-label={`${searching ? "Matching" : "Recent"} ${plural}`}
        >
          {entries.map((entry, index) => (
            <button
              key={entry.key}
              id={`${listId}-${encodeURIComponent(entry.key)}`}
              ref={index === selectedIndex ? selectedItemRef : undefined}
              type="button"
              tabIndex={-1}
              className={`pane-jump-item ${
                index === selectedIndex ? "is-selected" : ""
              } ${entry.current ? "is-current" : ""}`}
              role="option"
              aria-selected={index === selectedIndex}
              onPointerMove={(event) => {
                if (!pointerActive) {
                  if (!pointerOriginRef.current) {
                    pointerOriginRef.current = {
                      screenX: event.screenX,
                      screenY: event.screenY,
                    };
                    return;
                  }
                  if (!pointerLeftOrigin(pointerOriginRef.current, event))
                    return;
                  setPointerActive(true);
                }
                if (index !== selectedIndex) onSelectIndex(index);
              }}
              onPointerDown={(event) => event.preventDefault()}
              onClick={() => onCommit(index)}
            >
              {entry.agent ? (
                <span className="pane-jump-agent-identity">
                  <AgentIcon agent={entry.agent} compact />
                  <PaneJumpStatusDot
                    entry={entry}
                    background={backgroundOf(entry)}
                  />
                </span>
              ) : null}
              <span className="pane-jump-text">
                <span className="pane-jump-title-line">
                  <strong>
                    <SearchHighlight
                      text={entry.title}
                      positions={paneSearchHighlights(entry).title}
                    />
                  </strong>
                  {entry.serverLabel ? (
                    <span className="pane-jump-server-badge">
                      <SearchHighlight
                        text={entry.serverLabel}
                        positions={paneSearchHighlights(entry).serverLabel}
                      />
                    </span>
                  ) : null}
                  {entry.current ? (
                    <span className="pane-jump-current-badge">Current</span>
                  ) : null}
                  {entry.agentStatus ? (
                    <PaneJumpStatusLabel
                      entry={{ ...entry, agentStatus: entry.agentStatus }}
                      background={backgroundOf(entry)}
                    />
                  ) : null}
                </span>
                <span className="pane-jump-subtitle">
                  {entry.agent ? (
                    <>
                      <span className="pane-jump-agent-name">
                        <SearchHighlight
                          text={entry.agent}
                          positions={paneSearchHighlights(entry).agent}
                        />
                      </span>
                      {" | "}
                    </>
                  ) : null}
                  <span className="pane-jump-tab" title={entry.tabLabel}>
                    <SearchHighlight
                      text={entry.tabLabel}
                      positions={paneSearchHighlights(entry).tabLabel}
                    />
                  </span>
                  <span className="pane-jump-id" title={entry.paneId}>
                    {" | "}
                    <SearchHighlight
                      text={entry.paneLabel}
                      positions={paneSearchHighlights(entry).paneLabel}
                    />
                  </span>
                  {entry.cwd ? (
                    <span className="pane-jump-cwd" title={entry.cwd}>
                      {" | "}
                      <SearchHighlight
                        text={entry.cwd}
                        positions={paneSearchHighlights(entry).cwd}
                      />
                    </span>
                  ) : null}
                </span>
                {entry.work ? (
                  <span className="pane-jump-work" title={entry.work}>
                    {entry.work}
                  </span>
                ) : null}
                {entry.waitsOn ? (
                  <span className="pane-jump-waits" title={entry.waitsOn}>
                    {entry.waitsOn}
                  </span>
                ) : null}
              </span>
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}

type PaneLayoutSnapshot = NonNullable<ReturnType<typeof store.get>["layout"]>;
type PaneLayoutPaneSnapshot = PaneLayoutSnapshot["panes"][number];
type PaneLayoutSplitSnapshot = PaneLayoutSnapshot["splits"][number];
type PaneResizeDirection = "left" | "right" | "up" | "down";

function overlapLength(
  aStart: number,
  aSize: number,
  bStart: number,
  bSize: number,
) {
  return Math.max(
    0,
    Math.min(aStart + aSize, bStart + bSize) - Math.max(aStart, bStart),
  );
}

function bestPaneNearSplit(
  panes: PaneLayoutPaneSnapshot[],
  split: PaneLayoutSplitSnapshot,
  side: "before" | "after",
  pointerPerpendicular: number,
) {
  const boundary =
    split.direction === "right"
      ? split.rect.x + split.rect.width * split.ratio
      : split.rect.y + split.rect.height * split.ratio;
  const edgeTolerance = 6;
  const containsPointer = (pane: PaneLayoutPaneSnapshot) =>
    split.direction === "right"
      ? pointerPerpendicular >= pane.rect.y &&
        pointerPerpendicular <= pane.rect.y + pane.rect.height
      : pointerPerpendicular >= pane.rect.x &&
        pointerPerpendicular <= pane.rect.x + pane.rect.width;
  const candidates = panes
    .map((pane) => {
      const edge =
        split.direction === "right"
          ? side === "before"
            ? pane.rect.x + pane.rect.width
            : pane.rect.x
          : side === "before"
            ? pane.rect.y + pane.rect.height
            : pane.rect.y;
      const perpendicularOverlap =
        split.direction === "right"
          ? overlapLength(
              pane.rect.y,
              pane.rect.height,
              split.rect.y,
              split.rect.height,
            )
          : overlapLength(
              pane.rect.x,
              pane.rect.width,
              split.rect.x,
              split.rect.width,
            );
      return {
        pane,
        edgeDistance: Math.abs(edge - boundary),
        perpendicularOverlap,
      };
    })
    .filter(
      ({ pane, edgeDistance, perpendicularOverlap }) =>
        edgeDistance <= edgeTolerance &&
        perpendicularOverlap > 0 &&
        containsPointer(pane),
    )
    .sort((a, b) => b.perpendicularOverlap - a.perpendicularOverlap);
  return candidates[0]?.pane ?? null;
}

function splitBoundaryFromPaneRects(
  panes: PaneLayoutPaneSnapshot[],
  split: PaneLayoutSplitSnapshot,
) {
  const ratioBoundary =
    split.direction === "right"
      ? split.rect.x + split.rect.width * split.ratio
      : split.rect.y + split.rect.height * split.ratio;
  const before = bestPaneNearSplit(
    panes,
    split,
    "before",
    split.direction === "right"
      ? split.rect.y + split.rect.height / 2
      : split.rect.x + split.rect.width / 2,
  );
  const after = bestPaneNearSplit(
    panes,
    split,
    "after",
    split.direction === "right"
      ? split.rect.y + split.rect.height / 2
      : split.rect.x + split.rect.width / 2,
  );
  if (!before || !after) return ratioBoundary;
  const beforeEdge =
    split.direction === "right"
      ? before.rect.x + before.rect.width
      : before.rect.y + before.rect.height;
  const afterEdge = split.direction === "right" ? after.rect.x : after.rect.y;
  return (beforeEdge + afterEdge) / 2;
}

function resizeTargetForSplit(
  layout: PaneLayoutSnapshot,
  split: PaneLayoutSplitSnapshot,
  dragSign: 1 | -1,
  pointerPerpendicular: number,
): { paneId: string; direction: PaneResizeDirection } | null {
  if (split.direction === "right") {
    const side = dragSign > 0 ? "before" : "after";
    const pane = bestPaneNearSplit(
      layout.panes,
      split,
      side,
      pointerPerpendicular,
    );
    return pane
      ? { paneId: pane.pane_id, direction: dragSign > 0 ? "right" : "left" }
      : null;
  }
  const side = dragSign > 0 ? "before" : "after";
  const pane = bestPaneNearSplit(
    layout.panes,
    split,
    side,
    pointerPerpendicular,
  );
  return pane
    ? { paneId: pane.pane_id, direction: dragSign > 0 ? "down" : "up" }
    : null;
}

// Render the active tab's Herdr pane layout; single-pane and zoomed tabs keep
// the old full terminal view.
function TerminalPaneLayout({
  scope = "main",
  visible,
  mobileInputTarget,
  onActivateTerminalSurface,
  terminalTheme,
  terminalFontFamily,
  terminalFontScale,
  mobileShortcuts,
  mobileSideShortcuts,
  composerOpen,
  onComposerOpenChange,
  agentHistoryOpen,
  onAgentHistoryOpenChange,
  onOpenWorkspaceFile,
  zenMode,
  onExitZenMode,
}: {
  /** The displayed tab, or the overlay tab floating above it. */
  scope?: PaneScope;
  visible: boolean;
  mobileInputTarget: HTMLElement | null;
  onActivateTerminalSurface: () => void;
  terminalTheme: ITheme;
  terminalFontFamily: string;
  terminalFontScale: number;
  mobileShortcuts: MobileTerminalShortcutRows;
  mobileSideShortcuts: MobileTerminalSideShortcuts;
  composerOpen: boolean;
  onComposerOpenChange: (open: boolean) => void;
  agentHistoryOpen: boolean;
  onAgentHistoryOpenChange: (open: boolean) => void;
  onOpenWorkspaceFile: (request: TerminalWorkspaceFileRequest) => void;
  zenMode: boolean;
  onExitZenMode: () => void;
}) {
  const s = useStoreSelector(
    (state) => ({
      ...scopedPaneState(state, scope),
      activeConnectionId: state.activeConnectionId,
      connectionGeneration: state.connectionGeneration,
    }),
    shallowEqual,
  );
  const { mobile } = useLayoutPreferences();
  const layoutRef = useRef<HTMLDivElement | null>(null);
  const layout = s.layout;
  const visiblePanes =
    layout?.panes.filter((lp) =>
      s.panes.some((pane) => pane.pane_id === lp.pane_id),
    ) ?? [];
  const fallbackPaneId = visiblePanes[0]?.pane_id ?? null;
  const activePaneId =
    visiblePanes.find((lp) => lp.pane_id === s.selectedPaneId)?.pane_id ??
    visiblePanes.find((lp) => lp.pane_id === layout?.focused_pane_id)
      ?.pane_id ??
    fallbackPaneId;
  const mountKeyForPane = (paneId: string | null) => {
    const terminalId =
      s.panes.find((pane) => pane.pane_id === paneId)?.terminal_id ?? null;
    return terminalMountKey(
      {
        connectionId: s.activeConnectionId,
        generation: s.connectionGeneration,
      },
      paneId,
      terminalId,
    );
  };

  if (mobile || !layout || layout.zoomed || visiblePanes.length <= 1) {
    return (
      <PaneScopeContext.Provider value={scope}>
        <TerminalView
          key={mountKeyForPane(activePaneId)}
          paneId={activePaneId ?? undefined}
          terminalTheme={terminalTheme}
          terminalFontFamily={terminalFontFamily}
          terminalFontScale={terminalFontScale}
          mobileShortcuts={mobileShortcuts}
          mobileSideShortcuts={mobileSideShortcuts}
          visible={visible}
          mobileInputTarget={mobileInputTarget}
          onActivateTerminalSurface={onActivateTerminalSurface}
          composerOpen={composerOpen}
          onComposerOpenChange={onComposerOpenChange}
          agentHistoryOpen={agentHistoryOpen}
          onAgentHistoryOpenChange={onAgentHistoryOpenChange}
          onOpenWorkspaceFile={onOpenWorkspaceFile}
          zenMode={zenMode}
          onExitZenMode={onExitZenMode}
        />
      </PaneScopeContext.Provider>
    );
  }

  const area = layout.area;
  const areaWidth = Math.max(1, area.width);
  const areaHeight = Math.max(1, area.height);
  const startPaneResize = (
    e: React.PointerEvent<HTMLDivElement>,
    split: PaneLayoutSplitSnapshot,
  ) => {
    if (e.button !== 0) return;
    const container = layoutRef.current;
    if (!container) return;
    e.preventDefault();
    e.stopPropagation();

    const bounds = container.getBoundingClientRect();
    const horizontal = split.direction === "right";
    const startAxis = horizontal ? e.clientX : e.clientY;
    const pointerPerpendicular = horizontal
      ? area.y +
        ((e.clientY - bounds.top) / Math.max(1, bounds.height)) * areaHeight
      : area.x +
        ((e.clientX - bounds.left) / Math.max(1, bounds.width)) * areaWidth;
    const splitPixelSize = horizontal
      ? (split.rect.width / areaWidth) * bounds.width
      : (split.rect.height / areaHeight) * bounds.height;
    const previousCursor = document.body.style.cursor;
    const previousUserSelect = document.body.style.userSelect;
    document.body.style.cursor = horizontal ? "col-resize" : "row-resize";
    document.body.style.userSelect = "none";
    // Capture the pointer so pointerup still reaches the window (and restores
    // cursor/user-select) even when released outside the browser window.
    try {
      e.currentTarget.setPointerCapture(e.pointerId);
    } catch {
      // Pointer capture is best-effort; window listeners still apply.
    }

    const finish = (event: PointerEvent) => {
      window.removeEventListener("pointerup", finish, true);
      window.removeEventListener("pointercancel", cancel, true);
      document.body.style.cursor = previousCursor;
      document.body.style.userSelect = previousUserSelect;

      const endAxis = horizontal ? event.clientX : event.clientY;
      const deltaPx = endAxis - startAxis;
      if (Math.abs(deltaPx) < 4) return;
      const dragSign = deltaPx > 0 ? 1 : -1;
      const target = resizeTargetForSplit(
        layout,
        split,
        dragSign,
        pointerPerpendicular,
      );
      if (!target) return;
      const amount = Math.min(
        0.5,
        Math.abs(deltaPx) / Math.max(1, splitPixelSize),
      );
      void store.resizePane(target.paneId, target.direction, amount);
    };
    const cancel = () => {
      window.removeEventListener("pointerup", finish, true);
      window.removeEventListener("pointercancel", cancel, true);
      document.body.style.cursor = previousCursor;
      document.body.style.userSelect = previousUserSelect;
    };
    window.addEventListener("pointerup", finish, true);
    window.addEventListener("pointercancel", cancel, true);
  };

  return (
    <PaneScopeContext.Provider value={scope}>
      <div ref={layoutRef} className="pane-layout" aria-label="Terminal panes">
        {visiblePanes.map((layoutPane) => {
          const rect = layoutPane.rect;
          const isActive = layoutPane.pane_id === activePaneId;
          return (
            <div
              key={mountKeyForPane(layoutPane.pane_id)}
              className={`pane-layout-cell ${isActive ? "is-active" : ""}`}
              data-pane-id={layoutPane.pane_id}
              style={{
                left: `${rectPercent(rect.x, area.x, areaWidth)}%`,
                top: `${rectPercent(rect.y, area.y, areaHeight)}%`,
                width: `${(rect.width / areaWidth) * 100}%`,
                height: `${(rect.height / areaHeight) * 100}%`,
              }}
              onPointerDownCapture={() => {
                if (!isActive) void store.focusPane(layoutPane.pane_id);
              }}
            >
              <TerminalView
                key={mountKeyForPane(layoutPane.pane_id)}
                paneId={layoutPane.pane_id}
                terminalTheme={terminalTheme}
                terminalFontFamily={terminalFontFamily}
                terminalFontScale={terminalFontScale}
                showMobileKeys={isActive}
                mobileShortcuts={mobileShortcuts}
                mobileSideShortcuts={mobileSideShortcuts}
                visible={visible}
                mobileInputTarget={mobileInputTarget}
                onActivateTerminalSurface={onActivateTerminalSurface}
                composerOpen={isActive ? composerOpen : false}
                onComposerOpenChange={
                  isActive ? onComposerOpenChange : undefined
                }
                agentHistoryOpen={isActive ? agentHistoryOpen : false}
                onAgentHistoryOpenChange={onAgentHistoryOpenChange}
                onOpenWorkspaceFile={onOpenWorkspaceFile}
                zenMode={isActive ? zenMode : false}
                onExitZenMode={onExitZenMode}
              />
            </div>
          );
        })}
        {layout.splits.map((split) => {
          const horizontal = split.direction === "right";
          const boundary = splitBoundaryFromPaneRects(layout.panes, split);
          return (
            <div
              key={split.id}
              className={`pane-resize-handle ${horizontal ? "is-vertical" : "is-horizontal"}`}
              style={
                horizontal
                  ? {
                      left: `${rectPercent(boundary, area.x, areaWidth)}%`,
                      top: `${rectPercent(split.rect.y, area.y, areaHeight)}%`,
                      height: `${(split.rect.height / areaHeight) * 100}%`,
                    }
                  : {
                      top: `${rectPercent(boundary, area.y, areaHeight)}%`,
                      left: `${rectPercent(split.rect.x, area.x, areaWidth)}%`,
                      width: `${(split.rect.width / areaWidth) * 100}%`,
                    }
              }
              onPointerDown={(event) => startPaneResize(event, split)}
              role="separator"
              aria-orientation={horizontal ? "vertical" : "horizontal"}
            />
          );
        })}
      </div>
    </PaneScopeContext.Provider>
  );
}

/**
 * The displayed workspace's overlay tab, laid out like any tab inside its
 * floating frame. Mounted once shown, then kept mounted (only hidden) so its
 * terminals stay attached and showing it again is instant.
 */
function OverlayTabHost({
  sheet,
  mobileInputTarget,
  onHide,
  onActivateTerminalSurface,
  terminalTheme,
  terminalFontFamily,
  terminalFontScale,
  mobileShortcuts,
  mobileSideShortcuts,
  onOpenWorkspaceFile,
}: {
  sheet: boolean;
  mobileInputTarget: HTMLElement | null;
  onHide: () => void;
  onActivateTerminalSurface: () => void;
  terminalTheme: ITheme;
  terminalFontFamily: string;
  terminalFontScale: number;
  mobileShortcuts: MobileTerminalShortcutRows;
  mobileSideShortcuts: MobileTerminalSideShortcuts;
  onOpenWorkspaceFile: (request: TerminalWorkspaceFileRequest) => void;
}) {
  useShortcutPreferences();
  const s = useStoreSelector(
    (state) => ({
      mounted: state.overlayMounted,
      open: state.overlayOpen,
      // The overlay's own pane the title bar's splits act on.
      paneId:
        state.overlaySelectedPaneId ?? state.overlayPanes[0]?.pane_id ?? null,
      tab: overlayTabOf(
        state.overlayTabs,
        state.workspaces.find((workspace) => workspace.focused)?.workspace_id,
      ),
    }),
    shallowEqual,
  );
  const [composerOpen, setComposerOpen] = useState(false);
  const [agentHistoryOpen, setAgentHistoryOpen] = useState(false);
  if (!s.mounted || (!s.tab && !s.open)) return null;
  const shortcut = shortcutLabel("overlay.toggle");
  return (
    <OverlayTabFrame
      open={s.open}
      sheet={sheet}
      title={s.tab ? tabName(s.tab) : OVERLAY_TAB_DEFAULT_LABEL}
      shortcut={shortcut === "Unassigned" ? "" : shortcut}
      onHide={onHide}
      onBackToTabs={() => {
        if (s.tab) void store.unmarkOverlayTab(s.tab.tab_id);
      }}
      onStop={() => {
        if (s.tab) requestCloseTab(s.tab.tab_id);
      }}
      onSplit={
        s.paneId
          ? (direction) => void store.splitPane(s.paneId!, direction)
          : undefined
      }
    >
      {s.tab ? (
        <TerminalPaneLayout
          key={s.tab.tab_id}
          scope="overlay"
          visible={s.open}
          mobileInputTarget={s.open ? mobileInputTarget : null}
          onActivateTerminalSurface={onActivateTerminalSurface}
          terminalTheme={terminalTheme}
          terminalFontFamily={terminalFontFamily}
          terminalFontScale={terminalFontScale}
          mobileShortcuts={mobileShortcuts}
          mobileSideShortcuts={mobileSideShortcuts}
          composerOpen={composerOpen}
          onComposerOpenChange={setComposerOpen}
          agentHistoryOpen={agentHistoryOpen}
          onAgentHistoryOpenChange={setAgentHistoryOpen}
          onOpenWorkspaceFile={onOpenWorkspaceFile}
          zenMode={false}
          onExitZenMode={() => {}}
        />
      ) : (
        <TerminalLoadingFallback label="Starting a shell" />
      )}
    </OverlayTabFrame>
  );
}

/** How long a dismissed new version notice stays hidden. */
const FRESHNESS_NOTICE_SNOOZE_MS = 10 * 60_000;

export default function App() {
  // Ranger showing a workspace or session switches this browser to it.
  useEffect(
    () =>
      onAssistantShow((show) => {
        void store.jumpToConnectionWorkspace(
          show.connection_id,
          show.workspace_id,
          show.pane_id,
        );
      }),
    [],
  );
  useShortcutPreferences();
  // Every connection's sessions paused by a usage limit, for their chips.
  useLimitPausesSync();
  const { snapshot: assistantSnapshot } = useAssistantState();
  const s = useStoreSelector(
    (state) => ({
      activeConnectionId: state.activeConnectionId,
      connectionGeneration: state.connectionGeneration,
      connections: state.connections,
      lastRefresh: state.lastRefresh,
      layout: state.layout,
      notice: state.notice,
      overlayOpen: state.overlayOpen,
      // The shown overlay's tab: a Space switch can show another one.
      overlayShownTabId: state.overlayOpen
        ? (overlayTabOf(
            state.overlayTabs,
            state.workspaces.find((workspace) => workspace.focused)
              ?.workspace_id,
          )?.tab_id ?? "")
        : null,
      overlayPanes: state.overlayPanes,
      panes: state.panes,
      pendingFocusWorkspaceId: state.pendingFocusWorkspaceId,
      recentPaneIds: state.recentPaneIds,
      selectedPaneId: state.selectedPaneId,
      status: state.status,
      tabs: state.tabs,
      updateInfo: state.updateInfo,
      updateInstalling: state.updateInstalling,
      workspaces: state.workspaces,
    }),
    shallowEqual,
  );
  const connectionClient = useConnectionClient();
  const { mobile, preferences: layoutPreferences } = useLayoutPreferences();
  useEffect(() => {
    activateTerminalComposerDraftScope(
      s.activeConnectionId,
      s.connectionGeneration,
      // Overlay panes keep their drafts too.
      s.lastRefresh > 0 ? [...s.panes, ...s.overlayPanes] : undefined,
      s.connections.find(
        (connection) => connection.id === s.activeConnectionId,
      ),
    );
  }, [
    s.activeConnectionId,
    s.connectionGeneration,
    s.panes,
    s.overlayPanes,
    s.connections,
    s.lastRefresh,
  ]);
  const [sidebarWidth, setSidebarWidth] = useState(loadSidebarWidth);
  const [createWorkspaceScope, setCreateWorkspaceScope] = useState<
    boolean | null
  >(null);
  const [mobileView, setMobileView] = useState<MobileView>("session");
  const [configuration, setConfiguration] =
    useState<ConfigurationSection | null>(null);
  const menuButtonRef = useRef<HTMLButtonElement>(null);
  const preferencesTrigger = useRef<HTMLButtonElement | null>(null);
  const closeConfiguration = useCallback(() => {
    const trigger = preferencesTrigger.current;
    preferencesTrigger.current = null;
    setConfiguration(null);
    window.requestAnimationFrame(() =>
      (trigger?.isConnected ? trigger : menuButtonRef.current)?.focus({
        preventScroll: true,
      }),
    );
  }, []);
  useSystemBack(configuration !== null, closeConfiguration, "page");
  const workspaceVisible =
    !configuration && (!mobile || mobileView === "session");
  useMarkAgentsSeen(workspaceVisible);
  useActivityPresence(workspaceVisible);
  const [assistantOpen, setAssistantOpen] = useState(false);
  const [taskInboxOpen, setTaskInboxOpen] = useState(false);
  const [unreadTaskCount, setUnreadTaskCount] = useState(0);
  const mobileMoreButtonRef = useRef<HTMLButtonElement>(null);
  const closeTaskInbox = () => setTaskInboxOpen(false);
  useSystemBack(taskInboxOpen, closeTaskInbox, "popup");
  const [assistantMounted, setAssistantMounted] = useState(false);
  const [assistantTaskTarget, setAssistantTaskTarget] =
    useState<RangerTaskNotificationTarget | null>(null);
  const consumeAssistantTaskTarget = useCallback(
    () => setAssistantTaskTarget(null),
    [],
  );
  const [assistantFloating, setAssistantFloating] = useState(
    () => roamgateLocalStorage.getItem("assistantPanelMode") !== "fixed",
  );
  const assistantVisible =
    assistantOpen && (!mobile || mobileView === "assistant");
  const assistantDocked = assistantVisible && (mobile || !assistantFloating);
  const [theme, setTheme] = useState<Theme>(() => loadTheme());
  const [systemTheme, setSystemTheme] = useState<ResolvedTheme>(() =>
    loadSystemTheme(),
  );
  const resolvedTheme: ResolvedTheme = theme === "system" ? systemTheme : theme;
  const [blackBackground, setBlackBackground] = useState(loadBlackBackground);
  const [accentColor, setAccentColor] = useState<AccentColor>(() =>
    loadAccentColor(),
  );
  const [uiScale, setUiScale] = useState<number>(() => loadUiScale());
  useVisualViewportCssVars(uiScale);
  const [terminalFontScale, setTerminalFontScale] = useState<number>(() =>
    loadTerminalFontScale(),
  );
  const [terminalFontName, setTerminalFontName] = useState<string>(() =>
    loadTerminalFontFamily(),
  );
  const terminalFontFamily = terminalFontFamilyStack(terminalFontName);
  const [mobileTerminalShortcuts, setMobileTerminalShortcuts] =
    useState<MobileTerminalShortcutRows>(loadMobileTerminalShortcuts);
  const [mobileTerminalSideShortcuts, setMobileTerminalSideShortcuts] =
    useState<MobileTerminalSideShortcuts>(loadMobileTerminalSideShortcuts);
  const [terminalThemeSelection, setTerminalThemeSelection] =
    useState<TerminalThemeSelection>(loadTerminalThemeSelection);
  const [customTerminalThemes, setCustomTerminalThemes] = useState<
    CustomTerminalTheme[]
  >(loadCustomTerminalThemes);
  const terminalTheme = useMemo(
    () =>
      resolveTerminalTheme(
        resolvedTheme,
        terminalThemeSelection,
        customTerminalThemes,
        blackBackground,
      ),
    [
      resolvedTheme,
      terminalThemeSelection,
      customTerminalThemes,
      blackBackground,
    ],
  );
  const [zenMode, setZenMode] = useState(loadZenMode);
  const companionCallOpen = useCompanionCallOpen();
  const [shortcutCheatSheetOpen, setShortcutCheatSheetOpen] = useState(false);
  const openShortcutCheatSheet = useCallback(
    () => setShortcutCheatSheetOpen(true),
    [],
  );
  const closeShortcutCheatSheet = useCallback(
    () => setShortcutCheatSheetOpen(false),
    [],
  );
  // Discard popup placement when the layout changes.
  useEffect(() => {
    setTaskInboxOpen(false);
    if (mobile) setShortcutCheatSheetOpen(false);
  }, [mobile]);
  const [sidebarHidden, setSidebarHidden] = useState(loadZenMode);
  // What the sidebar was doing before Zen hid it, restored when Zen ends.
  const sidebarBeforeZenRef = useRef(false);
  const [mobileTabSheetOpen, setMobileTabSheetOpen] = useState(false);
  const [mobileMoreOpen, setMobileMoreOpen] = useState(false);
  // The phone menu's Work entry wears the For you count.
  const [mobileInputTarget, setMobileInputTarget] =
    useState<HTMLDivElement | null>(null);
  useSystemBack(
    mobile && mobileMoreOpen,
    () => setMobileMoreOpen(false),
    "popup",
  );
  useEffect(() => setMobileMoreOpen(false), [mobileView]);
  const terminalComposerScopeKey = JSON.stringify([
    s.activeConnectionId,
    s.connectionGeneration,
  ]);
  useEffect(() => {
    setMobileTabSheetOpen(false);
    setMobileMoreOpen(false);
  }, [mobile, terminalComposerScopeKey]);
  const [openTerminalComposerScopeKey, setOpenTerminalComposerScopeKey] =
    useState<string | null>(null);
  const [paneJumpOpen, setPaneJumpOpen] = useState(false);
  const [paneJumpIndex, setPaneJumpIndex] = useState(0);
  // null keeps the most-recently-used list; a string switches to typed search.
  const [paneJumpSearch, setPaneJumpSearch] = useState<string | null>(null);
  /**
   * The switcher opened on the Work board (Option-K there): it lists the
   * workspaces with their boards, and a pick opens one's Work tab.
   */
  const [paneJumpWork, setPaneJumpWork] = useState(false);
  /**
   * The workspace a Work board pick goes to: its Work tab, once there (on
   * `project` when a project was picked, its coordinator's workspace).
   */
  const workJumpRef = useRef<{
    connectionId: string;
    workspaceId: string;
    project?: string;
  } | null>(null);
  // Pane search also lists agents on the other ready servers.
  const searchServerPanes = useAllServerAgentSessions(
    paneJumpSearch !== null,
  ).panes;
  const paneJumpModifierRef = useRef<"ctrlKey" | "altKey" | "metaKey" | null>(
    null,
  );
  const paneJumpIndexRef = useRef(0);
  const paneJumpRoundTripRef = useRef<PaneJumpRoundTrip | null>(null);
  const paneJumpReturnFocusRef = useRef<HTMLElement | null>(null);
  const [inspectorState, setInspectorState] =
    useState<WorkspaceInspectorState | null>(null);
  const inspectorStateRef = useRef<WorkspaceInspectorState | null>(null);
  /** The Work tab shows: Option-K switches its board then. */
  const workTabShownRef = useRef(false);
  /**
   * The Work items for you on the board the workspace shows, and on every
   * board: the navigation and the Work tab show it.
   */
  const workBadge = useWorkBadge(
    mobile || !sidebarHidden || !!inspectorState?.open,
  );
  const workForYou = workBadge.here;
  const resourceUiKey = connectionClientScopeKey(
    connectionClient,
    "resource-ui",
  );
  const {
    annotations: localAnnotations,
    scope: annotationScope,
    scopeRef: annotationScopeRef,
    sessionRef: annotationSessionRef,
    read: readAnnotationDraft,
    select: selectAnnotationDraft,
    update: updateAnnotationDraft,
  } = useReviewAnnotationDraft(resourceUiKey);
  const [annotationsOpen, setAnnotationsOpen] = useState(false);
  const reviewState = useReviewState();
  // A review is pinned to its workspace's Changes: the toggle shows it
  // there, and arriving in a workspace an agent opened one in shows it.
  // They survive a reload.
  const [changesPins, setChangesPins] = useState<Record<string, string>>(() =>
    readReviewMemory(CHANGES_PINS_KEY),
  );
  useEffect(() => {
    writeReviewMemory(CHANGES_PINS_KEY, changesPins);
  }, [changesPins]);
  const changesPinTimesRef = useRef<Record<string, string> | null>(null);
  changesPinTimesRef.current ??= readReviewMemory(CHANGES_PIN_TIMES_KEY);
  const focusedWorkspaceId =
    s.workspaces.find((w) => w.focused)?.workspace_id ?? "";
  const reviewPinKey = makeReviewPinKey(
    s.activeConnectionId ?? "",
    focusedWorkspaceId,
  );
  // Pins of reviews that moved, the stored ones too, are dropped; a
  // discarded review lets go of its workspace, and so does one opened since
  // from another workspace: Option+R then finds this one's own.
  useEffect(() => {
    // A loaded list publishes its sessions, which runs this again.
    setChangesPins((pins) =>
      livePins(pins, reviewState.summaries, loadedReviewConnections()),
    );
  }, [reviewState.summaries]);
  const changesPinned = changesPins[reviewPinKey];
  const changesPinnedSnapshot = changesPinned
    ? reviewState.summaries.get(changesPinned)
    : undefined;
  // The pin follows the workspace's latest active review: one with a
  // thread, a comment or new code since the pinned one's and since the pin
  // shows instead (a merge request reviewed days ago does not hide the
  // branch an agent answered on today).
  const changesPinnedId =
    changesPinned &&
    changesPinnedSnapshot &&
    pinHolds(reviewPinKey, changesPinnedSnapshot)
      ? followedPin(
          reviewPinKey,
          changesPinned,
          pinTime(
            changesPinTimesRef.current ?? {},
            reviewPinKey,
            changesPinned,
          ),
          reviewState.summaries,
        )
      : null;
  /** A review pinned to its workspace's Changes. Returns the pin's key. */
  const pinReviewForChanges = useCallback((sessionId: string) => {
    const current = store.get();
    const focused =
      current.workspaces.find((w) => w.focused)?.workspace_id ?? "";
    const snapshot = getReviewSummary(sessionId);
    const key = makeReviewPinKey(
      snapshot?.session.connectionId ?? current.activeConnectionId ?? "",
      snapshot?.session.workspaceId || focused,
    );
    setChangesPins((pins) =>
      pins[key] === sessionId ? pins : withLatest(pins, key, sessionId),
    );
    const times = withLatest(
      changesPinTimesRef.current ?? {},
      key,
      pinTimeValue(sessionId, new Date().toISOString()),
    );
    changesPinTimesRef.current = times;
    writeReviewMemory(CHANGES_PIN_TIMES_KEY, times);
    return key;
  }, []);
  /**
   * A review whose code is gone from its checkout (a root commit once
   * reviewed as `SHA^..SHA`, a deleted branch): no workspace keeps it
   * pinned, so the toggle finds the workspace's own review again.
   */
  const unpinChangesReview = useCallback((sessionId: string) => {
    setChangesPins((pins) => {
      const held = Object.entries(pins).filter(([, id]) => id === sessionId);
      if (!held.length) return pins;
      const kept = { ...pins };
      for (const [key] of held) delete kept[key];
      return kept;
    });
  }, []);
  /**
   * Workspaces an agent opened a review in while you were elsewhere:
   * arriving there shows it in Changes.
   */
  const changesArrivalsRef = useRef(new Set<string>());
  const changesPinsRef = useRef(changesPins);
  changesPinsRef.current = changesPins;
  // Set below, once the inspector's callbacks exist.
  const showReviewInChangesRef = useRef<(sessionId: string) => void>(() => {});
  /**
   * The review steps aside (Cmd+K, voice arrival, Go to the agent's pane):
   * an expanded inspector on the review is collapsed, a docked one left as
   * it is. Set below with the inspector's callbacks.
   */
  const stepReviewAsideRef = useRef<() => void>(() => {});
  // Arriving in a workspace an agent opened a review in shows it, unless
  // voice chat brought you there: the agent's chat shows, the review steps
  // aside (Option+R brings it back).
  // biome-ignore lint/correctness/useExhaustiveDependencies: on change only
  useEffect(() => {
    const voice = takeVoiceArrival(
      s.activeConnectionId ?? "",
      focusedWorkspaceId,
    );
    const key = makeReviewPinKey(
      s.activeConnectionId ?? "",
      focusedWorkspaceId,
    );
    const arrived = changesArrivalsRef.current.delete(key);
    if (!voice && !arrived) return;
    // Once the inspector has followed the workspace (its effect runs
    // later in this commit).
    window.setTimeout(() => {
      if (voice) stepReviewAsideRef.current();
      else {
        const pinned = changesPinsRef.current[key];
        if (pinned) showReviewInChangesRef.current(pinned);
      }
    }, 0);
  }, [focusedWorkspaceId, s.activeConnectionId]);
  useEffect(() => {
    if (annotationsOpen) setAssistantOpen(false);
  }, [annotationsOpen]);
  const [annotationsFloating, setAnnotationsFloating] = useState(
    () => roamgateLocalStorage.getItem("annotationPanelMode") !== "fixed",
  );
  const annotationsDocked = annotationsOpen && (mobile || !annotationsFloating);
  const toggleAnnotationsFloating = () => {
    const next = !annotationsFloating;
    setAnnotationsFloating(next);
    try {
      roamgateLocalStorage.setItem(
        "annotationPanelMode",
        next ? "floating" : "fixed",
      );
    } catch {
      store.notify({
        kind: "error",
        message: "Annotation layout could not be saved",
        detail: "The layout applies until this page reloads.",
      });
    }
  };
  const [focusedAnnotationId, setFocusedAnnotationId] = useState<string | null>(
    null,
  );
  const [annotationPreferredPaneId, setAnnotationPreferredPaneId] = useState<
    string | undefined
  >();
  const [deliveredPaneId, setDeliveredPaneId] = useState<string | null>(null);
  const [annotationDeliveryBusy, setAnnotationDeliveryBusy] = useState(false);
  const annotationAwaitingFocusRef = useRef<ResourceScope | null>(null);
  const inspectorFocusRequestRef = useRef<{
    state: WorkspaceInspectorState;
    source: Element | null;
  } | null>(null);
  const finishInspectorFocus = useCallback(() => {
    const request = inspectorFocusRequestRef.current;
    if (!request) return;
    if (inspectorStateRef.current !== request.state || !request.state.open) {
      inspectorFocusRequestRef.current = null;
      return;
    }
    const target = document.querySelector<HTMLElement>(
      '.workspace-inspector-tabs [role="tab"][aria-selected="true"]',
    );
    if (focusIfUnchanged(target, request.source)) {
      inspectorFocusRequestRef.current = null;
    }
  }, []);
  const inspectorReturnFocusRef = useRef<HTMLElement | null>(null);
  const pendingInspectorRequestRef = useRef<WorkspaceInspectorRequest | null>(
    null,
  );
  const inspectorStageRef = useRef<HTMLDivElement | null>(null);
  const inspectorResizeFrameRef = useRef<number | null>(null);
  const [activeDiff, setActiveDiff] = useState<ActiveDiffSelection>(
    emptyActiveDiffSelection,
  );
  const [activeFilePreview, setActiveFilePreviewState] =
    useState<ActiveFilePreviewSelection>(emptyActiveFilePreviewSelection);
  const setActiveFilePreview = useCallback(
    (selection: ActiveFilePreviewSelection) => {
      const scope = inspectorStateRef.current?.scope;
      let next = selection;
      if (scope && selection.entry) {
        // Kept where it really is: a tab of a workspace without a checkout
        // is written once the root it was read from is known.
        const path = keptFilePath(
          scope,
          selection.entry.path,
          selection.preview,
        );
        if (path !== undefined) {
          if (path !== selection.entry.path) {
            next = { ...selection, entry: { ...selection.entry, path } };
            // A tab kept by its relative path before: kept in its place.
            writeResourceFileTabs(
              roamgateLocalStorage,
              scope,
              renameResourceFileTab(
                readResourceFileTabs(roamgateLocalStorage, scope),
                selection.entry.path,
                path,
              ),
            );
          }
          writeResourceFileSelection(roamgateLocalStorage, scope, path);
        }
      }
      setActiveFilePreviewState(next);
    },
    [],
  );
  const fileQuickOpenRequestRef = useRef(0);
  const resourceRuntimeKeyRef = useRef(resourceUiKey);
  const focusedWorkspace = s.workspaces.find((w) => w.focused);
  const focusedWorkspaceTabCount = focusedWorkspace
    ? s.tabs.filter((tab) => tab.workspace_id === focusedWorkspace.workspace_id)
        .length
    : 0;
  // Another pane in the focused workspace has an agent blocked on the user.
  const focusedWorkspaceAttention = focusedWorkspace
    ? s.panes.some(
        (pane) =>
          pane.workspace_id === focusedWorkspace.workspace_id &&
          !pane.focused &&
          agentStateKind(pane.agent_status) === "blocked",
      )
    : false;
  useEffect(() => {
    // Drop mobile-only controls when their context disappears so they cannot
    // stay active invisibly or resurface when the mobile layout returns.
    if (!mobile) setMobileTabSheetOpen(false);
    if (!mobile) setMobileMoreOpen(false);
    if (!mobile) setOpenTerminalComposerScopeKey(null);
  }, [mobile, focusedWorkspace]);
  useEffect(() => {
    setOpenTerminalComposerScopeKey(null);
  }, [terminalComposerScopeKey]);
  const activePaneId = activePaneIdForSnapshot(s);
  const activePane = activePaneId
    ? s.panes.find((pane) => pane.pane_id === activePaneId)
    : undefined;
  const openedAgentTerminalId = paneHasAgentHistory(activePane)
    ? activePane.terminal_id
    : undefined;
  useEffect(() => {
    if (!activePaneId || !openedAgentTerminalId) return;
    markAgentOpened(s.activeConnectionId, {
      pane_id: activePaneId,
      terminal_id: openedAgentTerminalId,
    });
  }, [s.activeConnectionId, activePaneId, openedAgentTerminalId]);
  const activeTerminalComposerDraftKey =
    activePaneId && activePane?.terminal_id
      ? terminalComposerDraftKey(
          s.activeConnectionId,
          s.connectionGeneration,
          activePaneId,
          activePane.terminal_id,
        )
      : null;
  const terminalComposerOpen =
    mobile &&
    openTerminalComposerScopeKey === terminalComposerScopeKey &&
    activeTerminalComposerDraftKey !== null;
  const setTerminalComposerOpen = useCallback(
    (open: boolean) => {
      setOpenTerminalComposerScopeKey(open ? terminalComposerScopeKey : null);
    },
    [terminalComposerScopeKey],
  );
  const connectionSessions = useConnectionSessions();
  const paneJumpScope = usePaneJumpScope();
  const paneJumpListScope: PaneJumpScope = paneJumpWork
    ? "workspaces"
    : paneJumpScope;
  // Most-recent-first workspaces across every connection, for the switcher.
  // Kept in this browser so a reload still goes back where you were.
  const [workspaceHistory, setWorkspaceHistory] =
    useState<readonly string[]>(readWorkspaceHistory);
  useEffect(() => {
    try {
      roamgateLocalStorage.setItem(
        WORKSPACE_HISTORY_STORAGE_KEY,
        JSON.stringify(workspaceHistory),
      );
    } catch {
      /* The switcher still works for this page without storage. */
    }
  }, [workspaceHistory]);
  // And when, so that a workspace this browser visited ranks against the
  // last look at another one's agents, on any device.
  const [workspaceVisitedAt, setWorkspaceVisitedAt] =
    useState<WorkspaceVisitTimes>(readWorkspaceVisitTimes);
  useEffect(() => {
    try {
      roamgateLocalStorage.setItem(
        WORKSPACE_VISIT_TIMES_STORAGE_KEY,
        JSON.stringify(workspaceVisitedAt),
      );
    } catch {
      /* The switcher still works for this page without storage. */
    }
  }, [workspaceVisitedAt]);
  const visitWorkspace = useCallback(
    (connectionId: string, workspaceId: string) => {
      const key = workspaceHistoryKey(connectionId, workspaceId);
      setWorkspaceHistory((history) => recordWorkspaceVisit(history, key));
      setWorkspaceVisitedAt((times) =>
        recordWorkspaceVisitTime(times, key, Date.now()),
      );
    },
    [],
  );
  const visitedWorkspaceId = activePane?.workspace_id;
  useEffect(() => {
    if (!visitedWorkspaceId) return;
    const connectionId = s.activeConnectionId;
    // Switching connections first shows the workspace that connection last
    // displayed. Count only a workspace that stays; switcher jumps record
    // their endpoints directly.
    const timer = setTimeout(
      () => visitWorkspace(connectionId, visitedWorkspaceId),
      WORKSPACE_VISIT_SETTLE_MS,
    );
    return () => clearTimeout(timer);
  }, [s.activeConnectionId, visitedWorkspaceId, visitWorkspace]);
  const paneJumpListed = useMemo(() => {
    const snapshot = {
      layout: s.layout,
      panes: s.panes,
      recentPaneIds: s.recentPaneIds,
      tabs: s.tabs,
      workspaces: s.workspaces,
    };
    const history = {
      activeConnectionId: s.activeConnectionId,
      keys: workspaceHistory,
      visitedAt: workspaceVisitedAt,
    };
    if (paneJumpSearch === null)
      return withWaitsOn(
        paneJumpEntries(
          snapshot,
          activePaneId,
          connectionSessions,
          paneJumpListScope,
          history,
        ),
        s.activeConnectionId,
        reviewState.prompts,
      );
    // Connections already read for the all-connections view list every pane
    // themselves; the server agent search only adds the others.
    const listedConnectionIds = new Set(
      connectionSessions
        .filter((view) => !view.active)
        .map((view) => view.connection.id),
    );
    const serverPanes = searchServerPanes.filter(
      (pane) => !listedConnectionIds.has(pane.connectionId),
    );
    const multiServer =
      listedConnectionIds.size > 0 ||
      serverPanes.some((pane) => pane.connectionId !== s.activeConnectionId);
    const activeServerLabel = multiServer
      ? s.connections.find(
          (connection) => connection.id === s.activeConnectionId,
        )?.label
      : undefined;
    const results = [
      ...paneSearchEntries(
        snapshot,
        paneJumpSearch,
        activePaneId,
        connectionSessions,
        paneJumpListScope,
        history,
        activeServerLabel,
      ),
      ...serverPaneSearchEntries(
        sortAgentPanes(serverPanes, [], "attention"),
        paneJumpSearch,
        s.activeConnectionId,
        paneJumpListScope,
        history,
      ),
    ];
    return withWaitsOn(
      // One ranking for every server's matches: `tasks` on another server
      // comes before this one's directories that hold the word.
      paneJumpSearch.trim() ? needsYouFirst(results) : results,
      s.activeConnectionId,
      reviewState.prompts,
    );
  }, [
    reviewState.prompts,
    activePaneId,
    connectionSessions,
    paneJumpListScope,
    paneJumpSearch,
    searchServerPanes,
    s.activeConnectionId,
    s.connections,
    s.layout,
    s.panes,
    s.recentPaneIds,
    s.tabs,
    s.workspaces,
    workspaceHistory,
    workspaceVisitedAt,
  ]);
  const paneJumpOptions = useMemo(() => {
    const board = paneJumpWork ? latestWorkBoard() : null;
    if (!board) return paneJumpListed;
    const workspaceById = new Map(
      s.workspaces.map((workspace) => [workspace.workspace_id, workspace]),
    );
    return paneJumpListed.map((entry): PaneJumpEntry => {
      const connectionId =
        entry.connectionId ??
        entry.source?.connectionId ??
        s.activeConnectionId;
      const here =
        connectionId === s.activeConnectionId
          ? workspaceById.get(entry.workspaceId)
          : undefined;
      const workspace = here
        ? workWorkspaceOf(connectionId, here, s.panes)
        : {
            connectionId,
            workspaceId: entry.workspaceId,
            label: entry.title,
            checkoutPath: null,
            repoRoot: null,
            cwds: entry.cwd ? [entry.cwd] : [],
            paneIds: [entry.paneId],
          };
      return { ...entry, work: workSwitchLine(workspace, board) };
    });
  }, [
    paneJumpListed,
    paneJumpWork,
    s.activeConnectionId,
    s.panes,
    s.workspaces,
  ]);
  // The workspaces whose agent needs the user, on every connection.
  const needsYouCount = useMemo(
    () =>
      paneSearchEntries(
        {
          layout: s.layout,
          panes: s.panes,
          recentPaneIds: s.recentPaneIds,
          tabs: s.tabs,
          workspaces: s.workspaces,
        },
        NEEDS_YOU_QUERY,
        activePaneId,
        connectionSessions,
        "workspaces",
      ).length,
    [
      activePaneId,
      connectionSessions,
      s.layout,
      s.panes,
      s.recentPaneIds,
      s.tabs,
      s.workspaces,
    ],
  );
  const activePaneHasAgent = paneHasAgentHistory(activePane);
  // Saved chat histories follow the open agent panes the connection reports.
  useEffect(() => {
    if (s.status !== "connected" || s.panes.length === 0) return;
    const connectionId = s.activeConnectionId;
    const panes = s.panes.filter(paneHasAgentHistory);
    void agentHistoryCache.then((cache) =>
      cache.pruneAgentHistoryCache(
        connectionId,
        new Set(
          panes.map((pane) =>
            cache.agentHistoryCacheKey(connectionId, pane.pane_id, pane.agent),
          ),
        ),
      ),
    );
  }, [s.activeConnectionId, s.panes, s.status]);
  // One view per mode: a Claude pane's chat shows only in conversation
  // mode, so its Chat and Terminal buttons offer the switch instead.
  const chosenPaneView = usePaneView(s.activeConnectionId, activePane?.pane_id);
  const activeClaude =
    isConversationAgent(activePane?.agent) ||
    (!!activePane && !activePane.agent && chosenPaneView === "chat");
  const activeConversation = useAgentChat(
    connectionClient,
    activePane?.pane_id,
    activeClaude,
  );
  const activeShown = paneShownView({
    agent: true,
    claude: activeClaude,
    chat: activeConversation,
    stored: storedPaneView(s.activeConnectionId, activePane?.pane_id),
    chosen: chosenPaneView,
  });
  const activeModeBound = activeShown.modeBound;
  const activePaneChat = activeShown.view === "chat";
  /** Offers the switch of a Claude pane's mode, on a phone. */
  const offerActiveModeSwitch = (to: "conversation" | "terminal") => {
    if (!activePane) return;
    const kind = agentStateKind(activePane.agent_status);
    const chat = activeConversation?.state;
    offerModeSwitch({
      connectionId: connectionClient.connectionId,
      paneId: activePane.pane_id,
      to,
      agent: chat?.agent ?? activePane.agent,
      busy:
        to === "conversation"
          ? kind === "working" || kind === "blocked"
          : chat?.status === "working" ||
            chat?.status === "starting" ||
            chat?.status === "blocked" ||
            !!chat?.queue.length,
    });
  };
  const historyInspectorOpen =
    inspectorState?.open === true && inspectorState.view === "history";
  workTabShownRef.current =
    inspectorState?.open === true &&
    inspectorState.view === "work" &&
    (!mobile || mobileView === "work");
  const historyInspectorVisible =
    historyInspectorOpen && (!mobile || mobileView === "history");
  const agentHistoryOpen =
    historyInspectorVisible &&
    (!inspectorState.originPaneId ||
      inspectorState.originPaneId === activePane?.pane_id);
  const inspectorOriginPane = inspectorState?.originPaneId
    ? s.panes.find((pane) => pane.pane_id === inspectorState.originPaneId)
    : undefined;
  const inspectorHistoryPaneCandidate =
    inspectorOriginPane ??
    (inspectorState?.view === "history" && inspectorState.originPaneId
      ? undefined
      : activePane);
  const inspectorWorkspace = inspectorState
    ? resolveWorkspaceForScope(inspectorState.scope, s.workspaces)
    : undefined;
  const inspectorHistoryPane =
    inspectorHistoryPaneCandidate?.workspace_id ===
    inspectorWorkspace?.workspace_id
      ? inspectorHistoryPaneCandidate
      : undefined;
  const mobileHistoryPaneId =
    mobile && historyInspectorVisible
      ? inspectorHistoryPane?.pane_id
      : undefined;
  // A phone's chat opened for another pane withholds the message box until
  // that pane has focus, the latest request winning, so nothing typed goes
  // to the pane being left. A focus landing on a pane outside the requests
  // (picked some other way) ends the wait.
  const [mobileChatTarget, setMobileChatTarget] = useState<{
    key: string;
    paneId: string;
    from: string | undefined;
    requested: string[];
  } | null>(null);
  const mobileChatPending =
    mobile &&
    mobileChatTarget?.key === resourceUiKey &&
    mobileChatTarget.paneId !== activePaneId &&
    s.panes.some((pane) => pane.pane_id === mobileChatTarget.paneId);
  useEffect(() => {
    if (!mobileChatTarget) return;
    if (
      mobileChatTarget.key !== resourceUiKey ||
      mobileChatTarget.paneId === activePaneId ||
      (activePaneId !== mobileChatTarget.from &&
        !mobileChatTarget.requested.includes(activePaneId ?? ""))
    )
      setMobileChatTarget(null);
  }, [activePaneId, mobileChatTarget, resourceUiKey]);
  const historyInputPending =
    mobileChatPending ||
    (mobile && historyInspectorVisible && mobileHistoryPaneId !== activePaneId);
  useEffect(() => {
    if (
      mobileHistoryPaneId &&
      mobileHistoryPaneId !== activePaneIdForSnapshot(store.get())
    )
      void store.focusPane(mobileHistoryPaneId);
  }, [mobileHistoryPaneId, resourceUiKey]);
  const annotationStorageKey = annotationScope
    ? annotationDraftStorageKey(annotationScope)
    : null;
  const annotationWorkspace = annotationScope
    ? resolveWorkspaceForScope(annotationScope, s.workspaces)
    : undefined;
  const heldComments = useHeldFeedback(
    s.activeConnectionId,
    annotationWorkspace?.workspace_id,
  );
  // The annotations panel's workspace's reviews, whose threads it lists.
  const annotationReviews = useReviewSnapshots(
    s.activeConnectionId && annotationWorkspace
      ? {
          connectionId: s.activeConnectionId,
          workspaceId: annotationWorkspace.workspace_id,
        }
      : null,
  );
  const heldAnnotations = heldComments.annotations;
  // One list: the review threads held for Send, and any note the server
  // has not taken yet, kept in this browser so it is never lost.
  const annotations = useMemo(
    () => [...localAnnotations, ...heldAnnotations],
    [localAnnotations, heldAnnotations],
  );
  const annotationAgentPanes = useMemo(
    () =>
      reviewAgentPanes(
        s.panes,
        annotationWorkspace?.workspace_id ?? "",
        annotationPreferredPaneId,
      ),
    [annotationPreferredPaneId, annotationWorkspace?.workspace_id, s.panes],
  );
  const commitAnnotations = useCallback(
    (
      update:
        | ReviewAnnotation[]
        | ((current: ReviewAnnotation[]) => ReviewAnnotation[]),
    ) => {
      if (!annotationScope) return;
      updateAnnotationDraft(annotationScope, update);
    },
    [annotationScope, updateAnnotationDraft],
  );
  const setAnnotationDraftScope = useCallback(
    (scope: ResourceScope, open = false, preferredPaneId?: string) => {
      const changed = selectAnnotationDraft(scope);
      setAnnotationsOpen(open);
      if (changed) {
        setFocusedAnnotationId(null);
        setAnnotationPreferredPaneId(preferredPaneId);
        setDeliveredPaneId(null);
        setAnnotationDeliveryBusy(false);
      } else if (preferredPaneId !== undefined) {
        setAnnotationPreferredPaneId(preferredPaneId);
      }
    },
    [selectAnnotationDraft],
  );

  // What the review toggle opened Changes over:
  // set while Changes shows the review the toggle put there, dropped as
  // soon as the inspector leaves that Changes by any other way.
  const reviewToggleReturnRef = useRef<{
    owner: string;
    open: boolean;
    view: InspectorView;
    expanded: boolean;
    focus: HTMLElement | null;
  } | null>(null);
  const commitInspectorState = useCallback(
    (
      next: WorkspaceInspectorState | null,
      // false when put away by a switch to a workspace that has it hidden:
      // the one left keeps it shown.
      remember = true,
    ) => {
      const previous = inspectorStateRef.current;
      inspectorStateRef.current = next;
      setInspectorState(next);
      const toggled = reviewToggleReturnRef.current;
      if (
        toggled &&
        (!next?.open ||
          next.view !== "changes" ||
          resourceOwnerKey(next.scope) !== toggled.owner)
      )
        reviewToggleReturnRef.current = null;
      // Shown or hidden by the user: in that workspace only.
      if (
        remember &&
        next &&
        (previous?.open !== next.open ||
          previous.scope.connectionId !== next.scope.connectionId ||
          previous.scope.workspaceId !== next.scope.workspaceId)
      )
        rememberInspectorShown(
          roamgateLocalStorage,
          next.scope.connectionId,
          next.scope.workspaceId,
          next.open,
        );
    },
    [],
  );
  const updateInspectorState = useCallback(
    (
      update: (
        current: WorkspaceInspectorState | null,
      ) => WorkspaceInspectorState | null,
    ) => commitInspectorState(update(inspectorStateRef.current)),
    [commitInspectorState],
  );
  const activateTerminalSurface = useCallback(() => {
    setMobileMoreOpen(false);
    updateInspectorState((current) =>
      current && (mobile || current.expanded)
        ? { ...current, open: false }
        : current,
    );
    setAnnotationsOpen(false);
    setMobileView("session");
    if (!mobile) {
      requestAnimationFrame(() => {
        activeTerminalInput(document)?.focus({ preventScroll: true });
      });
    }
  }, [mobile, updateInspectorState]);
  /**
   * The phone's list of workspaces put away (Back, its button, the
   * workspace already shown picked): back to the inspector's view it was
   * opened over (the Work board's switch), else to the session.
   */
  const leaveWorkspaces = useCallback(() => {
    const shown = inspectorStateRef.current;
    if (mobile && shown?.open) {
      setMobileView(shown.view);
      return;
    }
    activateTerminalSurface();
  }, [activateTerminalSurface, mobile]);
  // The overlay shortcut: show the Space's overlay tab, or hide it and give
  // the keyboard back to the displayed tab's pane.
  const hideOverlayTab = useCallback(() => {
    void store.hideOverlay();
    if (!mobile)
      requestAnimationFrame(() => {
        activeTerminalInput(document)?.focus({ preventScroll: true });
      });
  }, [mobile]);
  const toggleOverlayTab = useCallback(() => {
    if (store.get().overlayOpen) {
      hideOverlayTab();
      return;
    }
    if (mobile) {
      setMobileMoreOpen(false);
      setMobileTabSheetOpen(false);
      setMobileView("session");
    }
    void store.showOverlay();
  }, [hideOverlayTab, mobile]);
  // The phone's Back puts the overlay sheet away.
  useSystemBack(mobile && s.overlayOpen, hideOverlayTab, "panel");
  // Every show, by the shortcut, a menu, a reload or a switch to a Space
  // whose overlay is shown, puts the keyboard in the overlay's active pane
  // once it can take it. Not on a phone, where focusing would raise the
  // on-screen keyboard.
  const overlayShownTabId = s.overlayShownTabId;
  useEffect(() => {
    if (overlayShownTabId === null || mobile) return;
    return focusShownOverlay({
      document,
      frame: () => document.querySelector(".overlay-tab[data-open]"),
      input: () => overlayPaneInput(document),
      open: () => store.get().overlayOpen,
      requestFrame: (callback) => requestAnimationFrame(callback),
      cancelFrame: (id) => cancelAnimationFrame(id),
      now: () => performance.now(),
    });
  }, [overlayShownTabId, mobile]);
  // The phone's Back closes the tab sheet, then returns from Workspaces,
  // Files, Changes, Assistant or Annotations to the session.
  useSystemBack(
    mobileTabSheetOpen,
    () => setMobileTabSheetOpen(false),
    "popup",
  );
  useSystemBack(
    mobileView !== "session",
    mobileView === "workspaces" ? leaveWorkspaces : activateTerminalSurface,
    "panel",
  );
  const toggleSidebar = useCallback(() => {
    setMobileView("session");
    setSidebarHidden((value) => !value);
  }, []);
  // Entering Zen hides the sidebar; leaving Zen puts it back as it was. In
  // between, the sidebar toggles on its own without disturbing Zen.
  const applyZenMode = useCallback(
    (next: boolean) => {
      if (next === zenMode) return;
      if (next) sidebarBeforeZenRef.current = sidebarHidden;
      setSidebarHidden(next ? true : sidebarBeforeZenRef.current);
      setZenMode(next);
    },
    [sidebarHidden, zenMode],
  );
  const toggleZenMode = useCallback(
    () => applyZenMode(!zenMode),
    [applyZenMode, zenMode],
  );
  const hideWorkspaceSearch = useCallback(() => {
    leaveWorkspaces();
    if (document.activeElement instanceof HTMLElement)
      document.activeElement.blur();
  }, [leaveWorkspaces]);
  const showWorkspaceList = useCallback(() => {
    setSidebarHidden(false);
    setWorkspaceTreeShown(readWorkspaceSheetAll());
    setMobileView("workspaces");
  }, []);
  const openWorkspaces = useCallback(() => {
    if (mobile) {
      // Shown now, so the search takes focus within the tap: a phone opens
      // its keyboard only for a focus its user's gesture made.
      // It opens on the list it showed last in this browser.
      flushSync(showWorkspaceList);
      document
        .querySelector<HTMLInputElement>(".workspace-search input")
        ?.focus({ preventScroll: true });
      return;
    }
    setSidebarHidden(false);
    requestAnimationFrame(() => {
      document.querySelector<HTMLElement>(".workspace-tree-panel")?.focus();
    });
  }, [mobile, showWorkspaceList]);
  // The Work board's switch (a phone's head): the list, over the board; a
  // workspace picked there shows its board (the inspector follows it).
  useEffect(() => {
    window.addEventListener(WORKSPACES_OPEN_EVENT, openWorkspaces);
    return () =>
      window.removeEventListener(WORKSPACES_OPEN_EVENT, openWorkspaces);
  }, [openWorkspaces]);
  const loadInspectorFilePreview = useCallback(
    (
      workspaceId: string,
      entry: FileExplorerEntry,
      fragment?: string,
      line?: number,
      rendered?: boolean,
      lspVersionNote?: string,
    ) => {
      const requestId = fileQuickOpenRequestRef.current + 1;
      fileQuickOpenRequestRef.current = requestId;
      // A site's page is shown by the preview itself, no file to read.
      const site = /^https?:\/\//i.test(entry.path);
      setActiveFilePreview({
        entry,
        fragment,
        line,
        ...(rendered ? { rendered } : {}),
        ...(lspVersionNote ? { lspVersionNote } : {}),
        preview: null,
        loading: !site,
        error: null,
      });
      if (site) return;
      void requestFilePreview(workspaceId, entry.path, {
        client: connectionClient,
        refresh: true,
      })
        .then((preview) => {
          if (
            !connectionClient.isCurrent() ||
            fileQuickOpenRequestRef.current !== requestId
          ) {
            return;
          }
          setActiveFilePreview({
            entry,
            fragment,
            line,
            ...(rendered ? { rendered } : {}),
            ...(lspVersionNote ? { lspVersionNote } : {}),
            preview,
            loading: false,
            error: null,
          });
        })
        .catch((error) => {
          if (
            !connectionClient.isCurrent() ||
            fileQuickOpenRequestRef.current !== requestId
          ) {
            return;
          }
          setActiveFilePreview({
            entry,
            fragment,
            line,
            ...(rendered ? { rendered } : {}),
            ...(lspVersionNote ? { lspVersionNote } : {}),
            preview: null,
            loading: false,
            error: error instanceof Error ? error.message : String(error),
          });
        });
    },
    [connectionClient, setActiveFilePreview],
  );
  const openInspector = useCallback(
    (
      view: InspectorView,
      workspaceId?: string,
      options: OpenInspectorOptions = {},
    ) => {
      const snapshot = store.get();
      const workspace = workspaceId
        ? snapshot.workspaces.find(
            (candidate) => candidate.workspace_id === workspaceId,
          )
        : snapshot.workspaces.find((candidate) => candidate.focused);
      if (!workspace) {
        store.notify({
          kind: "error",
          message: `Cannot open ${VIEW_TABS[view].label}`,
          detail: "The target workspace is no longer open.",
        });
        return;
      }

      const focusInspector = options.focusInspector ?? true;
      inspectorReturnFocusRef.current =
        focusInspector && document.activeElement instanceof HTMLElement
          ? document.activeElement
          : null;
      const scope = resourceScopeForWorkspace(
        connectionClient.connectionId,
        workspace,
      );
      if (
        !annotationScopeRef.current ||
        annotationScopeRef.current.workspaceId !== scope.workspaceId ||
        !sameResourceOwner(annotationScopeRef.current, scope)
      ) {
        setAnnotationDraftScope(scope, annotationsOpen);
      }
      const current = inspectorStateRef.current;
      const sameOwner = !!current && sameResourceOwner(current.scope, scope);
      const stageWidth = inspectorStageRef.current?.clientWidth ?? 0;
      const preferences = readInspectorPreferences(
        roamgateLocalStorage,
        scope,
        {
          rightSize: stageWidth > 0 ? stageWidth * 0.42 : undefined,
        },
      );
      const dock = sameOwner ? current.dock : preferences.dock;
      const preferredSize = sameOwner
        ? current.size
        : dock === "right"
          ? preferences.rightSize
          : preferences.bottomSize;
      const stageHeight = inspectorStageRef.current?.clientHeight ?? 0;
      const clampToDock =
        (dock === "right" && stageWidth >= INSPECTOR_DOCK_WIDTH) ||
        (dock === "bottom" && stageHeight > 0);
      const size = clampToDock
        ? Math.min(
            preferredSize,
            inspectorMaximumSize(dock, stageWidth, stageHeight),
          )
        : preferredSize;
      const originPane = options.originPaneId
        ? snapshot.panes.find((pane) => pane.pane_id === options.originPaneId)
        : snapshot.panes.find(
            (pane) =>
              pane.workspace_id === workspace.workspace_id && pane.focused,
          );
      const returnTabId =
        originPane?.tab_id ?? workspace.active_tab_id ?? current?.returnTabId;
      const nextState: WorkspaceInspectorState = {
        scope,
        open: true,
        view,
        dock,
        size,
        // Opening (not switching views while open): expanded when asked.
        expanded:
          (!current?.open && inspectorOpensExpanded()) ||
          (sameOwner ? current.expanded : preferences.expanded),
        returnTabId,
        originPaneId: options.originPaneId,
        initialDirectory: options.initialDirectory,
        activityRequest: options.activityRequest,
      };

      if (!workspace.focused) void store.focusWorkspace(workspace.workspace_id);
      if (!sameOwner) {
        fileQuickOpenRequestRef.current += 1;
        setActiveDiff(emptyActiveDiffSelection());
        setActiveFilePreview(emptyActiveFilePreviewSelection());
      }
      inspectorFocusRequestRef.current = focusInspector
        ? { state: nextState, source: document.activeElement }
        : null;
      commitInspectorState(nextState);
      writeInspectorPreferences(roamgateLocalStorage, nextState);
      if (mobile) setMobileView(view);
      if (focusInspector) requestAnimationFrame(finishInspectorFocus);

      const selectedPath =
        options.path ??
        (view === "files" && options.initialDirectory === undefined
          ? readResourceFileSelection(roamgateLocalStorage, scope)
          : undefined);
      if (view === "files" && !selectedPath) {
        fileQuickOpenRequestRef.current += 1;
        setActiveFilePreview(emptyActiveFilePreviewSelection());
      }
      if (view !== "files" || !selectedPath) return;
      const entry = options.entry ?? inspectorFileEntry(selectedPath);
      loadInspectorFilePreview(
        workspace.workspace_id,
        entry,
        options.fragment,
        options.line,
        options.rendered,
        options.lspVersionNote,
      );
    },
    [
      commitInspectorState,
      connectionClient.connectionId,
      finishInspectorFocus,
      loadInspectorFilePreview,
      setActiveFilePreview,
      mobile,
      annotationsOpen,
      annotationScopeRef,
      setAnnotationDraftScope,
    ],
  );
  const openAnnotations = useCallback(
    (workspaceId?: string, preferredPaneId?: string) => {
      const snapshot = store.get();
      const workspace = workspaceId
        ? snapshot.workspaces.find(
            (candidate) => candidate.workspace_id === workspaceId,
          )
        : snapshot.workspaces.find((candidate) => candidate.focused);
      if (!workspace) return;
      const scope = resourceScopeForWorkspace(
        connectionClient.connectionId,
        workspace,
      );
      setAnnotationDraftScope(scope, true, preferredPaneId);
      annotationAwaitingFocusRef.current = workspace.focused ? null : scope;
      if (!workspace.focused) void store.focusWorkspace(workspace.workspace_id);
      if (mobile) setMobileView("annotations");
    },
    [connectionClient.connectionId, mobile, setAnnotationDraftScope],
  );
  useEffect(() => startReviewClient(), []);
  // A notification's link to a work item opens the board on it.
  useEffect(() => watchWorkHash(), []);
  // A link to a review's comment opens the review there, on this
  // connection.
  useEffect(() => {
    void s.activeConnectionId;
    return watchReviewHash(() => store.get().activeConnectionId);
  }, [s.activeConnectionId]);
  /** A file or a site an agent opened: the Files preview shows it. */
  const showRenderedInFiles = useCallback(
    (snapshot: ReviewHead) => {
      const { session } = snapshot;
      if (session.target.kind !== "rendered") return;
      const workspaceId =
        session.workspaceId ??
        store.get().workspaces.find((each) => each.focused)?.workspace_id;
      if (!workspaceId) return;
      const path =
        session.target.url ??
        `${session.root.replace(/\/+$/, "")}/${session.target.path}`;
      if (
        !store.get().workspaces.find((w) => w.workspace_id === workspaceId)
          ?.focused
      )
        void store.focusWorkspace(workspaceId);
      openInspector("files", workspaceId, {
        entry: inspectorFileEntry(path),
        path,
        focusInspector: true,
      });
    },
    [openInspector],
  );
  /**
   * A review with a home of its own, shown there: a rendered file's
   * in the Files preview, a chat's in its agent's pane. False for a code
   * review, whose home is Changes.
   */
  const showReviewHome = useCallback(
    (snapshot: ReviewHead): boolean => {
      const { session } = snapshot;
      if (session.target.kind === "rendered") showRenderedInFiles(snapshot);
      else if (session.target.kind === "effort")
        openMrEffort(session.target.effort);
      else if (session.target.kind === "work") openWork(session.target.item);
      else if (session.target.kind !== "chat") return false;
      else if (session.agent.paneId) void store.focusPane(session.agent.paneId);
      return true;
    },
    [showRenderedInFiles],
  );
  /** A thread of the panel, shown where it is. */
  const goToWorkspaceThread = useCallback(
    (thread: ReviewThread, snapshot: ReviewHead) => {
      if (thread.anchor.terminal && snapshot.session.target.kind !== "rendered")
        void store.focusPane(thread.anchor.terminal.pane);
      else if (!showReviewHome(snapshot))
        showReviewInChangesRef.current(snapshot.session.id);
    },
    [showReviewHome],
  );
  // Cmd+K from the review: the menu goes to other workspaces, so the review
  // steps aside (it is kept; Option+R brings it back).
  useEffect(() => {
    const leave = () => stepReviewAsideRef.current();
    window.addEventListener(COMMAND_MENU_OPENING, leave);
    return () => window.removeEventListener(COMMAND_MENU_OPENING, leave);
  }, []);
  // The review's code (what picks a review, the highlighter of comments'
  // code) loads once the page is idle: the first Option+R then waits on no
  // download (each a round trip away from a remote server).
  useEffect(() => {
    let idle = 0;
    const timer = window.setTimeout(() => {
      const preload = () => preloadReviewCode();
      if (typeof window.requestIdleCallback === "function")
        idle = window.requestIdleCallback(preload, { timeout: 10_000 });
      else preload();
    }, REVIEW_PRELOAD_DELAY_MS);
    return () => {
      window.clearTimeout(timer);
      if (idle) window.cancelIdleCallback?.(idle);
    };
  }, []);
  useEffect(() => {
    if (!s.activeConnectionId) return;
    void loadReviews(s.activeConnectionId).catch(() => {});
  }, [s.activeConnectionId, s.connectionGeneration]);
  /**
   * A review shown in Changes as the toggle shows one: in its workspace's
   * inspector, else (its workspace gone, or none) the focused one's.
   */
  const showReviewInChanges = useCallback(
    async (sessionId: string) => {
      const snapshot = getReviewSummary(sessionId);
      const workspaceId = snapshot?.session.workspaceId;
      const { workspaces } = store.get();
      if (
        workspaceId &&
        !workspaces.find(
          (each) => each.focused && each.workspace_id === workspaceId,
        ) &&
        workspaces.some((each) => each.workspace_id === workspaceId)
      )
        await store.focusWorkspace(workspaceId);
      pinReviewForChanges(sessionId);
      toggleReviewInChangesRef.current({ sessionId });
    },
    [pinReviewForChanges],
  );
  showReviewInChangesRef.current = (sessionId) =>
    void showReviewInChanges(sessionId);
  // An agent raised a review: show it here when this tab is on its
  // connection; otherwise it opens once the user switches there.
  useEffect(() => {
    const request = reviewState.openRequest;
    if (!request) return;
    void import("./reviewOpen").then(({ takeOpenRequest }) => {
      const sessionId = takeOpenRequest(request, s.activeConnectionId);
      if (!sessionId) return;
      const snapshot = getReviewSummary(sessionId);
      if (snapshot && showReviewHome(snapshot)) return;
      // A review asked for in this workspace (the Reviews inbox jumps
      // there first), or of none left, shows in its Changes; another
      // workspace's waits in that one's Changes, shown on arriving there.
      const { workspaces } = store.get();
      const own = snapshot?.session.workspaceId;
      const focused = workspaces.find((each) => each.focused)?.workspace_id;
      if (
        !own ||
        own === focused ||
        !workspaces.some((each) => each.workspace_id === own)
      ) {
        void showReviewInChanges(sessionId);
        return;
      }
      changesArrivalsRef.current.add(pinReviewForChanges(sessionId));
    });
  }, [
    reviewState.openRequest,
    s.activeConnectionId,
    showReviewHome,
    showReviewInChanges,
    pinReviewForChanges,
  ]);
  /**
   * The file's checkout's code review in the workspace, as Option+R picks
   * it for that repository (the one shown there last, else the latest,
   * else a new one), at the file and line: its threads are the rendered
   * file's too.
   */
  // Set below with the review toggle.
  const openReviewInChangesAtRef = useRef<
    (path: string, line?: number) => void
  >(() => {});
  const showFileInReview = useCallback((path: string, line?: number) => {
    openReviewInChangesAtRef.current(path, line);
  }, []);
  // Set below, once the inspector's callbacks exist.
  const toggleReviewInChangesRef = useRef<(goTo?: ReviewToggleGoTo) => void>(
    () => {},
  );
  /**
   * Commits' Review this commit: the Branch scope on that
   * commit (a review of the commit alone when the branch does not hold it).
   */
  const reviewCommit = useCallback((sha: string) => {
    toggleReviewInChangesRef.current({
      scope: "branch-main",
      root: "",
      commit: sha,
    });
  }, []);
  // The review is the inspector's Changes view.
  const toggleReview = useCallback(() => {
    toggleReviewInChangesRef.current();
  }, []);
  const toggleReviewRef = useRef(toggleReview);
  toggleReviewRef.current = toggleReview;
  const toggleAnnotations = useCallback(() => {
    if (annotationsOpen && (!mobile || mobileView === "annotations")) {
      setAnnotationsOpen(false);
      if (mobile)
        setMobileView(
          inspectorStateRef.current?.open
            ? inspectorStateRef.current.view
            : "session",
        );
      return;
    }
    openAnnotations();
  }, [annotationsOpen, mobile, mobileView, openAnnotations]);
  const toggleAssistant = useCallback(() => {
    if (assistantVisible) {
      setAssistantOpen(false);
      if (mobile) setMobileView("session");
    } else {
      setAnnotationsOpen(false);
      setAssistantOpen(true);
      setAssistantMounted(true);
      if (mobile) {
        setMobileTabSheetOpen(false);
        setMobileView("assistant");
      }
    }
  }, [assistantVisible, mobile]);
  // The voice card's Open shows Ranger's chat, at its newest answer.
  useEffect(
    () =>
      onAssistantOpenRequest(() => {
        if (!assistantVisible) toggleAssistant();
      }),
    [assistantVisible, toggleAssistant],
  );
  const closeAssistant = () => {
    const source = document.activeElement;
    setAssistantOpen(false);
    if (mobile && mobileView === "assistant") setMobileView("session");
    requestAnimationFrame(() => {
      const terminal = mobile ? null : activeTerminalInput(document);
      focusIfUnchanged(
        terminal ??
          document.querySelector<HTMLElement>(
            mobile ? ".mobile-appbar-more" : ".assistant-entry",
          ),
        source,
      );
    });
  };
  const toggleAssistantFloating = () => {
    const next = !assistantFloating;
    setAssistantFloating(next);
    try {
      roamgateLocalStorage.setItem(
        "assistantPanelMode",
        next ? "floating" : "fixed",
      );
    } catch {
      store.notify({
        kind: "error",
        message: "Ranger layout could not be saved",
      });
    }
  };
  const openAssistantSource = async (source: AssistantSource) => {
    const isCurrent = () =>
      store
        .get()
        .connections.some(
          (connection) =>
            connection.id === source.connection_id &&
            connection.generation === source.runtime_generation &&
            connection.state === "ready",
        );
    try {
      if (!isCurrent())
        throw new Error(
          "This source connection is no longer available. Ask Ranger to read it again.",
        );
      const opened = await store.focusWorkspaceSource({
        connectionId: source.connection_id,
        runtimeGeneration: source.runtime_generation,
        workspaceId: source.workspace_id,
        paneId: source.pane_id,
      });
      if (!opened || !isCurrent())
        throw new Error("This source connection changed while opening it.");
      if (mobile) {
        setAssistantOpen(false);
        setMobileView("session");
      }
    } catch (error) {
      store.notify({
        kind: "error",
        message: "Could not open Ranger source",
        detail: (error as Error).message,
      });
    }
  };
  // The comments written in the inspector's views, drawn there as threads.
  const inspectorReviews = useReviewSnapshots(
    s.activeConnectionId && inspectorState?.scope.workspaceId
      ? {
          connectionId: s.activeConnectionId,
          workspaceId: inspectorState.scope.workspaceId,
        }
      : null,
  );
  const inspectorFeedback = useMemo(
    () =>
      workspaceFeedback(
        inspectorReviews.values(),
        s.activeConnectionId,
        inspectorState?.scope.workspaceId,
      ),
    [inspectorReviews, s.activeConnectionId, inspectorState?.scope.workspaceId],
  );
  const inspectorFeedbackThreads = useMemo(
    () => inspectorFeedback.map((entry) => entry.thread),
    [inspectorFeedback],
  );
  const reanchorFileAnnotations = useCallback(
    (path: string, text: string) => {
      if (!inspectorState || !connectionClient.isCurrent()) return;
      updateAnnotationDraft(inspectorState.scope, (current) =>
        reanchorFileReviewAnnotations(current, path, text),
      );
    },
    [connectionClient, inspectorState, updateAnnotationDraft],
  );
  const reanchorDiffAnnotations = useCallback(
    (path: string, kind: GitDiffEntry["kind"], patch: string) => {
      if (!inspectorState || !connectionClient.isCurrent()) return;
      updateAnnotationDraft(inspectorState.scope, (current) =>
        reanchorDiffReviewAnnotations(current, path, kind, patch),
      );
    },
    [connectionClient, inspectorState, updateAnnotationDraft],
  );
  /** The place a comment of a scope is written from. */
  const feedbackPlace = useCallback(
    (scope: ResourceScope, root?: string): FeedbackPlace | null => {
      const workspace = resolveWorkspaceForScope(scope, s.workspaces);
      const pane = workspace
        ? (s.panes.find(
            (each) =>
              each.workspace_id === workspace.workspace_id && each.focused,
          ) ??
          s.panes.find((each) => each.workspace_id === workspace.workspace_id))
        : undefined;
      const checkout =
        workspace?.worktree?.checkout_path ??
        workspace?.cwd ??
        pane?.foreground_cwd ??
        pane?.cwd;
      const base = root ?? checkout;
      // The workspace's agent, as the review gives it.
      const agentPane = workspace
        ? reviewAgentPanes(s.panes, workspace.workspace_id)[0]
        : undefined;
      const agent = agentPane?.agent
        ? {
            paneId: agentPane.pane_id,
            name:
              agentPane.agent.charAt(0).toUpperCase() +
              agentPane.agent.slice(1),
          }
        : undefined;
      return workspace && base
        ? {
            workspaceId: workspace.workspace_id,
            root: base,
            ...(agent ? { agent } : {}),
            // Files' comments are the checkout's review's.
            oneReview: true,
          }
        : null;
    },
    [s.panes, s.workspaces],
  );
  const reviewSessionsRef = useRef(reviewState.summaries);
  reviewSessionsRef.current = reviewState.summaries;
  /**
   * Where a note goes, a terminal's with the chat of the agent in its pane
   * (its comment goes to that chat's review); a pane running no agent keeps
   * its own review.
   */
  const notePlace = useCallback(
    async (
      note: ReviewAnnotation,
      place: FeedbackPlace,
    ): Promise<FeedbackPlace> => {
      if (note.source !== "terminal") return place;
      const pane = store
        .get()
        .panes.find((each) => each.pane_id === note.paneId);
      if (!pane) return place;
      const chat = await paneChat(
        (paneId, agent) =>
          connectionClient.call("agent_session.get", {
            pane_id: paneId,
            agent,
          }),
        pane,
        reviewSessionsRef.current.values(),
        connectionClient.connectionId,
      );
      return chat ? { ...place, chat } : place;
    },
    [connectionClient],
  );
  /** Scopes whose notes kept in this browser were tried this load. */
  const migratedScopes = useRef(new Set<string>());
  /**
   * A new comment, written as a review thread: a thread of the view it was
   * written in, the focus left there. A terminal's is held in its agent's
   * chat review until Send, in the workspace's threads. Should the server
   * not take it, it is kept as a note in this browser and moved on the next
   * load.
   */
  const addFeedback = useCallback(
    async (
      scope: ResourceScope,
      note: ReviewAnnotation,
      capture?: FeedbackCapture & { root?: string },
      preferredPaneId?: string,
    ) => {
      const terminal = note.source === "terminal";
      const keepLocally = () => {
        if (terminal) setAnnotationDraftScope(scope, true, preferredPaneId);
        updateAnnotationDraft(scope, (current) =>
          current.some((item) => item.id === note.id)
            ? current
            : [...current, note],
        );
        if (terminal) setFocusedAnnotationId(note.id);
      };
      const base = feedbackPlace(scope, capture?.root);
      if (!base) {
        keepLocally();
        return false;
      }
      const connectionId = connectionClient.connectionId;
      const call = <T,>(method: string, params: Record<string, unknown>) =>
        reviewCall<T>(connectionId, method, params);
      // A comment drawn in a view is "Sending..." under its line until the
      // server has it (Retry and Discard once it refused).
      if (!terminal)
        pendingFeedback.start(note, {
          retry: () => void addFeedback(scope, note, capture, preferredPaneId),
          discard: () => {
            updateAnnotationDraft(scope, (current) =>
              current.filter((item) => item.id !== note.id),
            );
            pendingFeedback.done(note.id);
          },
        });
      try {
        const place = await notePlace(note, base);
        const written = await writeFeedback(
          call,
          note,
          place,
          Date.now() * 1000,
          capture,
        );
        rememberReviewSnapshot(
          await call<ReviewSnapshot>("review.get", {
            session_id: written.snapshot.session.id,
          }),
        );
        if (written.held) {
          setAnnotationDraftScope(scope, true, preferredPaneId);
          setFocusedAnnotationId(written.threadId);
        }
        // Written after a refusal (Retry): no longer kept in this browser.
        if (pendingFeedback.get(note.id)?.kept)
          updateAnnotationDraft(scope, (current) =>
            current.filter((item) => item.id !== note.id),
          );
        pendingFeedback.done(note.id);
        return written.held;
      } catch (error) {
        pendingFeedback.fail(
          note.id,
          error instanceof Error ? error.message : String(error),
        );
        // Refused: saved on the next load, not tried again in this one.
        migratedScopes.current.add(annotationDraftStorageKey(scope));
        keepLocally();
        store.notify({
          kind: "error",
          message: "Comment kept in this browser",
          detail: `Roamgate could not save it yet (${error instanceof Error ? error.message : String(error)}). It is saved on the next load.`,
        });
        return terminal;
      }
    },
    [
      connectionClient,
      feedbackPlace,
      notePlace,
      setAnnotationDraftScope,
      updateAnnotationDraft,
    ],
  );
  /** An image pasted in the review's comment box in Changes. */
  const addReviewImage = useCallback(
    async (file: File, root?: string) => {
      const place = inspectorState
        ? feedbackPlace(inspectorState.scope, root)
        : null;
      if (!place) throw new Error("no checkout to keep the image with");
      return addFeedbackImage(
        <T,>(method: string, params: Record<string, unknown>) =>
          reviewCall<T>(connectionClient.connectionId, method, params),
        place,
        file,
      );
    },
    [connectionClient, feedbackPlace, inspectorState],
  );
  const addAnnotation = useCallback(
    (
      input: NewReviewAnnotation,
      capture?: FeedbackCapture & { root?: string },
    ) => {
      if (!inspectorState || !connectionClient.isCurrent()) return;
      void addFeedback(
        inspectorState.scope,
        createReviewAnnotation(input),
        capture,
      ).then((held) => {
        if (held && mobile) setMobileView("annotations");
      });
    },
    [addFeedback, connectionClient, inspectorState, mobile],
  );
  // Notes of this browser go to the review store once per load, as held
  // threads waiting for Send in the workspace's threads, each forgotten only
  // when the server has it.
  useEffect(() => {
    if (!annotationScope || !annotationStorageKey) return;
    if (!connectionClient.isCurrent() || !localAnnotations.length) return;
    if (migratedScopes.current.has(annotationStorageKey)) return;
    const place = feedbackPlace(annotationScope);
    if (!place) return;
    migratedScopes.current.add(annotationStorageKey);
    const connectionId = connectionClient.connectionId;
    const call = <T,>(method: string, params: Record<string, unknown>) =>
      reviewCall<T>(connectionId, method, params);
    void migrateFeedback({
      notes: localAnnotations,
      base: Date.now() * 1000,
      write: async (note, held) => {
        const written = await writeFeedback(
          call,
          note,
          await notePlace(note, place),
          held,
          undefined,
          true,
        );
        rememberReviewSnapshot(
          await call<ReviewSnapshot>("review.get", {
            session_id: written.snapshot.session.id,
          }),
        );
      },
      forget: (id) =>
        updateAnnotationDraft(annotationScope, (current) =>
          current.filter((note) => note.id !== id),
        ),
    });
  }, [
    annotationScope,
    annotationStorageKey,
    connectionClient,
    feedbackPlace,
    localAnnotations,
    notePlace,
    updateAnnotationDraft,
  ]);
  const closeAnnotations = useCallback(() => {
    setAnnotationsOpen(false);
    if (mobile) {
      setMobileView(
        inspectorStateRef.current?.open
          ? inspectorStateRef.current.view
          : "session",
      );
      return;
    }
    activeTerminalInput(document)?.focus({ preventScroll: true });
  }, [mobile]);
  const clearAnnotations = useCallback(() => {
    commitAnnotations([]);
    for (const annotation of heldAnnotations)
      heldComments.remove(annotation.id);
    setFocusedAnnotationId(null);
    closeAnnotations();
  }, [closeAnnotations, commitAnnotations, heldAnnotations, heldComments]);
  const copyFeedback = useCallback(
    async (fallback = false) => {
      const message = compileReviewFeedback(annotations);
      if (!message) {
        store.notify({
          kind: "error",
          message: "Add text to a review comment before delivery",
        });
        return;
      }
      const deliverySession = annotationSessionRef.current;
      setAnnotationDeliveryBusy(true);
      try {
        await copyTextFromUserGesture(message);
        store.notify({
          kind: "success",
          message: fallback
            ? "No agent pane found; feedback copied"
            : "Comments to send copied",
          autoDismissMs: 3000,
        });
      } catch (error) {
        store.notify({
          kind: "error",
          message: "Failed to copy review feedback",
          detail: error instanceof Error ? error.message : String(error),
        });
      } finally {
        if (annotationSessionRef.current === deliverySession)
          setAnnotationDeliveryBusy(false);
      }
    },
    [annotations, annotationSessionRef],
  );
  const sendFeedback = useCallback(
    async (paneId: string | null, submit = false) => {
      const target = annotationAgentPanes.find(
        (pane) => pane.pane_id === paneId,
      );
      if (!target) {
        await copyFeedback(true);
        return;
      }
      const compiled = compileReviewFeedback(annotations);
      if (!compiled) {
        store.notify({
          kind: "error",
          message: "Add text to a review comment before delivery",
        });
        return;
      }
      // The agent answers in the threads: Copy stays the plain feedback.
      const message =
        compiled +
        feedbackThreadsTrailer(
          annotations
            .filter((annotation) => annotation.comment.trim())
            .flatMap((annotation, index) =>
              heldComments.has(annotation.id)
                ? [
                    {
                      index: index + 1,
                      threadId: annotation.id,
                      snapshot: heldComments.snapshot(annotation.id),
                    },
                  ]
                : [],
            ),
        );
      const deliverySession = annotationSessionRef.current;
      setAnnotationDeliveryBusy(true);
      // An agent shown as a chat: pre-filled in its message box, where it
      // shows, rather than in the terminal under it.
      const inChat = !!document.querySelector(
        `.terminal-shell[data-pane-id="${CSS.escape(target.pane_id)}"] .terminal-chat-layer`,
      );
      try {
        if (submit)
          await sendTerminalComposerText(
            connectionClient,
            { paneId: target.pane_id, agent: target.agent },
            message,
            true,
          );
        else if (inChat)
          appendToPaneComposerDraft(
            connectionClient.connectionId,
            connectionClient.generation,
            target,
            message,
          );
        else {
          const request = terminalPasteRequest(target.pane_id, message);
          await connectionClient.call(request.method, request.params);
        }
        if (!connectionClient.isCurrent()) return;
        const draftActive =
          deliverySession !== null &&
          annotationSessionRef.current === deliverySession;
        if (draftActive) {
          setDeliveredPaneId(target.pane_id);
          commitAnnotations((current) =>
            removeDeliveredReviewAnnotations(current, annotations),
          );
          void heldComments.release(
            heldAnnotations
              .filter((annotation) => annotation.comment.trim())
              .map((annotation) => annotation.id),
            true,
          );
        }
        store.notify({
          kind: "success",
          message: submit
            ? "Feedback sent to the agent"
            : inChat
              ? "Feedback pre-filled in the chat's message box"
              : "Feedback pre-filled in the agent pane",
          detail: submit
            ? draftActive
              ? undefined
              : "Original draft retained because its workspace was left or unloaded, or its connection changed."
            : draftActive
              ? inChat
                ? "Review the message there, then send it."
                : "Review the message there, then press Enter to submit it."
              : inChat
                ? "Original draft retained because its workspace was left or unloaded, or its connection changed. Review the message in the chat's message box, then send it."
                : "Original draft retained because its workspace was left or unloaded, or its connection changed. Review the message in the agent pane, then press Enter.",
          autoDismissMs: 6000,
        });
      } catch (error) {
        if (!connectionClient.isCurrent()) return;
        store.notify({
          kind: "error",
          message: submit
            ? "Failed to send review feedback"
            : "Failed to pre-fill review feedback",
          detail: error instanceof Error ? error.message : String(error),
        });
      } finally {
        if (annotationSessionRef.current === deliverySession)
          setAnnotationDeliveryBusy(false);
      }
    },
    [
      annotationAgentPanes,
      annotationSessionRef,
      annotations,
      commitAnnotations,
      connectionClient,
      heldAnnotations,
      heldComments,
      copyFeedback,
    ],
  );
  const goToDeliveredAgent = useCallback(() => {
    if (!deliveredPaneId || !connectionClient.isCurrent()) return;
    const pane = store
      .get()
      .panes.find((candidate) => candidate.pane_id === deliveredPaneId);
    if (!pane || pane.workspace_id !== annotationWorkspace?.workspace_id)
      return;
    activateTerminalSurface();
    void store.focusPane(deliveredPaneId);
  }, [
    activateTerminalSurface,
    annotationWorkspace?.workspace_id,
    connectionClient,
    deliveredPaneId,
  ]);
  const openFileExplorer = useCallback(
    (workspaceId?: string, focusInspector = true) =>
      openInspector("files", workspaceId, { focusInspector }),
    [openInspector],
  );
  const openFileExplorerFile = useCallback(
    (
      workspaceId: string,
      entry: FileExplorerEntry,
      originPaneId?: string,
      fragment?: string,
    ) =>
      openInspector("files", workspaceId, {
        entry,
        path: entry.path,
        originPaneId,
        fragment,
      }),
    [openInspector],
  );
  // A request's link to a file (gx in Reviews): shown in the Files
  // preview once this page shows that workspace's connection.
  useEffect(() => {
    const take = () => {
      if (!connectionClient.isCurrent()) return;
      const found = takeMrFileOpen(connectionClient.connectionId);
      if (found)
        openFileExplorerFile(found.workspaceId, inspectorFileEntry(found.path));
    };
    take();
    return onMrFileOpen(take);
  }, [connectionClient, openFileExplorerFile]);
  const openDiffViewer = useCallback(
    (workspaceId?: string, focusInspector = true) =>
      openInspector("changes", workspaceId, { focusInspector }),
    [openInspector],
  );
  const closeInspector = useCallback(() => {
    const current = inspectorStateRef.current;
    if (!current) return;
    const returnFocus = inspectorReturnFocusRef.current;
    inspectorReturnFocusRef.current = null;
    commitInspectorState({ ...current, open: false });
    setMobileView("session");
    const snapshot = store.get();
    const returnTab = current.returnTabId
      ? snapshot.tabs.find((tab) => tab.tab_id === current.returnTabId)
      : undefined;
    const workspace = resolveWorkspaceForScope(
      current.scope,
      snapshot.workspaces,
    );
    const tabId = returnTab?.tab_id ?? workspace?.active_tab_id;
    const restoreControlFocus = () => {
      if (!returnFocus?.isConnected) return;
      requestAnimationFrame(() => returnFocus.focus());
    };
    if (tabId) {
      void Promise.resolve(store.focusTab(tabId)).finally(restoreControlFocus);
    } else {
      restoreControlFocus();
    }
  }, [commitInspectorState]);
  const setAgentHistoryInspectorOpen = useCallback(
    (open: boolean, pane?: Pane) => {
      const current = inspectorStateRef.current;
      if (!open) {
        if (current?.open && current.view === "history") closeInspector();
        return;
      }
      const snapshot = store.get();
      const paneId = pane?.pane_id ?? activePaneIdForSnapshot(snapshot);
      const targetPane = paneId
        ? snapshot.panes.find((candidate) => candidate.pane_id === paneId)
        : undefined;
      if (
        !paneHasAgentHistory(targetPane) ||
        !snapshot.workspaces.some(
          (workspace) => workspace.workspace_id === targetPane.workspace_id,
        )
      ) {
        store.notify({
          kind: "error",
          message: "Cannot open History",
          detail: "Select an active agent pane first.",
        });
        return;
      }
      // A phone shows the agent's chat in its pane, as conversation mode
      // does: one header, one message box, the terminal a tap away.
      if (mobile) {
        // A terminal-mode Claude has no chat to show: its terminal, and the
        // offer to switch it.
        const chat = agentChatSnapshot(
          snapshot.activeConnectionId,
          targetPane.pane_id,
        );
        if (
          isConversationAgent(targetPane.agent) &&
          chat.state &&
          !chat.unavailable &&
          modeView(chat.state) === "terminal"
        ) {
          const kind = agentStateKind(targetPane.agent_status);
          offerModeSwitch({
            connectionId: connectionClient.connectionId,
            paneId: targetPane.pane_id,
            to: "conversation",
            agent: chat.state.agent ?? targetPane.agent,
            busy: kind === "working" || kind === "blocked",
          });
        } else
          setPaneView(snapshot.activeConnectionId, targetPane.pane_id, "chat");
        if (targetPane.pane_id !== activePaneIdForSnapshot(snapshot))
          void store.focusPane(targetPane.pane_id);
        activateTerminalSurface();
        const from = activePaneIdForSnapshot(snapshot);
        setMobileChatTarget((pending) => {
          if (targetPane.pane_id === from) return null;
          const same = pending?.key === resourceUiKey;
          return {
            key: resourceUiKey,
            paneId: targetPane.pane_id,
            from: same ? pending.from : from,
            requested: same
              ? [...pending.requested, targetPane.pane_id]
              : [targetPane.pane_id],
          };
        });
        return;
      }
      openInspector("history", targetPane.workspace_id, {
        originPaneId: targetPane.pane_id,
      });
    },
    [
      activateTerminalSurface,
      closeInspector,
      connectionClient,
      mobile,
      openInspector,
      resourceUiKey,
    ],
  );
  const toggleWorkspaceInspector = useCallback(() => {
    const current = inspectorStateRef.current;
    if (current?.open) {
      closeInspector();
      return;
    }
    const snapshot = store.get();
    const workspace = snapshot.workspaces.find(
      (candidate) => candidate.focused,
    );
    if (!workspace) return;
    const scope = resourceScopeForWorkspace(
      connectionClient.connectionId,
      workspace,
    );
    const sameOwner = !!current && sameResourceOwner(current.scope, scope);
    const view = sameOwner
      ? current.view
      : readInspectorPreferences(roamgateLocalStorage, scope).view;
    const historyPaneId =
      sameOwner && current.originPaneId
        ? current.originPaneId
        : activePaneIdForSnapshot(snapshot);
    const historyPane = historyPaneId
      ? snapshot.panes.find((pane) => pane.pane_id === historyPaneId)
      : undefined;
    if (
      view === "history" &&
      (!paneHasAgentHistory(historyPane) ||
        historyPane?.workspace_id !== workspace.workspace_id)
    ) {
      openInspector("files", workspace.workspace_id);
      return;
    }
    openInspector(view, workspace.workspace_id, {
      originPaneId: view === "history" ? historyPane?.pane_id : undefined,
    });
  }, [closeInspector, connectionClient.connectionId, openInspector]);
  const setInspectorExpanded = useCallback(
    (expanded: boolean) => {
      const current = inspectorStateRef.current;
      if (!current) return;
      const next = { ...current, expanded };
      if (inspectorFocusRequestRef.current?.state === current)
        inspectorFocusRequestRef.current.state = next;
      commitInspectorState(next);
      writeInspectorPreferences(roamgateLocalStorage, next);
    },
    [commitInspectorState],
  );
  /** The checkout whose expanded Changes stepped aside: the toggle expands it again. */
  const reviewAsideRef = useRef<string | null>(null);
  stepReviewAsideRef.current = () => {
    const current = inspectorStateRef.current;
    if (!current?.open || !current.expanded || current.view !== "changes")
      return;
    reviewAsideRef.current = resourceOwnerKey(current.scope);
    setInspectorExpanded(false);
  };
  // The review toggle: it shows the review in the
  // focused workspace's Changes, focused, expanded the first time for that
  // checkout and then as Changes was last left there; pressed while Changes
  // shows that review with the keys, it goes back to what the inspector
  // showed before (closed, or another view at its own size) and gives the
  // keys back to where they were. Changes opened by hand is not the review:
  // the toggle shows the review there.
  const reviewFocusHoldRef = useRef<(() => void) | null>(null);
  // Chrome may hand the focus to the page's first control once the
  // toggle's modifiers are released: the keys stay where they went back.
  const keepFocusBack = (target: HTMLElement) =>
    requestAnimationFrame(() => {
      if (!target.isConnected) return;
      target.focus({ preventScroll: true });
      const container =
        target.closest(".terminal-shell") ?? target.parentElement;
      // Held in the same ref: the toggle pressed again takes the keys.
      reviewFocusHoldRef.current?.();
      reviewFocusHoldRef.current = container
        ? holdFocus(target, container)
        : null;
    });
  // Changes' own expanded flag and the other views' one, per checkout.
  const changesExpandedRef = useRef(new Map<string, boolean>());
  const otherExpandedRef = useRef(new Map<string, boolean>());
  const [changesGoTo, setChangesGoTo] = useState<ChangesGoTo | null>(null);
  /** A review being opened in Changes: since when (null: none). */
  const [changesOpening, setChangesOpening] = useState<number | null>(null);
  const toggleReviewInChanges = useCallback(
    (goTo?: ReviewToggleGoTo) => {
      const workspace = store.get().workspaces.find((each) => each.focused);
      if (!workspace) {
        if (!goTo?.close) openDiffViewer();
        return;
      }
      const scope = resourceScopeForWorkspace(
        connectionClient.connectionId,
        workspace,
      );
      const owner = resourceOwnerKey(scope);
      const current = inspectorStateRef.current;
      const sameOwner = !!current && sameResourceOwner(current.scope, scope);
      const onChanges =
        !!current?.open && sameOwner && current.view === "changes";
      const toggled =
        reviewToggleReturnRef.current?.owner === owner
          ? reviewToggleReturnRef.current
          : null;
      // The review the toggle put in Changes, with the keys there.
      const active = document.activeElement;
      const showing =
        onChanges &&
        !!toggled &&
        active instanceof HTMLElement &&
        !!active.closest(".workspace-inspector-slot");
      // Back to what the inspector showed before the toggle, the keys back
      // where they were.
      const goBack = (
        from: WorkspaceInspectorState,
        back: NonNullable<typeof toggled>,
      ) => {
        changesExpandedRef.current.set(owner, from.expanded);
        reviewToggleReturnRef.current = null;
        // The diff no longer keeps the keys; where they go back does.
        reviewFocusHoldRef.current?.();
        reviewFocusHoldRef.current = null;
        const focusBack = focusReturnTarget(
          back.focus,
          ".workspace-inspector-slot",
          activePaneIdForSnapshot(store.get()),
        );
        if (back.open) {
          const next = { ...from, view: back.view, expanded: back.expanded };
          commitInspectorState(next);
          writeInspectorPreferences(roamgateLocalStorage, next);
          if (mobile) setMobileView(back.view);
        } else {
          if (back.expanded !== from.expanded)
            setInspectorExpanded(back.expanded);
          inspectorReturnFocusRef.current = null;
          closeInspector();
        }
        if (focusBack) keepFocusBack(focusBack);
      };
      if (goTo?.close) {
        if (onChanges && current && toggled) goBack(current, toggled);
        return;
      }
      if (showing && current && !goTo) {
        goBack(current, toggled);
        return;
      }
      // A review picked (the board's): shown as the
      // toggle shows the pinned one.
      const picked = goTo?.sessionId;
      if (picked) goTo = undefined;
      // The toggle shows the pinned review, else the workspace's, in
      // Changes' scope for it; a chat's or a rendered file's goes to its
      // own home. Changes shows at once, in the review's scope once
      // that is known.
      if (!goTo) {
        // Changes waits for the review's scope: the one it showed before
        // is not drawn first.
        const opening = Date.now();
        setChangesOpening(opening);
        const settled = () =>
          setChangesOpening((since) => (since === opening ? null : since));
        toggleReviewInChangesRef.current({});
        const shown = reviewToggleReturnRef.current;
        const stillShown = () =>
          !!shown && reviewToggleReturnRef.current === shown;
        const sessionId = picked ?? changesPinnedId;
        // A newer review the pin followed becomes the pin: one found gone
        // then lets go of it as a pinned one does.
        if (!picked && changesPinnedId && changesPinnedId !== changesPinned)
          pinReviewForChanges(changesPinnedId);
        const showChoice = async () => {
          const { openWorkspaceReview } = await import("./reviewOpen");
          const picked =
            sessionId ?? (await openWorkspaceReview(reviewState.summaries));
          const snapshot = picked ? getReviewSummary(picked) : undefined;
          // No review to pick (it said why): Changes as it was left.
          if (!picked || !snapshot || !stillShown()) return;
          const { changesReviewChoice } = await import("./changesReviewOpen");
          const choice = await changesReviewChoice({
            snapshot,
            checkoutRoot: scope.kind === "worktree" ? scope.checkoutPath : null,
            connectionId: connectionClient.connectionId,
            panes: store
              .get()
              .panes.filter(
                (pane) => pane.workspace_id === workspace.workspace_id,
              ),
            sessions: reviewState.summaries.values(),
            lastRoot: lastChangesRepo(owner),
            changed: (mode, root) =>
              (
                connectionClient.call("git.diff_summary", {
                  workspace_id: workspace.workspace_id,
                  mode,
                  ...(root ? { root } : {}),
                }) as Promise<{ entries?: unknown[] }>
              ).then(
                (summary) => (summary.entries?.length ?? 0) > 0,
                () => null,
              ),
          });
          if (!stillShown() || !shown) return;
          if (choice.kind === "home") {
            const from = inspectorStateRef.current;
            if (from) goBack(from, shown);
            if (choice.gone) {
              // Its folder gone: the toggle finds the workspace's own
              // review next time, not this one again.
              unpinChangesReview(choice.sessionId);
              const { forgetLastReview } = await import("./reviewOpen");
              forgetLastReview(choice.sessionId);
              store.notify({
                kind: "info",
                message: choice.reason,
                autoDismissMs: 6000,
              });
              return;
            }
            store.notify({
              kind: "info",
              message: choice.reason,
              autoDismissMs: 4000,
            });
            showReviewHome(snapshot);
            return;
          }
          setChangesGoTo({
            ...(choice.scope ? { scope: choice.scope } : {}),
            ...(choice.review ? { review: choice.review } : {}),
            ...(choice.root !== undefined ? { root: choice.root } : {}),
            ...(choice.elsewhere ? { elsewhere: true } : {}),
            at: Date.now(),
          });
        };
        void showChoice().finally(settled);
        return;
      }
      // Files' Review: Changes at that file and line, shown or not.
      if (goTo.path !== undefined || goTo.scope)
        setChangesGoTo({ ...goTo, at: Date.now() });
      const returnFocus =
        document.activeElement instanceof HTMLElement &&
        !document.activeElement.closest(".workspace-inspector-slot")
          ? document.activeElement
          : null;
      if (!toggled || !onChanges) {
        if (
          sameOwner &&
          current &&
          !(current.open && current.view === "changes")
        )
          otherExpandedRef.current.set(owner, current.expanded);
        reviewToggleReturnRef.current = {
          owner,
          open: !!current?.open && sameOwner,
          view: sameOwner && current ? current.view : "changes",
          expanded: sameOwner && current ? current.expanded : false,
          focus: returnFocus,
        };
      } else if (returnFocus) toggled.focus = returnFocus;
      if (!onChanges) {
        // Focused below, on the diff rather than the view's tab.
        openDiffViewer(workspace.workspace_id, false);
        inspectorReturnFocusRef.current = returnFocus;
      }
      // Stepped aside (Cmd+K, the agent's pane, voice): expanded again.
      const aside = reviewAsideRef.current === owner;
      reviewAsideRef.current = null;
      if (!onChanges || !toggled || aside) {
        const expanded =
          (!current?.open && inspectorOpensExpanded()) ||
          (changesExpandedRef.current.get(owner) ?? true);
        if (inspectorStateRef.current?.expanded !== expanded)
          setInspectorExpanded(expanded);
      }
      // The keys go to the diff (its cursor), once Changes has drawn it;
      // `:novim` keeps the cursor too (only the editor is plain).
      // A large review is drawn once read (seconds): the keys wait for it,
      // unless the user gives them to something else meanwhile (a press,
      // keys typed in another place than the page or the inspector).
      const opened = inspectorStateRef.current;
      const since = performance.now();
      let elsewhere = false;
      const pressed = () => {
        elsewhere = true;
      };
      const typed = (event: KeyboardEvent) => {
        const target = event.target;
        if (
          target instanceof Element &&
          target !== document.body &&
          !target.closest(".workspace-inspector-slot")
        )
          elsewhere = true;
      };
      document.addEventListener("pointerdown", pressed, true);
      document.addEventListener("keydown", typed, true);
      const stop = () => {
        document.removeEventListener("pointerdown", pressed, true);
        document.removeEventListener("keydown", typed, true);
      };
      const focusDiff = () => {
        if (inspectorStateRef.current !== opened || elsewhere) return stop();
        const target = [
          ...document.querySelectorAll<HTMLElement>(
            ".workspace-inspector-slot .diff-content-view[data-review-cursor]",
          ),
        ].find((element) => element.getClientRects().length > 0);
        if (target) {
          stop();
          // A hold elsewhere (the keys given back) would pull them back.
          reviewFocusHoldRef.current?.();
          reviewFocusHoldRef.current = null;
          target.focus({ preventScroll: true });
          const slot = target.closest(".workspace-inspector-slot");
          if (slot) reviewFocusHoldRef.current = holdFocus(target, slot);
        } else if (performance.now() - since < REVIEW_DRAWN_WAIT_MS)
          requestAnimationFrame(focusDiff);
        else stop();
      };
      requestAnimationFrame(focusDiff);
    },
    [
      closeInspector,
      commitInspectorState,
      connectionClient,
      mobile,
      openDiffViewer,
      changesPinnedId,
      changesPinned,
      pinReviewForChanges,
      reviewState.summaries,
      setInspectorExpanded,
      showReviewHome,
      unpinChangesReview,
    ],
  );
  toggleReviewInChangesRef.current = toggleReviewInChanges;
  openReviewInChangesAtRef.current = (path, line) =>
    toggleReviewInChanges({ path, ...(line !== undefined ? { line } : {}) });
  const keepInspectorForWorkspace = useCallback(
    (workspaceId: string, originPane?: Pane) => {
      const current = inspectorStateRef.current;
      const snapshot = store.get();
      const target = snapshot.workspaces.find(
        (candidate) => candidate.workspace_id === workspaceId,
      );
      // Each workspace has its inspector shown or hidden as it was left
      // there, in its own view.
      if (
        !mobile &&
        (!target ||
          !inspectorWasShown(
            roamgateLocalStorage,
            connectionClient.connectionId,
            workspaceId,
          ))
      ) {
        if (current?.open) {
          inspectorReturnFocusRef.current = null;
          commitInspectorState({ ...current, open: false }, false);
        }
        activateTerminalSurface();
        return;
      }
      const explicitPane = originPane
        ? snapshot.panes.find(
            (candidate) => candidate.pane_id === originPane.pane_id,
          )
        : undefined;
      const activePaneId = activePaneIdForSnapshot(snapshot);
      const workspacePanes = snapshot.panes.filter(
        (pane) => pane.workspace_id === workspaceId,
      );
      const routedPane =
        explicitPane ??
        workspacePanes.find((pane) => pane.pane_id === activePaneId) ??
        workspacePanes.find((pane) => pane.focused);
      if (mobile && (!current?.open || current.view === "history")) {
        activateTerminalSurface();
        return;
      }
      const historyPane = paneHasAgentHistory(routedPane)
        ? routedPane
        : workspacePanes.find(paneHasAgentHistory);
      const shownView =
        !mobile && target
          ? readInspectorPreferences(
              roamgateLocalStorage,
              resourceScopeForWorkspace(connectionClient.connectionId, target),
            ).view
          : (current?.view ?? "files");
      const view =
        shownView === "history" && !historyPane ? "files" : shownView;
      openInspector(view, workspaceId, {
        focusInspector: false,
        originPaneId:
          explicitPane?.pane_id ??
          (view === "history" ? historyPane?.pane_id : undefined),
      });
    },
    [
      activateTerminalSurface,
      commitInspectorState,
      connectionClient.connectionId,
      mobile,
      openInspector,
    ],
  );
  const toggleFileExplorer = useCallback(() => {
    const snapshot = store.get();
    const workspace = snapshot.workspaces.find(
      (candidate) => candidate.focused,
    );
    if (!workspace) return;
    const scope = resourceScopeForWorkspace(
      connectionClient.connectionId,
      workspace,
    );
    const current = inspectorStateRef.current;
    if (
      current?.open &&
      current.view === "files" &&
      sameResourceOwner(current.scope, scope)
    ) {
      closeInspector();
      return;
    }
    openFileExplorer(workspace.workspace_id, false);
  }, [closeInspector, connectionClient.connectionId, openFileExplorer]);
  const toggleDiffViewer = useCallback(() => {
    const snapshot = store.get();
    const workspace = snapshot.workspaces.find(
      (candidate) => candidate.focused,
    );
    if (!workspace) return;
    const scope = resourceScopeForWorkspace(
      connectionClient.connectionId,
      workspace,
    );
    const current = inspectorStateRef.current;
    if (
      current?.open &&
      current.view === "changes" &&
      sameResourceOwner(current.scope, scope)
    ) {
      closeInspector();
      return;
    }
    openDiffViewer(workspace.workspace_id, false);
  }, [closeInspector, connectionClient.connectionId, openDiffViewer]);
  const handleDiffSelectionChange = useCallback(
    (stateKey: string, selection: ActiveDiffSelection) => {
      const current = inspectorStateRef.current;
      if (!current || resourceStateKey(current.scope) !== stateKey) return;
      setActiveDiff(selection);
    },
    [],
  );
  const handleFilePreviewChange = useCallback(
    (stateKey: string, selection: ActiveFilePreviewSelection) => {
      const current = inspectorStateRef.current;
      if (!current || resourceStateKey(current.scope) !== stateKey) return;
      setActiveFilePreview(selection);
    },
    [setActiveFilePreview],
  );
  /**
   * `filePath` of repository `at.root` (the checkout's without one) in the
   * workspace's Files: at a line in its source, rendered, or as Files opens
   * a file; with `newTab`, the file shown keeps a tab of its own.
   */
  const openWorkspaceFile = useCallback(
    (
      workspaceId: string,
      filePath: string,
      at: {
        line?: number;
        rendered?: boolean;
        root?: string;
        newTab?: boolean;
        lspVersionNote?: string;
      },
    ) => {
      const workspace = store
        .get()
        .workspaces.find((candidate) => candidate.workspace_id === workspaceId);
      if (!workspace) return;
      // The file of the repository Changes shows, which may not be the
      // workspace's checkout (another repository's review shown here).
      const path = pathInRepository(
        filePath,
        at.root,
        workspace.worktree?.checkout_path,
      );
      // A file opened from a link is kept in a tab of its own, not a
      // preview the next file clicked in the tree replaces; with `newTab`
      // the file shown is kept too. By the path its tab is kept by; a path
      // relative to the pane-following root of a workspace without a
      // checkout has none yet, and opens as a preview.
      const scope = resourceScopeForWorkspace(
        connectionClient.connectionId,
        workspace,
      );
      const tabs = readResourceFileTabs(roamgateLocalStorage, scope);
      const kept = keptFilePath(scope, path);
      const shown = at.newTab ? { ...tabs, previewPath: null } : tabs;
      writeResourceFileTabs(
        roamgateLocalStorage,
        scope,
        kept === undefined ? shown : pinResourceFileTab(shown, kept),
      );
      // At the review's line, rendered, as the review's Open.
      if (at.line !== undefined || at.rendered || at.lspVersionNote)
        openInspector("files", workspaceId, {
          entry: inspectorFileEntry(path),
          path,
          ...(at.line !== undefined ? { line: at.line } : {}),
          ...(at.rendered ? { rendered: true } : {}),
          ...(at.lspVersionNote ? { lspVersionNote: at.lspVersionNote } : {}),
          focusInspector: true,
        });
      else openFileExplorerFile(workspaceId, inspectorFileEntry(path));
    },
    [connectionClient.connectionId, openFileExplorerFile, openInspector],
  );
  const openDiffFileInExplorer = useCallback(
    (
      entry: ActiveDiffSelection["entry"],
      at?: {
        line?: number;
        rendered?: boolean;
        root?: string;
        newTab?: boolean;
        lspVersionNote?: string;
      },
    ) => {
      const current = inspectorStateRef.current;
      if (!entry || !current) return;
      const workspace = resolveWorkspaceForScope(
        current.scope,
        store.get().workspaces,
      );
      if (!workspace) return;
      // A request's review worktree follows on demand (refused when it
      // has local changes), as from the review.
      void import("./mrReviewFlow").then(({ checkoutForBrowsing }) =>
        checkoutForBrowsing(workspace.workspace_id),
      );
      openWorkspaceFile(workspace.workspace_id, entry.path, at ?? {});
    },
    [openWorkspaceFile],
  );
  // The files the workspace's conversations link to (Review feedback's
  // threads panel): opened in its Files.
  const conversationFileLinks = useMemo<FileLinks | null>(() => {
    if (!annotationWorkspace) return null;
    const workspaceId = annotationWorkspace.workspace_id;
    const root =
      annotationWorkspace.worktree?.checkout_path ?? annotationWorkspace.cwd;
    return {
      ...(root ? { root, checkouts: [root] } : {}),
      open: (link, how) =>
        openWorkspaceFile(workspaceId, link.path, fileLinkAt(link, how)),
    };
  }, [annotationWorkspace, openWorkspaceFile]);
  // A chat's comments link to files too (AgentHistoryDrawer, in its pane).
  useEffect(
    () =>
      onFileLinkOpen((request) => {
        if (request.connectionId !== connectionClient.connectionId)
          return false;
        openWorkspaceFile(
          request.workspaceId,
          request.link.path,
          fileLinkAt(request.link, request),
        );
        return true;
      }),
    [connectionClient.connectionId, openWorkspaceFile],
  );
  const browseFilesForPane = useCallback(
    (pane: Pane) => {
      const workspace = store
        .get()
        .workspaces.find(
          (candidate) => candidate.workspace_id === pane.workspace_id,
        );
      if (!workspace) return;
      const root = workspace.worktree?.checkout_path ?? workspace.cwd;
      const initialDirectory = root
        ? relativePathWithinCheckout(root, pane.foreground_cwd ?? pane.cwd)
        : undefined;
      openInspector("files", workspace.workspace_id, {
        originPaneId: pane.pane_id,
        initialDirectory,
      });
    },
    [openInspector],
  );
  const reviewChangesForPane = useCallback(
    (pane: Pane) =>
      openInspector("changes", pane.workspace_id, {
        originPaneId: pane.pane_id,
      }),
    [openInspector],
  );
  const handleTerminalWorkspaceFile = useCallback(
    (request: TerminalWorkspaceFileRequest) => {
      if (
        request.connectionId !== connectionClient.connectionId ||
        request.connectionGeneration !== connectionClient.generation ||
        !connectionClient.isCurrent()
      ) {
        return;
      }
      openFileExplorerFile(
        request.workspaceId,
        inspectorFileEntry(request.path),
        request.paneId,
      );
    },
    [connectionClient, openFileExplorerFile],
  );
  const openNotificationTarget = useCallback(
    (target: NotificationTarget) => {
      if (isRangerTaskNotificationTarget(target)) {
        setConfiguration(null);
        setAssistantTaskTarget({ ...target });
        setAnnotationsOpen(false);
        setAssistantOpen(true);
        setAssistantMounted(true);
        if (mobile) setMobileView("assistant");
        return;
      }
      if (!inspectorStateRef.current?.open) activateTerminalSurface();
      setSidebarHidden(false);
      void store.focusTaskNotificationTarget(target);
    },
    [activateTerminalSurface, mobile],
  );
  const openInboxTask = async ({ terminalId, ...target }: TaskInboxTarget) => {
    if (!(await store.focusWorkspaceSource(target, { terminalId })))
      return false;
    closeTaskInbox();
    setAssistantOpen(false);
    setSidebarHidden(false);
    activateTerminalSurface();
    return true;
  };
  const handleNoticeAction = useCallback(
    (notice: Notice) => {
      if (notice.actionClipboardText !== undefined) {
        const text = notice.actionClipboardText;
        store.clearNotice();
        void copyTextFromUserGesture(text).then(
          () =>
            store.notify({
              kind: "success",
              message: "Copied to clipboard",
              autoDismissMs: 5000,
            }),
          (error) =>
            store.notify({
              kind: "error",
              message: "Terminal copy failed",
              detail: error instanceof Error ? error.message : String(error),
            }),
        );
        return;
      }
      const rangerTarget = {
        type: "ranger_task",
        taskId: notice.actionRangerTaskId,
        runId: notice.actionRangerRunId,
      };
      const target = isRangerTaskNotificationTarget(rangerTarget)
        ? rangerTarget
        : taskNotificationTargetFromNotice(notice);
      store.clearNotice();
      if (target) openNotificationTarget(target);
    },
    [openNotificationTarget],
  );
  const pendingNotificationRef = useRef<NotificationTarget | null>(null);
  useEffect(() => {
    const activatePending = () => {
      const target = pendingNotificationRef.current;
      const snapshot = store.get();
      if (
        !target ||
        (isRangerTaskNotificationTarget(target)
          ? bridge.status !== "connected"
          : snapshot.status !== "connected" || !snapshot.connections.length)
      )
        return;
      pendingNotificationRef.current = null;
      if (
        !isRangerTaskNotificationTarget(target) &&
        !taskNotificationTargetIsCurrent(snapshot, target)
      )
        return;
      openNotificationTarget(target);
      const notice = store.get().notice;
      if (
        notice &&
        (isRangerTaskNotificationTarget(target)
          ? notice.actionRangerTaskId === target.taskId &&
            notice.actionRangerRunId === target.runId
          : notice.actionConnectionId === target.connectionId &&
            notice.actionRuntimeGeneration === target.runtimeGeneration &&
            notice.actionPaneId === target.paneId)
      ) {
        store.clearNotice();
      }
    };
    const receive = (target: NotificationTarget) => {
      pendingNotificationRef.current = target;
      activatePending();
    };
    const handleSystemNotification = (event: Event) => {
      const target = (event as CustomEvent<unknown>).detail;
      if (isNotificationTarget(target)) receive(target);
    };
    const unsubscribe = store.subscribe(activatePending);
    const stopWorkerNotifications =
      listenForTaskNotificationActivation(receive);
    activatePending();
    window.addEventListener(
      TASK_NOTIFICATION_ACTIVATE_EVENT,
      handleSystemNotification,
    );
    return () => {
      unsubscribe();
      stopWorkerNotifications();
      window.removeEventListener(
        TASK_NOTIFICATION_ACTIVATE_EVENT,
        handleSystemNotification,
      );
    };
  }, [openNotificationTarget]);
  useEffect(() => {
    const handleInspectorRequest = (event: Event) => {
      const detail = (event as CustomEvent<WorkspaceInspectorRequest>).detail;
      if (
        !detail ||
        detail.connectionId !== connectionClient.connectionId ||
        detail.generation !== connectionClient.generation ||
        !connectionClient.isCurrent()
      ) {
        return;
      }
      const workspace = store
        .get()
        .workspaces.find(
          (candidate) => candidate.workspace_id === detail.workspaceId,
        );
      if (!workspace) {
        pendingInspectorRequestRef.current = detail;
        return;
      }
      pendingInspectorRequestRef.current = null;
      openInspector(detail.view, detail.workspaceId);
    };
    window.addEventListener(
      WORKSPACE_INSPECTOR_REQUEST_EVENT,
      handleInspectorRequest,
    );
    return () =>
      window.removeEventListener(
        WORKSPACE_INSPECTOR_REQUEST_EVENT,
        handleInspectorRequest,
      );
  }, [connectionClient, openInspector]);
  // Global entries open the same inspector tabs as the sidebar. A shortcut
  // toggles only the currently visible tab of the focused workspace.
  const mobileViewRef = useRef(mobileView);
  mobileViewRef.current = mobileView;
  // The recorded timeline also works before the first workspace opens.
  const [standaloneActivity, setStandaloneActivity] =
    useState<ActivityInspectorRequest | null>(null);
  useEffect(() => {
    if (focusedWorkspaceId) setStandaloneActivity(null);
  }, [focusedWorkspaceId]);
  useEffect(() => {
    const showTab = (
      view: InspectorView,
      toggle: boolean,
      activityRequest?: ActivityInspectorRequest,
    ) => {
      const workspace = store.get().workspaces.find((each) => each.focused);
      if (!workspace) {
        if (activityRequest) {
          setStandaloneActivity((current) =>
            current && toggle ? null : activityRequest,
          );
          if (mobile) setMobileView("session");
          return;
        }
        takeBoardOpen();
        store.notify({
          kind: "error",
          message: `Cannot open ${VIEW_TABS[view].label}`,
          detail:
            "Open a workspace first: the board is one of its inspector's tabs.",
        });
        return;
      }
      const current = inspectorStateRef.current;
      if (
        toggle &&
        current?.open &&
        current.view === view &&
        current.scope.workspaceId === workspace.workspace_id &&
        (!mobile || mobileViewRef.current === view)
      ) {
        closeInspector();
        return;
      }
      openInspector(view, workspace.workspace_id, { activityRequest });
    };
    const handleActivityRequest = (event: Event) => {
      const detail = (event as CustomEvent<ActivityInspectorRequest>).detail;
      if (detail) showTab("activity", detail.toggle, detail);
    };
    // Asked for while the page starts (a notification's link): kept until
    // the workspaces are read, the board's code loaded meanwhile.
    const stopListeningForBoardRequests = listenForBoardRequests({
      // A page with a focused workspace answers at once, as before; one
      // still starting waits until its workspaces are read.
      ready: () => {
        if (!connectionClient.isCurrent()) return false;
        const snapshot = store.get();
        return (
          snapshot.workspaces.some((each) => each.focused) ||
          (snapshot.status === "connected" && snapshot.lastRefresh > 0)
        );
      },
      answer: (detail: BoardInspectorRequest) =>
        showTab(detail.view, detail.toggle),
      changes: (look) => store.subscribe(look),
      waiting: preloadInspectorBoard,
    });
    window.addEventListener(ACTIVITY_INSPECTOR_EVENT, handleActivityRequest);
    return () => {
      stopListeningForBoardRequests();
      window.removeEventListener(
        ACTIVITY_INSPECTOR_EVENT,
        handleActivityRequest,
      );
    };
  }, [closeInspector, connectionClient, mobile, openInspector]);
  /**
   * The board opened a session, a workspace or a review over the inspector
   * filling the window: it steps aside, the focus left where that went.
   */
  const stepInspectorAside = useCallback(() => {
    const current = inspectorStateRef.current;
    if (!current?.open) return;
    inspectorReturnFocusRef.current = null;
    commitInspectorState({ ...current, open: false });
    if (mobile) setMobileView("session");
  }, [commitInspectorState, mobile]);
  useEffect(() => {
    const handleAnnotationRequest = (event: Event) => {
      const detail = (event as CustomEvent<WorkspaceAnnotationRequest>).detail;
      if (
        !detail ||
        detail.connectionId !== connectionClient.connectionId ||
        detail.generation !== connectionClient.generation ||
        !connectionClient.isCurrent()
      )
        return;
      const annotation = parseReviewAnnotation(detail.annotation);
      const workspace = store
        .get()
        .workspaces.find(
          (candidate) => candidate.workspace_id === detail.workspaceId,
        );
      if (
        !annotation ||
        annotation.source !== "terminal" ||
        !workspace ||
        !store
          .get()
          .panes.some(
            (pane) =>
              pane.pane_id === annotation.paneId &&
              pane.workspace_id === detail.workspaceId,
          )
      )
        return;
      const scope = resourceScopeForWorkspace(
        connectionClient.connectionId,
        workspace,
      );
      void addFeedback(scope, annotation, undefined, annotation.paneId);
      annotationAwaitingFocusRef.current = workspace.focused ? null : scope;
      if (!workspace.focused) void store.focusWorkspace(workspace.workspace_id);
      if (mobile) setMobileView("annotations");
    };
    window.addEventListener(
      WORKSPACE_ANNOTATION_REQUEST_EVENT,
      handleAnnotationRequest,
    );
    return () =>
      window.removeEventListener(
        WORKSPACE_ANNOTATION_REQUEST_EVENT,
        handleAnnotationRequest,
      );
  }, [addFeedback, connectionClient, mobile, setAnnotationDraftScope]);
  useEffect(() => {
    const pending = pendingInspectorRequestRef.current;
    if (!pending) return;
    if (
      pending.connectionId !== connectionClient.connectionId ||
      pending.generation !== connectionClient.generation
    ) {
      pendingInspectorRequestRef.current = null;
      return;
    }
    if (
      !s.workspaces.some(
        (workspace) => workspace.workspace_id === pending.workspaceId,
      )
    ) {
      return;
    }
    pendingInspectorRequestRef.current = null;
    openInspector(pending.view, pending.workspaceId);
  }, [connectionClient, openInspector, s.workspaces]);
  useEffect(() => {
    const handleWorktreeRemoved = (event: Event) => {
      const detail = (event as CustomEvent<WorktreeRemovedTarget>).detail;
      if (
        !detail ||
        detail.connectionId !== connectionClient.connectionId ||
        detail.generation !== connectionClient.generation ||
        !connectionClient.isCurrent()
      ) {
        return;
      }
      const scope = resourceScopeForWorkspace(
        detail.connectionId,
        detail.workspace,
      );
      const resourceKey = resourceOwnerKey(scope);
      clearFileExplorerResourceCache(
        connectionClient,
        resourceKey,
        roamgateLocalStorage,
      );
      clearDiffContentResourceState(resourceStateKey(scope));
      clearDiffViewerResourceCache(
        connectionClient,
        resourceKey,
        roamgateLocalStorage,
      );
      writeResourceFileSelection(roamgateLocalStorage, scope, null);
      const current = inspectorStateRef.current;
      if (!current || !sameResourceOwner(current.scope, scope)) return;
      fileQuickOpenRequestRef.current += 1;
      inspectorReturnFocusRef.current = null;
      commitInspectorState(null);
      setActiveDiff(emptyActiveDiffSelection());
      setActiveFilePreview(emptyActiveFilePreviewSelection());
      setMobileView("session");
    };
    window.addEventListener(WORKTREE_REMOVED_EVENT, handleWorktreeRemoved);
    return () =>
      window.removeEventListener(WORKTREE_REMOVED_EVENT, handleWorktreeRemoved);
  }, [commitInspectorState, connectionClient, setActiveFilePreview]);
  const closePaneJump = useCallback((restoreFocus = false) => {
    const target = paneJumpReturnFocusRef.current;
    const source = document.activeElement;
    paneJumpReturnFocusRef.current = null;
    paneJumpModifierRef.current = null;
    setPaneJumpSearch(null);
    setPaneJumpOpen(false);
    setPaneJumpWork(false);
    if (restoreFocus && target) {
      // Wait for unmount, without stealing focus from a new user selection.
      requestAnimationFrame(() => {
        if (target.isConnected) focusIfUnchanged(target, source);
      });
    }
  }, []);
  const selectPaneJumpIndex = useCallback(
    (index: number) => {
      const length = paneJumpOptions.length;
      const next = length > 0 ? ((index % length) + length) % length : 0;
      paneJumpIndexRef.current = next;
      setPaneJumpIndex(next);
    },
    [paneJumpOptions.length],
  );
  const activeWorkspaceId = activePane?.workspace_id;
  /** Goes to a switcher entry's pane, remembering the round trip. */
  const jumpToPaneEntry = useCallback(
    (target: PaneJumpEntry | undefined) => {
      const targetPaneId = target ? paneJumpTargetId([target], 0) : null;
      const connectionTarget = target
        ? paneJumpConnectionTarget([target], 0)
        : null;
      const source = target?.source;
      // The pane being left, not the entry that stands for it: in workspace
      // scope a workspace leads with the pane it was last used through.
      const departure =
        activePaneId && activeWorkspaceId
          ? {
              connectionId: s.activeConnectionId,
              paneId: activePaneId,
              workspaceId: activeWorkspaceId,
            }
          : null;
      if (target && departure && (targetPaneId || connectionTarget)) {
        const arrival = paneJumpLocation(target, s.activeConnectionId);
        // Remembered so that pressing the shortcut again comes back here.
        paneJumpRoundTripRef.current = { from: departure, to: arrival };
        visitWorkspace(departure.connectionId, departure.workspaceId);
        visitWorkspace(arrival.connectionId, arrival.workspaceId);
      }
      if (!targetPaneId && !connectionTarget) return;
      if (!inspectorStateRef.current?.open) setMobileView("session");
      if (targetPaneId) {
        if (source)
          void openServerSession(source, source.workspaceId, targetPaneId);
        else void store.focusPane(targetPaneId);
        return;
      }
      if (connectionTarget) {
        void store.jumpToConnectionPane(
          connectionTarget.connectionId,
          connectionTarget.paneId,
        );
      }
    },
    [activePaneId, activeWorkspaceId, s.activeConnectionId, visitWorkspace],
  );
  const commitPaneJump = useCallback(
    (index = paneJumpIndexRef.current) => {
      const target = paneJumpOptions[index];
      closePaneJump(
        !paneJumpTargetId(paneJumpOptions, index) &&
          !paneJumpConnectionTarget(paneJumpOptions, index),
      );
      // Picked on the Work board: that workspace's board, once there.
      if (paneJumpWork && target && !target.current)
        workJumpRef.current = paneJumpLocation(target, s.activeConnectionId);
      jumpToPaneEntry(target);
    },
    [
      closePaneJump,
      jumpToPaneEntry,
      paneJumpOptions,
      paneJumpWork,
      s.activeConnectionId,
    ],
  );
  // The workspace a Work board pick went to shows its Work tab.
  useEffect(() => {
    const wanted = workJumpRef.current;
    if (
      !wanted ||
      wanted.connectionId !== s.activeConnectionId ||
      wanted.workspaceId !== activeWorkspaceId
    )
      return;
    workJumpRef.current = null;
    openWork(wanted.project ? { project: wanted.project } : undefined);
  }, [s.activeConnectionId, activeWorkspaceId]);
  // A project picked on the Work board: its coordinator's workspace, being
  // shown, keeps the Work tab on that project.
  useEffect(() => {
    const follow = (event: Event) => {
      const detail = (event as CustomEvent<WorkFollow>).detail;
      if (detail?.connectionId && detail.workspaceId && detail.project)
        workJumpRef.current = { ...detail };
    };
    window.addEventListener(WORK_FOLLOW_EVENT, follow);
    return () => window.removeEventListener(WORK_FOLLOW_EVENT, follow);
  }, []);
  // The phone's workspace list searches the way the switcher does.
  const [workspaceSearch, setWorkspaceSearch] = useState("");
  // It opens on the recent list, the switcher's, or on the whole tree when
  // that is what this browser showed last.
  const [workspaceTreeShown, setWorkspaceTreeShown] = useState(
    readWorkspaceSheetAll,
  );
  // Its agents idle while their side tasks run, as the tree read them.
  const workspaceBackgroundOf = usePaneJumpBackground();
  // The phone's workspace list: what needs the user first, with what for.
  const workspaceAttention = useCallback(
    (entries: PaneJumpEntry[]) =>
      withWaitsOn(
        needsYouFirst(entries),
        s.activeConnectionId,
        reviewState.prompts,
      ),
    [s.activeConnectionId, reviewState.prompts],
  );
  // Other connections' workspaces, read from the summary the tree lists them
  // by while the phone's list is open: a connection this browser holds no
  // session for is searched too, as on the desktop.
  const workspaceSearchSessions = useAllServerAgentSessions(
    mobile && mobileView === "workspaces",
  );
  const workspaceSearchServerEntries = useMemo(
    () =>
      serverSessionPaneEntries(
        s.connections,
        workspaceSearchSessions.snapshots,
        s.activeConnectionId,
        new Set(
          connectionSessions
            .filter((view) => !view.active && view.loaded)
            .map((view) => view.connection.id),
        ),
      ),
    [
      connectionSessions,
      s.activeConnectionId,
      s.connections,
      workspaceSearchSessions.snapshots,
    ],
  );
  // The phone's recent list is the switcher's: the workspaces the user saw
  // last first, on every connection it can reach; what needs the user shows
  // but does not reorder them.
  const workspaceRecentEntries = useMemo(
    () =>
      mobile && !workspaceTreeShown
        ? withWaitsOn(
            paneJumpEntries(
              {
                layout: s.layout,
                panes: s.panes,
                recentPaneIds: s.recentPaneIds,
                tabs: s.tabs,
                workspaces: s.workspaces,
              },
              activePaneId,
              connectionSessions,
              "workspaces",
              {
                activeConnectionId: s.activeConnectionId,
                keys: workspaceHistory,
                visitedAt: workspaceVisitedAt,
              },
              workspaceSearchServerEntries,
            ),
            s.activeConnectionId,
            reviewState.prompts,
          )
        : null,
    [
      activePaneId,
      connectionSessions,
      mobile,
      reviewState.prompts,
      s.activeConnectionId,
      s.layout,
      s.panes,
      s.recentPaneIds,
      s.tabs,
      s.workspaces,
      workspaceHistory,
      workspaceSearchServerEntries,
      workspaceTreeShown,
      workspaceVisitedAt,
    ],
  );
  const workspaceSearchResults = useMemo(
    () =>
      mobile && workspaceSearch.trim()
        ? workspaceAttention(
            paneSearchEntries(
              {
                layout: s.layout,
                panes: s.panes,
                recentPaneIds: s.recentPaneIds,
                tabs: s.tabs,
                workspaces: s.workspaces,
              },
              workspaceSearch,
              activePaneId,
              connectionSessions,
              "workspaces",
              {
                activeConnectionId: s.activeConnectionId,
                keys: workspaceHistory,
                visitedAt: workspaceVisitedAt,
              },
              undefined,
              workspaceSearchServerEntries,
            ),
          )
        : null,
    [
      activePaneId,
      connectionSessions,
      mobile,
      s.activeConnectionId,
      s.layout,
      s.panes,
      s.recentPaneIds,
      s.tabs,
      s.workspaces,
      workspaceHistory,
      workspaceSearch,
      workspaceAttention,
      workspaceSearchServerEntries,
      workspaceVisitedAt,
    ],
  );
  const paneJumpLanding = usePaneJumpLanding(
    paneJumpOpen && paneJumpSearch !== null,
    paneJumpOptions,
    paneJumpIndexRef,
    selectPaneJumpIndex,
  );
  const movePaneJumpSelection = useCallback(
    (delta: number) => {
      paneJumpLanding.moved();
      selectPaneJumpIndex(paneJumpIndexRef.current + delta);
    },
    [paneJumpLanding, selectPaneJumpIndex],
  );
  const pickPaneJumpIndex = useCallback(
    (index: number) => {
      paneJumpLanding.moved();
      selectPaneJumpIndex(index);
    },
    [paneJumpLanding, selectPaneJumpIndex],
  );
  const defaultPaneJumpIndex = useCallback(
    () =>
      paneJumpDefaultIndex(
        paneJumpOptions,
        s.activeConnectionId,
        paneJumpRoundTripRef.current,
        paneJumpScope,
      ),
    [paneJumpOptions, paneJumpScope, s.activeConnectionId],
  );
  // Typed search drops the held modifier: releasing it must keep the list open
  // instead of committing the way the recent switcher does.
  const openPaneJumpSearch = useCallback(() => {
    if (paneJumpOptions.length === 0) return;
    paneJumpReturnFocusRef.current =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    paneJumpModifierRef.current = null;
    paneJumpIndexRef.current = 0;
    setPaneJumpIndex(0);
    setPaneJumpSearch("");
    setPaneJumpOpen(true);
  }, [paneJumpOptions.length]);
  // The count's button: Find, showing only what needs the user.
  const openNeedsYou = useCallback(() => {
    openPaneJumpSearch();
    setPaneJumpSearch(NEEDS_YOU_QUERY);
  }, [openPaneJumpSearch]);
  const changePaneJumpSearch = useCallback(
    (value: string) => {
      paneJumpLanding.land();
      paneJumpIndexRef.current = 0;
      setPaneJumpIndex(0);
      setPaneJumpSearch(value);
    },
    [paneJumpLanding],
  );

  useLayoutEffect(() => {
    if (resourceRuntimeKeyRef.current === resourceUiKey) return;
    resourceRuntimeKeyRef.current = resourceUiKey;
    setConfiguration(null);
    fileQuickOpenRequestRef.current += 1;
    pendingInspectorRequestRef.current = null;
    inspectorReturnFocusRef.current = null;
    commitInspectorState(null);
    setActiveDiff(emptyActiveDiffSelection());
    setActiveFilePreview(emptyActiveFilePreviewSelection());
    annotationAwaitingFocusRef.current = null;
    setAnnotationPreferredPaneId(undefined);
    setAnnotationDeliveryBusy(false);
    setDeliveredPaneId(null);
    setAnnotationsOpen(false);
    setFocusedAnnotationId(null);
    paneJumpReturnFocusRef.current = null;
    setPaneJumpOpen(false);
    setPaneJumpIndex(0);
    setPaneJumpSearch(null);
    setMobileView((current) => (current === "assistant" ? current : "session"));
  }, [commitInspectorState, resourceUiKey, setActiveFilePreview]);

  useEffect(() => {
    store.init();
  }, []);
  useEffect(() => startFrontendFreshness(), []);
  const freshness = useSyncExternalStore(
    subscribeFrontendFreshness,
    frontendFreshnessState,
  );
  // Dismissed, the notice comes back after a while: the page still runs
  // the old build.
  const [freshnessHiddenUntil, setFreshnessHiddenUntil] = useState(0);
  useEffect(() => {
    if (!freshnessHiddenUntil) return;
    const timer = window.setTimeout(
      () => setFreshnessHiddenUntil(0),
      Math.max(0, freshnessHiddenUntil - Date.now()),
    );
    return () => window.clearTimeout(timer);
  }, [freshnessHiddenUntil]);
  const freshnessNotice =
    freshness.stale && freshness.notice && !freshnessHiddenUntil
      ? freshness.notice
      : null;
  const hideFreshnessNotice = () =>
    setFreshnessHiddenUntil(Date.now() + FRESHNESS_NOTICE_SNOOZE_MS);
  useEffect(() => {
    if (!mobile) return;
    const current = inspectorStateRef.current;
    setMobileView(
      annotationsOpen
        ? "annotations"
        : assistantOpen
          ? "assistant"
          : current?.open
            ? current.view
            : "session",
    );
  }, [annotationsOpen, assistantOpen, mobile]);
  const mobileSessionKey = JSON.stringify([
    resourceUiKey,
    activePane?.tab_id,
    activePaneHasAgent,
  ]);
  const restoredMobileSessionRef = useRef<string | null>(null);
  useEffect(() => {
    if (!mobile) {
      restoredMobileSessionRef.current = null;
      return;
    }
    if (
      !activePaneId ||
      s.pendingFocusWorkspaceId ||
      restoredMobileSessionRef.current === mobileSessionKey
    )
      return;
    if (inspectorStateRef.current?.open || annotationsOpen || assistantOpen) {
      restoredMobileSessionRef.current = mobileSessionKey;
      return;
    }
    if (mobileView !== "session") return;
    restoredMobileSessionRef.current = mobileSessionKey;
    activateTerminalSurface();
  }, [
    activateTerminalSurface,
    activePaneId,
    annotationsOpen,
    assistantOpen,
    mobile,
    mobileSessionKey,
    mobileView,
    s.pendingFocusWorkspaceId,
  ]);
  useLayoutEffect(() => {
    if (!annotationScope || annotationWorkspace) return;
    selectAnnotationDraft(null);
    annotationAwaitingFocusRef.current = null;
    setAnnotationsOpen(false);
    setFocusedAnnotationId(null);
    setAnnotationPreferredPaneId(undefined);
    setDeliveredPaneId(null);
    setAnnotationDeliveryBusy(false);
    if (mobileView === "annotations") setMobileView("session");
  }, [annotationScope, annotationWorkspace, mobileView, selectAnnotationDraft]);
  useEffect(() => {
    if (!focusedWorkspace) return;
    const scope = resourceScopeForWorkspace(
      connectionClient.connectionId,
      focusedWorkspace,
    );
    const pending = annotationAwaitingFocusRef.current;
    if (
      pending &&
      (pending.workspaceId !== scope.workspaceId ||
        !sameResourceOwner(pending, scope)) &&
      s.pendingFocusWorkspaceId === pending.workspaceId
    )
      return;
    annotationAwaitingFocusRef.current = null;
    const current = annotationScopeRef.current;
    const sameOwner = current && sameResourceOwner(current, scope);
    if (sameOwner && current.workspaceId === scope.workspaceId) return;
    setAnnotationDraftScope(scope, !!sameOwner && annotationsOpen);
  }, [
    annotationsOpen,
    annotationScopeRef,
    connectionClient.connectionId,
    focusedWorkspace,
    s.pendingFocusWorkspaceId,
    resourceUiKey,
    setAnnotationDraftScope,
  ]);
  useEffect(() => {
    if (!annotationScope || !annotationWorkspace) return;
    commitAnnotations((current) =>
      current.map((annotation) => {
        if (annotation.source !== "terminal") return annotation;
        const stale = !s.panes.some(
          (pane) => pane.pane_id === annotation.paneId,
        );
        return stale === !!annotation.stale
          ? annotation
          : { ...annotation, stale };
      }),
    );
  }, [annotationScope, annotationWorkspace, commitAnnotations, s.panes]);
  // The workspace the inspector last followed a switch to: a switch shows
  // or hides it as that workspace had it, a reload brings it back.
  const inspectorFollowedRef = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (!focusedWorkspace || s.pendingFocusWorkspaceId) return;
    const followed = `${connectionClient.connectionId}\n${focusedWorkspace.workspace_id}`;
    const switched = inspectorFollowedRef.current !== followed;
    inspectorFollowedRef.current = followed;
    const current = inspectorStateRef.current;
    // Shown for a project picked on the Work board: its Work tab is asked
    // for once there, whatever this workspace had shown.
    const jump = workJumpRef.current;
    if (
      jump?.project &&
      jump.connectionId === connectionClient.connectionId &&
      jump.workspaceId === focusedWorkspace.workspace_id
    )
      return;
    if (current?.open) {
      const routedWorkspace = resolveWorkspaceForScope(
        current.scope,
        s.workspaces,
      );
      if (routedWorkspace?.workspace_id === focusedWorkspace.workspace_id)
        return;
    } else if (
      mobile ||
      !switched ||
      !inspectorWasShown(
        roamgateLocalStorage,
        connectionClient.connectionId,
        focusedWorkspace.workspace_id,
      )
    )
      return;
    keepInspectorForWorkspace(focusedWorkspace.workspace_id);
  }, [
    connectionClient.connectionId,
    focusedWorkspace,
    keepInspectorForWorkspace,
    mobile,
    s.pendingFocusWorkspaceId,
    s.workspaces,
  ]);
  // Follow tab switches while History is open: the view pins its session to
  // originPaneId, which tab changes never update on their own. Pane focus
  // changes within the same tab keep the current pin.
  const inspectorHistoryTabRef = useRef<string | null>(null);
  useLayoutEffect(() => {
    const current = inspectorStateRef.current;
    const workspace =
      current?.open && current.view === "history"
        ? resolveWorkspaceForScope(current.scope, s.workspaces)
        : undefined;
    const activeTabId = workspace?.active_tab_id ?? null;
    const previousTabId = inspectorHistoryTabRef.current;
    inspectorHistoryTabRef.current = activeTabId;
    if (!current?.open || current.view !== "history" || !workspace) return;
    if (s.pendingFocusWorkspaceId) return;
    const originMissing =
      !!current.originPaneId &&
      !s.panes.some((pane) => pane.pane_id === current.originPaneId);
    const tabSwitched =
      previousTabId !== null &&
      activeTabId !== null &&
      previousTabId !== activeTabId;
    if (!originMissing && !tabSwitched) return;
    const workspacePanes = s.panes.filter(
      (pane) => pane.workspace_id === workspace.workspace_id,
    );
    const activePaneId = activePaneIdForSnapshot(s);
    const routedPane =
      workspacePanes.find((pane) => pane.pane_id === activePaneId) ??
      workspacePanes.find((pane) => pane.focused);
    if (mobile) {
      activateTerminalSurface();
      return;
    }
    const historyPane = paneHasAgentHistory(routedPane)
      ? routedPane
      : workspacePanes.find(paneHasAgentHistory);
    if (!historyPane || historyPane.pane_id === current.originPaneId) return;
    commitInspectorState({ ...current, originPaneId: historyPane.pane_id });
  }, [activateTerminalSurface, commitInspectorState, mobile, s]);
  useEffect(() => {
    if (paneJumpOpen && paneJumpSearch === null && paneJumpOptions.length === 0)
      closePaneJump();
    if (paneJumpIndexRef.current >= paneJumpOptions.length) {
      selectPaneJumpIndex(paneJumpOptions.length - 1);
    }
  }, [
    closePaneJump,
    paneJumpOpen,
    paneJumpOptions.length,
    paneJumpSearch,
    selectPaneJumpIndex,
  ]);
  useLayoutEffect(() => {
    const current = inspectorStateRef.current;
    if (!current) return;
    const workspace = resolveWorkspaceForScope(current.scope, s.workspaces);
    if (!workspace) {
      if (s.status === "connected" && s.lastRefresh > 0) {
        fileQuickOpenRequestRef.current += 1;
        inspectorReturnFocusRef.current = null;
        commitInspectorState(null);
        setActiveDiff(emptyActiveDiffSelection());
        setActiveFilePreview(emptyActiveFilePreviewSelection());
        setMobileView("session");
      }
      return;
    }
    if (workspace.workspace_id === current.scope.workspaceId) return;
    const scope = resourceScopeForWorkspace(
      connectionClient.connectionId,
      workspace,
    );
    commitInspectorState({ ...current, scope });
    if (current.view === "files" && activeFilePreview.entry) {
      loadInspectorFilePreview(workspace.workspace_id, activeFilePreview.entry);
    }
  }, [
    activeFilePreview.entry,
    commitInspectorState,
    connectionClient,
    loadInspectorFilePreview,
    setActiveFilePreview,
    s.lastRefresh,
    s.status,
    s.workspaces,
  ]);
  useEffect(() => {
    if (!focusedWorkspace) return;
    const scope = resourceScopeForWorkspace(
      connectionClient.connectionId,
      focusedWorkspace,
    );
    const resourceKey = resourceOwnerKey(scope);
    if (
      !inspectorState?.open ||
      !sameResourceOwner(inspectorState.scope, scope)
    ) {
      void prefetchFileExplorerWorkspace(
        focusedWorkspace.workspace_id,
        connectionClient,
        resourceKey,
      );
    }
    if (
      !inspectorState?.open ||
      !sameResourceOwner(inspectorState.scope, scope)
    ) {
      void prefetchDiffViewerWorkspace(
        focusedWorkspace.workspace_id,
        connectionClient,
        resourceKey,
      );
    }
  }, [connectionClient, focusedWorkspace, inspectorState]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || e.keyCode === 229) return;
      if (configuration) {
        if (
          e.key === "Escape" &&
          document.querySelector(".configuration-loading")
        ) {
          e.preventDefault();
          e.stopPropagation();
          closeConfiguration();
        }
        return;
      }
      // The review has its own keys (Esc included); see reviewKeyRoute for
      // the app's shortcuts that reach past it.
      // The reviews panel has its own keys (Esc, j/k...) while focused;
      // the app's shortcuts that reach past the review reach past it too.
      if (
        (e.target as HTMLElement | null)?.closest?.(".mr-reviews-panel") &&
        reviewKeyRoute(
          (id) => shortcutMatches(e, id),
          store.get().overlayOpen,
        ) === "review"
      )
        return;
      if (
        document.querySelector(
          ".modal-backdrop, .agent-tasks-backdrop, .command-popover, .context-menu, .task-inbox-popover",
        ) ||
        document.getElementById(CONFIG_MENU_ID)
      )
        return;
      // Open but not yet rendered: its chunk is loading, so dismiss it here.
      if (
        shortcutCheatSheetOpen &&
        (e.key === "Escape" || shortcutMatches(e, "shortcuts.show"))
      ) {
        e.preventDefault();
        e.stopPropagation();
        if (!e.repeat) setShortcutCheatSheetOpen(false);
        return;
      }
      if (paneJumpOpen) {
        const paneJumpNavigationKey =
          e.key === "Tab" ||
          e.key === "ArrowDown" ||
          e.key === "ArrowUp" ||
          e.key === "Enter" ||
          e.key === "Escape";
        const paneJumpSearchShortcut = shortcutMatches(e, "panes.search");
        if (paneJumpSearch !== null) {
          if (paneJumpSearchShortcut || paneJumpNavigationKey) {
            e.preventDefault();
            e.stopPropagation();
            if (paneJumpSearchShortcut && e.repeat) return;
            if (paneJumpSearchShortcut || e.key === "Escape")
              closePaneJump(true);
            else if (e.key === "Tab")
              movePaneJumpSelection(e.shiftKey ? -1 : 1);
            else if (e.key === "ArrowDown") movePaneJumpSelection(1);
            else if (e.key === "ArrowUp") movePaneJumpSelection(-1);
            else commitPaneJump();
          } else if (shortcutMatches(e, "panes.recent")) {
            e.preventDefault();
            e.stopPropagation();
            movePaneJumpSelection(e.shiftKey ? -1 : 1);
          }
          // Every other key belongs to the search field, and no workspace
          // shortcut may fire while it has focus.
          return;
        }
        // Keep the opening modifiers held: Ctrl+K on macOS, Ctrl+Alt+K
        // on Windows/Linux, and Shift when cycling backwards.
        if (
          paneJumpSearchShortcut ||
          e.code === "KeyK" ||
          e.key.toLowerCase() === "k"
        ) {
          e.preventDefault();
          e.stopPropagation();
          openPaneJumpSearch();
          return;
        }
        if (paneJumpNavigationKey) {
          e.preventDefault();
          e.stopPropagation();
          if (e.key === "Tab") {
            movePaneJumpSelection(e.shiftKey ? -1 : 1);
          } else if (e.key === "ArrowDown") {
            movePaneJumpSelection(1);
          } else if (e.key === "ArrowUp") {
            movePaneJumpSelection(-1);
          } else if (e.key === "Enter") {
            commitPaneJump();
          } else if (e.key === "Escape") {
            closePaneJump();
          }
          return;
        }
        if (
          !["Control", "Shift", "Alt", "Meta"].includes(e.key) &&
          !shortcutMatches(e, "panes.recent")
        ) {
          closePaneJump();
        }
      }
      const paneJumpShortcut = shortcutMatches(e, "panes.recent");
      if (paneJumpShortcut) {
        if (blocksNavigationShortcuts(e.target, e)) return;
        if (paneJumpOptions.length === 0) return;
        e.preventDefault();
        e.stopPropagation();
        if (!paneJumpOpen && !e.repeat) {
          paneJumpModifierRef.current = e.ctrlKey
            ? "ctrlKey"
            : e.altKey
              ? "altKey"
              : e.metaKey
                ? "metaKey"
                : null;
          selectPaneJumpIndex(defaultPaneJumpIndex());
          setPaneJumpOpen(true);
        } else if (paneJumpOpen) {
          movePaneJumpSelection(e.shiftKey ? -1 : 1);
        }
        return;
      }
      if (shortcutMatches(e, "panes.search")) {
        if (blocksNavigationShortcuts(e.target, e)) return;
        e.preventDefault();
        e.stopPropagation();
        // On the Work board: the workspaces' boards to switch to.
        setPaneJumpWork(workTabShownRef.current);
        openPaneJumpSearch();
        return;
      }
      if (
        shortcutMatches(e, "activity.open") &&
        !blocksNavigationShortcuts(e.target, e)
      ) {
        handleActivityShortcut(e);
        return;
      }
      if (
        shortcutMatches(e, "usage.open") &&
        !blocksNavigationShortcuts(e.target, e)
      ) {
        handleUsageShortcut(e);
        return;
      }
      if (
        shortcutMatches(e, "reviews.inbox") &&
        !blocksNavigationShortcuts(e.target, e)
      ) {
        handleMrReviewsShortcut(e);
        return;
      }
      if (
        shortcutMatches(e, "work.board") &&
        !blocksNavigationShortcuts(e.target, e)
      ) {
        handleWorkShortcut(e);
        return;
      }
      if (shortcutMatches(e, "companion.call")) {
        if (!voiceFronting()) return;
        e.preventDefault();
        e.stopPropagation();
        if (!e.repeat) callCompanion();
        return;
      }
      if (shortcutMatches(e, "companion.ask")) {
        if (!voiceFronting()) return;
        e.preventDefault();
        e.stopPropagation();
        if (!e.repeat) askCompanion();
        return;
      }
      if (shortcutMatches(e, "shortcuts.show")) {
        if (mobile) return;
        e.preventDefault();
        e.stopPropagation();
        if (!e.repeat) setShortcutCheatSheetOpen(true);
        return;
      }
      if (shortcutMatches(e, "terminal.focus")) {
        if (mobile) return;
        e.preventDefault();
        e.stopPropagation();
        if (!e.repeat) activateTerminalSurface();
        return;
      }
      if (e.key === "Escape") {
        if (
          document.getElementById(CONFIG_MENU_ID) ||
          document.querySelector(
            ".context-menu, .command-popover, .modal-backdrop, .agent-tasks-backdrop",
          )
        ) {
          return;
        }
        const current = store.get();
        const canDismissUpdate =
          current.updateInfo?.update_available && !current.updateInstalling;
        if (current.notice || canDismissUpdate) {
          // In a field (a comment box, a prompt) Esc is the field's too:
          // taken here, a notice left by a `:` command cost the comment
          // box's first Esc.
          if (!isEditableElement(e.target)) {
            e.preventDefault();
            e.stopPropagation();
          }
          if (current.notice) store.clearNotice();
          if (canDismissUpdate) store.dismissUpdate();
          return;
        }
        return;
      }
      const tabAction = tabShortcutAction(e);
      if (tabAction) {
        e.preventDefault();
        e.stopPropagation();
        if (
          blocksNavigationShortcuts(e.target, e) ||
          document.querySelector(".modal-backdrop")
        ) {
          return;
        }
        if (e.repeat && (tabAction === "create" || tabAction === "close")) {
          return;
        }

        const current = store.get();
        const focusedWorkspace = current.workspaces.find(
          (workspace) => workspace.focused,
        );
        if (!focusedWorkspace) return;
        if (tabAction === "create") {
          void store.createTab(focusedWorkspace.workspace_id, {
            numberedLabel: true,
          });
          return;
        }

        const overlayTab = current.overlayOpen
          ? current.overlayTabs.find(
              (tab) => tab.workspace_id === focusedWorkspace.workspace_id,
            )
          : undefined;
        if (tabAction === "close" && overlayTab) {
          // Closes the overlay's pane, or the overlay tab with its last.
          const target = closeShortcutTarget(
            overlayTab.tab_id,
            current.overlayPanes,
            overlayActivePaneId(current),
          );
          if (target?.type === "pane") requestClosePane(target.id);
          else if (target?.type === "tab") requestCloseTab(target.id);
          return;
        }
        // Moving to another tab puts the overlay away.
        if (overlayTab) void store.hideOverlay();
        const tabs = current.tabs.filter(
          (tab) => tab.workspace_id === focusedWorkspace.workspace_id,
        );
        const tabIds = new Set(tabs.map((tab) => tab.tab_id));
        const activeTabId = [
          focusedWorkspace.active_tab_id,
          current.layout?.tab_id,
          tabs.find((tab) => tab.focused)?.tab_id,
        ].find((tabId): tabId is string => !!tabId && tabIds.has(tabId));
        if (tabAction === "close") {
          const target = closeShortcutTarget(
            activeTabId,
            current.panes,
            activePaneIdForSnapshot(current),
          );
          if (target?.type === "pane") requestClosePane(target.id);
          else if (target?.type === "tab") requestCloseTab(target.id);
          return;
        }

        const targetTabId = adjacentTabId(
          tabs,
          activeTabId,
          tabAction,
          tabPinsFor(current.activeConnectionId),
        );
        if (!targetTabId || targetTabId === activeTabId) return;
        store.focusTab(targetTabId);
        return;
      }
      if (shortcutMatches(e, "overlay.fullscreen")) {
        // Only while the overlay shows; otherwise the key is the shell's.
        if (
          store.get().overlayOpen &&
          !blocksNavigationShortcuts(e.target, e) &&
          !document.querySelector(".modal-backdrop")
        ) {
          e.preventDefault();
          e.stopPropagation();
          if (!e.repeat) requestOverlayFullscreenToggle();
          return;
        }
      }
      if (shortcutMatches(e, "overlay.toggle")) {
        // Typing into a terminal reaches here, since isEditableElement
        // stops at the xterm textarea; so the same key hides the overlay
        // from its own shell.
        if (
          blocksNavigationShortcuts(e.target, e) ||
          document.querySelector(".modal-backdrop")
        ) {
          return;
        }
        e.preventDefault();
        e.stopPropagation();
        if (!e.repeat) toggleOverlayTab();
        return;
      }
      const paneAction = paneShortcutAction(e);
      if (paneAction) {
        e.preventDefault();
        e.stopPropagation();
        if (
          blocksNavigationShortcuts(e.target, e) ||
          document.querySelector(".modal-backdrop")
        ) {
          return;
        }
        if (e.repeat && paneAction.type !== "focus") return;

        const current = store.get();
        const focusedWorkspace = current.workspaces.find((w) => w.focused);
        const activeTab =
          current.tabs.find(
            (tab) => tab.tab_id === focusedWorkspace?.active_tab_id,
          ) ?? current.tabs.find((tab) => tab.focused);
        // The overlay, while shown, takes the pane keys for its own tab.
        const overlayPaneId = overlayActivePaneId(current);
        // Resolve the selection only while it belongs to the visible layout,
        // then fall back to tab-local panes like the command menu does.
        const layoutActivePaneId = activePaneIdForSnapshot(current);
        const activePane =
          (current.overlayOpen
            ? current.overlayPanes.find(
                (pane) => pane.pane_id === overlayPaneId,
              )
            : undefined) ??
          current.panes.find((pane) => pane.pane_id === layoutActivePaneId) ??
          current.panes.find(
            (pane) => pane.tab_id === activeTab?.tab_id && pane.focused,
          ) ??
          current.panes.find((pane) => pane.tab_id === activeTab?.tab_id);
        if (!activePane) return;
        if (paneAction.type === "split") {
          void store.splitPane(activePane.pane_id, paneAction.direction);
        } else if (paneAction.type === "zoom") {
          void store.zoomPane(activePane.pane_id);
        } else if (paneAction.type === "move") {
          void store.movePane(activePane.pane_id, paneAction.direction);
        } else {
          void store.focusPaneDirection(
            activePane.pane_id,
            paneAction.direction,
          );
        }
        return;
      }
      const tabIndex = tabShortcutIndex(e);
      if (tabIndex !== null) {
        if (blocksNavigationShortcuts(e.target, e)) return;
        const current = store.get();
        const focusedWorkspace = current.workspaces.find((w) => w.focused);
        // Number shortcuts address tab-strip positions, pinned tabs first.
        const tabs = orderTabsForDisplay(
          current.tabs.filter(
            (tab) => tab.workspace_id === focusedWorkspace?.workspace_id,
          ),
          tabPinsFor(current.activeConnectionId),
        );
        const targetTab = tabs[tabIndex];
        if (!targetTab) return;
        e.preventDefault();
        e.stopPropagation();
        if (current.overlayOpen) void store.hideOverlay();
        store.focusTab(targetTab.tab_id);
        return;
      }
      if (isWorkspaceInspectorShortcut(e)) {
        if (blocksAppShortcut(e)) return;
        e.preventDefault();
        e.stopPropagation();
        toggleWorkspaceInspector();
        return;
      }
      if (shortcutMatches(e, "inspector.expand")) {
        if (mobile || blocksAppShortcut(e)) return;
        e.preventDefault();
        e.stopPropagation();
        if (e.repeat) return;
        const current = inspectorStateRef.current;
        if (!current?.open) toggleWorkspaceInspector();
        setInspectorExpanded(!current?.open || !current.expanded);
        return;
      }
      if (shortcutMatches(e, "annotations.toggle")) {
        if (blocksAppShortcut(e)) return;
        e.preventDefault();
        e.stopPropagation();
        if (!e.repeat) toggleAnnotations();
        return;
      }
      if (shortcutMatches(e, "reviews.list")) {
        if (blocksNavigationShortcuts(e.target, e)) return;
        e.preventDefault();
        e.stopPropagation();
        // The Reviews tab's Local reviews; the review keeps its place in
        // Changes.
        if (!e.repeat) toggleLocalReviews();
        return;
      }
      if (shortcutMatches(e, "review.toggle")) {
        if (blocksNavigationShortcuts(e.target, e)) return;
        e.preventDefault();
        e.stopPropagation();
        if (!e.repeat) void toggleReviewRef.current();
        return;
      }
      // Its chord types nothing, so it works from any text box too.
      if (shortcutMatches(e, "assistant.toggle")) {
        e.preventDefault();
        e.stopPropagation();
        if (!e.repeat) toggleAssistant();
        return;
      }
      const fileExplorerShortcut = shortcutMatches(e, "files.toggle");
      if (fileExplorerShortcut) {
        if (blocksAppShortcut(e)) return;
        e.preventDefault();
        e.stopPropagation();
        toggleFileExplorer();
        return;
      }
      const workspacesShortcut = shortcutMatches(e, "workspaces.open");
      if (workspacesShortcut) {
        if (blocksNavigationShortcuts(e.target, e)) return;
        e.preventDefault();
        e.stopPropagation();
        openWorkspaces();
        return;
      }
      const diffViewerShortcut = shortcutMatches(e, "diff.toggle");
      if (diffViewerShortcut) {
        if (blocksAppShortcut(e)) return;
        e.preventDefault();
        e.stopPropagation();
        toggleDiffViewer();
        return;
      }
      if (shortcutMatches(e, "zen.toggle")) {
        if (blocksAppShortcut(e)) return;
        e.preventDefault();
        e.stopPropagation();
        toggleZenMode();
        return;
      }
      if (
        !shortcutMatches(e, "sidebar.toggle") ||
        blocksNavigationShortcuts(e.target, e)
      )
        return;
      e.preventDefault();
      toggleSidebar();
    };
    const onKeyUp = (e: KeyboardEvent) => {
      const modifier = paneJumpModifierRef.current;
      if (paneJumpOpen && modifier && !e[modifier]) {
        e.preventDefault();
        e.stopPropagation();
        commitPaneJump();
      }
    };
    const onBlur = () => {
      if (paneJumpOpen) closePaneJump();
    };
    window.addEventListener("keydown", onKey, { capture: true });
    window.addEventListener("keyup", onKeyUp, { capture: true });
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKey, { capture: true });
      window.removeEventListener("keyup", onKeyUp, { capture: true });
      window.removeEventListener("blur", onBlur);
    };
  }, [
    activateTerminalSurface,
    closeConfiguration,
    closePaneJump,
    commitPaneJump,
    configuration,
    defaultPaneJumpIndex,
    movePaneJumpSelection,
    mobile,
    openPaneJumpSearch,
    openWorkspaces,
    paneJumpOpen,
    paneJumpOptions.length,
    paneJumpSearch,
    selectPaneJumpIndex,
    setInspectorExpanded,
    shortcutCheatSheetOpen,
    toggleAnnotations,
    toggleAssistant,
    toggleDiffViewer,
    toggleFileExplorer,
    toggleOverlayTab,
    toggleSidebar,
    toggleWorkspaceInspector,
    toggleZenMode,
  ]);
  useEffect(() => {
    const media = window.matchMedia(SYSTEM_THEME_QUERY);
    const onChange = (event: MediaQueryListEvent) => {
      setSystemTheme(resolveSystemTheme(event));
    };
    media.addEventListener("change", onChange);
    return () => media.removeEventListener("change", onChange);
  }, []);
  useLayoutEffect(() => {
    document.documentElement.dataset.theme = resolvedTheme;
    document.documentElement.style.colorScheme = resolvedTheme;
    document.documentElement.dataset.accent = accentColor;
    if (blackBackground) document.documentElement.dataset.black = "";
    else delete document.documentElement.dataset.black;
    document.documentElement.style.zoom =
      uiScale === UI_SCALE_DEFAULT ? "" : String(uiScale / 100);
    if (uiScale === UI_SCALE_DEFAULT) {
      document.documentElement.style.removeProperty("--ui-scale");
    } else {
      document.documentElement.style.setProperty(
        "--ui-scale",
        String(uiScale / 100),
      );
    }
    // Radix positions popovers using getBoundingClientRect. Some engines
    // return pre-zoom layout px instead of visual viewport px under CSS
    // zoom, which breaks the static 1/zoom portal compensation. Measure the
    // actual ratio and compensate with it so anchoring works either way.
    const zoomProbe = document.createElement("div");
    zoomProbe.style.cssText =
      "position:fixed;top:100px;left:0;width:1px;height:1px;pointer-events:none;visibility:hidden";
    document.body.append(zoomProbe);
    const zoomRectRatio = zoomProbe.getBoundingClientRect().top / 100;
    zoomProbe.remove();
    if (zoomRectRatio > 0) {
      document.documentElement.style.setProperty(
        "--popover-portal-zoom",
        String(1 / zoomRectRatio),
      );
      document.documentElement.style.setProperty(
        "--popover-content-zoom",
        String(zoomRectRatio),
      );
    } else {
      document.documentElement.style.removeProperty("--popover-portal-zoom");
      document.documentElement.style.removeProperty("--popover-content-zoom");
    }
  }, [accentColor, blackBackground, resolvedTheme, theme, uiScale]);
  useEffect(() => {
    roamgateLocalStorage.setItem(THEME_KEY, theme);
  }, [theme]);
  useEffect(() => {
    roamgateLocalStorage.setItem(
      BLACK_BACKGROUND_KEY,
      serializeBlackBackground(blackBackground),
    );
  }, [blackBackground]);
  useEffect(() => {
    roamgateLocalStorage.setItem(ACCENT_COLOR_KEY, accentColor);
  }, [accentColor]);
  useEffect(() => {
    roamgateLocalStorage.setItem(UI_SCALE_KEY, String(uiScale));
  }, [uiScale]);
  useEffect(() => {
    roamgateLocalStorage.setItem(
      TERMINAL_FONT_SCALE_KEY,
      String(terminalFontScale),
    );
  }, [terminalFontScale]);
  useEffect(() => {
    roamgateLocalStorage.setItem(TERMINAL_FONT_FAMILY_KEY, terminalFontName);
  }, [terminalFontName]);
  useEffect(() => {
    roamgateLocalStorage.setItem(ZEN_MODE_KEY, serializeZenMode(zenMode));
  }, [zenMode]);
  useEffect(() => {
    roamgateLocalStorage.setItem(
      MOBILE_TERMINAL_SHORTCUTS_STORAGE_KEY,
      serializeMobileTerminalShortcutRows(mobileTerminalShortcuts),
    );
  }, [mobileTerminalShortcuts]);
  useEffect(() => {
    roamgateLocalStorage.setItem(
      MOBILE_TERMINAL_SIDE_SHORTCUTS_STORAGE_KEY,
      serializeMobileTerminalSideShortcuts(mobileTerminalSideShortcuts),
    );
  }, [mobileTerminalSideShortcuts]);
  useEffect(() => {
    roamgateLocalStorage.setItem(
      TERMINAL_THEME_SELECTION_STORAGE_KEY,
      serializeTerminalThemeSelection(terminalThemeSelection),
    );
  }, [terminalThemeSelection]);
  useEffect(() => {
    roamgateLocalStorage.setItem(
      CUSTOM_TERMINAL_THEMES_STORAGE_KEY,
      serializeCustomTerminalThemes(customTerminalThemes),
    );
  }, [customTerminalThemes]);
  useEffect(
    () =>
      subscribeLocalStorage((key) => {
        if (key === null || key === THEME_KEY) setTheme(loadTheme());
        if (key === null || key === BLACK_BACKGROUND_KEY)
          setBlackBackground(loadBlackBackground());
        if (key === null || key === ACCENT_COLOR_KEY)
          setAccentColor(loadAccentColor());
        if (key === null || key === UI_SCALE_KEY) setUiScale(loadUiScale());
        if (
          key === null ||
          key === TERMINAL_FONT_SCALE_KEY ||
          key === UI_SCALE_KEY
        )
          setTerminalFontScale(loadTerminalFontScale());
        if (key === null || key === TERMINAL_FONT_FAMILY_KEY)
          setTerminalFontName(loadTerminalFontFamily());
        if (key === null || key === ZEN_MODE_KEY) applyZenMode(loadZenMode());
        if (key === null || key === "sidebarWidth")
          setSidebarWidth(loadSidebarWidth());
        if (key === null || key === "annotationPanelMode")
          setAnnotationsFloating(
            roamgateLocalStorage.getItem("annotationPanelMode") !== "fixed",
          );
        if (key === null || key === "assistantPanelMode")
          setAssistantFloating(
            roamgateLocalStorage.getItem("assistantPanelMode") !== "fixed",
          );
        if (
          key === null ||
          key === MOBILE_TERMINAL_SHORTCUTS_STORAGE_KEY ||
          key === LEGACY_MOBILE_TERMINAL_SHORTCUTS_STORAGE_KEY
        )
          setMobileTerminalShortcuts(loadMobileTerminalShortcuts());
        if (key === null || key === MOBILE_TERMINAL_SIDE_SHORTCUTS_STORAGE_KEY)
          setMobileTerminalSideShortcuts(loadMobileTerminalSideShortcuts());
        if (key === null || key === TERMINAL_THEME_SELECTION_STORAGE_KEY)
          setTerminalThemeSelection(loadTerminalThemeSelection());
        if (key === null || key === CUSTOM_TERMINAL_THEMES_STORAGE_KEY)
          setCustomTerminalThemes(loadCustomTerminalThemes());
      }),
    [applyZenMode],
  );
  useEffect(
    () =>
      subscribeLocalStorage((key) => {
        const current = inspectorStateRef.current;
        if (
          !current ||
          (key !== null && key !== preferencesStorageKey(current.scope))
        )
          return;
        const preferences = readInspectorPreferences(
          roamgateLocalStorage,
          current.scope,
        );
        const dock = preferences.dock;
        const preferredSize =
          dock === "right" ? preferences.rightSize : preferences.bottomSize;
        const stage = inspectorStageRef.current;
        const size =
          stage &&
          ((dock === "right" && stage.clientWidth >= INSPECTOR_DOCK_WIDTH) ||
            (dock === "bottom" && stage.clientHeight > 0))
            ? Math.min(
                preferredSize,
                inspectorMaximumSize(
                  dock,
                  stage.clientWidth,
                  stage.clientHeight,
                  annotationsDocked,
                ),
              )
            : preferredSize;
        if (
          current.dock === dock &&
          current.size === size &&
          current.expanded === preferences.expanded
        )
          return;
        // Layout is shared; opening, view, file and focus stay in this tab.
        const next = {
          ...current,
          dock,
          size,
          expanded: preferences.expanded,
        };
        if (inspectorFocusRequestRef.current?.state === current)
          inspectorFocusRequestRef.current.state = next;
        commitInspectorState(next);
      }),
    [annotationsDocked, commitInspectorState],
  );
  const notice = s.notice;
  useEffect(() => {
    if (!notice) return;
    const dismissDelay = noticeAutoDismissDelay(notice);
    if (dismissDelay === null) return;
    const noticeId = notice.id;
    const timer = window.setTimeout(() => {
      if (store.get().notice?.id === noticeId) store.clearNotice();
    }, dismissDelay);
    return () => window.clearTimeout(timer);
  }, [notice]);
  useEffect(() => {
    // Hiding/showing the sidebar snaps `.body`'s grid columns instantly (no
    // CSS transition), which grows or shrinks every terminal in the tab by
    // exactly the sidebar's width in one frame. The ResizeObserver that
    // normally drives this still fires, but its resize RPC is debounced for
    // window-drag bursts, so the newly revealed columns sit blank (the
    // terminal's own background) until that debounce elapses and the server
    // streams a redrawn frame — a black bar the width of the sidebar. Route
    // this discrete toggle through the same immediate-resize signal used for
    // mobile/desktop layout switches instead.
    window.dispatchEvent(new Event(LAYOUT_CHANGE_EVENT));
  }, [sidebarHidden]);
  // The review opens beside the workspace list when it is shown, not over it.
  useEffect(() => {
    const normalizedWidth = normalizeSidebarWidth(sidebarWidth);
    if (normalizedWidth !== sidebarWidth) {
      setSidebarWidth(normalizedWidth);
      return;
    }
    roamgateLocalStorage.setItem("sidebarWidth", String(normalizedWidth));
  }, [sidebarWidth]);

  const setInspectorView = (view: InspectorView) => {
    const current = inspectorStateRef.current;
    if (!current) return;
    if (view === "history" && !paneHasAgentHistory(inspectorHistoryPane)) {
      return;
    }
    // Changes keeps its own size.
    let expanded = current.expanded;
    if ((view === "changes") !== (current.view === "changes")) {
      const owner = resourceOwnerKey(current.scope);
      const [leaving, entering] =
        view === "changes"
          ? [otherExpandedRef, changesExpandedRef]
          : [changesExpandedRef, otherExpandedRef];
      leaving.current.set(owner, current.expanded);
      expanded = entering.current.get(owner) ?? current.expanded;
    }
    const next = {
      ...current,
      open: true,
      view,
      expanded,
      originPaneId:
        view === "history"
          ? inspectorHistoryPane?.pane_id
          : current.originPaneId,
    };
    commitInspectorState(next);
    writeInspectorPreferences(roamgateLocalStorage, next);
    if (mobile) setMobileView(view);
  };
  const setInspectorDock = (dock: InspectorDock) => {
    const current = inspectorStateRef.current;
    if (!current || current.dock === dock) return;
    const preferences = readInspectorPreferences(
      roamgateLocalStorage,
      current.scope,
    );
    const next = {
      ...current,
      dock,
      size: dock === "right" ? preferences.rightSize : preferences.bottomSize,
      expanded: false,
    };
    commitInspectorState(next);
    writeInspectorPreferences(roamgateLocalStorage, next);
  };
  const clearInspectorDetail = () => {
    const current = inspectorStateRef.current;
    if (current?.view !== "files") {
      setActiveDiff(emptyActiveDiffSelection());
    }
  };
  const resizeInspectorWithKeyboard = (e: React.KeyboardEvent) => {
    const current = inspectorStateRef.current;
    const stage = inspectorStageRef.current;
    if (!current || !stage || current.expanded) return;
    const increase =
      current.dock === "right" ? e.key === "ArrowLeft" : e.key === "ArrowUp";
    const decrease =
      current.dock === "right" ? e.key === "ArrowRight" : e.key === "ArrowDown";
    if (!increase && !decrease) return;
    e.preventDefault();
    const bounds = stage.getBoundingClientRect();
    const minimum =
      (current.dock === "right" ? INSPECTOR_MIN_RIGHT : INSPECTOR_MIN_BOTTOM) /
      (annotationsDocked ? 2 : 1);
    const maximum = inspectorMaximumSize(
      current.dock,
      bounds.width,
      bounds.height,
      annotationsDocked,
    );
    const next = {
      ...current,
      size: Math.min(
        maximum,
        Math.max(
          minimum,
          Math.min(current.size, maximum) + (increase ? 24 : -24),
        ),
      ),
    };
    commitInspectorState(next);
    writeInspectorPreferences(roamgateLocalStorage, next);
  };
  const startInspectorResize = (e: React.PointerEvent) => {
    const current = inspectorStateRef.current;
    const stage = inspectorStageRef.current;
    if (!current || !stage || current.expanded) return;
    e.preventDefault();
    e.stopPropagation();
    const startX = e.clientX;
    const startY = e.clientY;
    const dock = current.dock;
    const bounds = stage.getBoundingClientRect();
    const maxSize = inspectorMaximumSize(
      dock,
      bounds.width,
      bounds.height,
      annotationsDocked,
    );
    const startSize = Math.min(current.size, maxSize);
    let finalSize = startSize;
    const onMove = (event: PointerEvent) => {
      finalSize = Math.min(
        maxSize,
        Math.max(
          (dock === "right" ? INSPECTOR_MIN_RIGHT : INSPECTOR_MIN_BOTTOM) /
            (annotationsDocked ? 2 : 1),
          startSize +
            (dock === "right"
              ? startX - event.clientX
              : startY - event.clientY),
        ),
      );
      if (inspectorResizeFrameRef.current !== null) return;
      inspectorResizeFrameRef.current = requestAnimationFrame(() => {
        inspectorResizeFrameRef.current = null;
        updateInspectorState((value) =>
          value ? { ...value, size: finalSize } : value,
        );
      });
    };
    const finish = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", finish);
      if (inspectorResizeFrameRef.current !== null) {
        cancelAnimationFrame(inspectorResizeFrameRef.current);
        inspectorResizeFrameRef.current = null;
      }
      const latest = inspectorStateRef.current;
      if (!latest) return;
      const next = { ...latest, size: finalSize };
      commitInspectorState(next);
      writeInspectorPreferences(roamgateLocalStorage, next);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", finish);
  };

  const startResize = (e: React.PointerEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW =
      e.currentTarget.previousElementSibling?.clientWidth || sidebarWidth;
    const onMove = (ev: PointerEvent) => {
      const w = Math.min(
        MAX_SIDEBAR,
        Math.max(MIN_SIDEBAR, startW + (ev.clientX - startX)),
      );
      setSidebarWidth(w);
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };
  const showWorkspaceView = (view: InspectorView | "session") => {
    if (
      view === "session" ||
      (inspectorState?.open && inspectorState.view === view)
    ) {
      // Keep the current tab, even if the user changed it while docked.
      stepInspectorAside();
      activateTerminalSurface();
      return;
    }
    if (view === "history") {
      setAgentHistoryInspectorOpen(true);
    } else if (
      inspectorState?.open &&
      inspectorWorkspace?.workspace_id === focusedWorkspaceId
    ) {
      // Preserve the inspector's file selection and each view's expansion.
      setInspectorView(view);
      const next = inspectorStateRef.current;
      if (next) {
        inspectorReturnFocusRef.current =
          document.activeElement instanceof HTMLElement
            ? document.activeElement
            : null;
        inspectorFocusRequestRef.current = {
          state: next,
          source: document.activeElement,
        };
        requestAnimationFrame(finishInspectorFocus);
      }
    } else {
      openInspector(view);
    }
  };
  const showMobileChat = () => {
    setMobileMoreOpen(false);
    setMobileTabSheetOpen(false);
    // The Chat button switches the agent pane between its chat and its
    // terminal, the History drawer giving way to the pane's own chat.
    if (activePane && activePaneHasAgent && !historyInspectorVisible) {
      // A Claude pane's chat is its conversation mode: on a terminal-mode
      // one, Chat offers the switch; on its chat, it shows it.
      if (activeModeBound) {
        if (!activePaneChat) offerActiveModeSwitch("conversation");
      } else
        setPaneView(
          s.activeConnectionId,
          activePane.pane_id,
          activePaneChat && mobileView === "session" ? "terminal" : "chat",
        );
      activateTerminalSurface();
    } else setAgentHistoryInspectorOpen(true);
  };
  const mobileChatShown =
    historyInspectorVisible ||
    (activePaneHasAgent && activePaneChat && mobileView === "session");
  const mobileChatButton = (
    <button
      type="button"
      className={`mobile-chat-button ${mobileChatShown ? "active" : ""}`}
      title={
        activePaneHasAgent || historyInspectorOpen
          ? "Read and reply in Chat"
          : "Select an agent pane to use Chat"
      }
      aria-label="Show agent message history"
      aria-pressed={mobileChatShown}
      disabled={!activePaneHasAgent && !historyInspectorOpen}
      onPointerDown={blurActiveInput}
      onClick={showMobileChat}
    >
      <MessagesSquare size={16} aria-hidden="true" />
      <span>Chat</span>
    </button>
  );
  const assistantEntry = (
    <button
      type="button"
      className={
        mobile
          ? `assistant-entry ${assistantVisible ? "active" : ""}`
          : "topbar-button assistant-entry"
      }
      title={shortcutTitle("Ranger", "assistant.toggle")}
      aria-label={
        assistantSnapshot?.running ||
        assistantActionExecuting(assistantSnapshot)
          ? "Ranger is working"
          : "Open Ranger"
      }
      aria-pressed={assistantVisible}
      onPointerDown={mobile ? blurActiveInput : undefined}
      onClick={toggleAssistant}
    >
      <Compass size={mobile ? 16 : 18} aria-hidden="true" />
      <span className={mobile ? "mobile-nav-label" : "ranger-label"}>
        Ranger
      </span>
      {assistantSnapshot?.running ||
      assistantActionExecuting(assistantSnapshot) ? (
        <span className="assistant-entry-running" aria-hidden="true" />
      ) : null}
    </button>
  );
  const zenIsland = <ZenIsland onExit={() => applyZenMode(false)} />;
  const taskInboxEntry = (
    <button
      type="button"
      className={
        mobile ? "task-inbox-trigger" : "topbar-button task-inbox-trigger"
      }
      title="Task inbox"
      aria-label={
        unreadTaskCount ? `Task inbox, ${unreadTaskCount} unread` : "Task inbox"
      }
      aria-haspopup="dialog"
      onPointerDown={mobile ? blurActiveInput : undefined}
      onClick={mobile ? () => setTaskInboxOpen(true) : undefined}
    >
      <Inbox size={mobile ? 16 : 18} aria-hidden="true" />
      {mobile ? <span className="mobile-nav-label">Task inbox</span> : null}
      {unreadTaskCount ? (
        <span className="task-inbox-badge" aria-hidden="true">
          {unreadTaskCount}
        </span>
      ) : null}
    </button>
  );
  const taskInboxPopover = (
    <Suspense fallback={null}>
      <TaskInbox
        open={taskInboxOpen}
        unreadCount={unreadTaskCount}
        onUnreadCountChange={setUnreadTaskCount}
        returnFocusTo={mobile ? mobileMoreButtonRef : undefined}
        onClose={closeTaskInbox}
        onOpenTask={openInboxTask}
      />
    </Suspense>
  );
  const modeSwitch = (
    <WorkspaceModeSwitch mode="herdr" nodeHome={bridge.nodeHomeOrigin} />
  );
  const viewNavigation = focusedWorkspace ? (
    <WorkspaceNavigation
      workspace={focusedWorkspace}
      active={inspectorState?.open ? inspectorState.view : "session"}
      chat={activePaneChat}
      historyAvailable={paneHasAgentHistory(activePane)}
      workCount={workForYou}
      workTitle={workBadgeTitle(workBadge)}
      onSelect={showWorkspaceView}
    />
  ) : null;
  // Preserve terminal surfaces, drafts and scroll positions while settings are open.
  const workspace = (
    <div
      inert={configuration !== null}
      className={`app ${sidebarHidden && !mobile ? "sidebar-hidden" : ""} ${
        zenMode && !mobile ? "zen" : ""
      } ${zenMode && mobile ? "phone-zen" : ""} ${mobile && assistantVisible ? "assistant-view" : ""}`}
      style={{ "--sidebar-width": sidebarWidth + "px" } as React.CSSProperties}
      data-mobile-more={mobile && mobileMoreOpen ? "open" : undefined}
    >
      <header className="topbar">
        <div className="topbar-start">
          {mobile ? (
            <button
              type="button"
              className="topbar-button"
              aria-label="Toggle workspaces"
              title="Toggle workspaces"
              aria-expanded={mobileView === "workspaces"}
              onPointerDown={blurActiveInput}
              onClick={
                mobileView === "workspaces"
                  ? hideWorkspaceSearch
                  : showWorkspaceList
              }
            >
              <PanelLeft size={18} aria-hidden="true" />
            </button>
          ) : (
            <>
              <div className="brand">
                <img
                  className="logo"
                  src="/roamgate-mark-48.png"
                  srcSet="/roamgate-mark-48.png 2x, /roamgate-mark-72.png 3x"
                  width={24}
                  height={24}
                  alt=""
                />
                <span className="brand-title">Roamgate</span>
              </div>
              <button
                type="button"
                className="topbar-button sidebar-toggle"
                title={shortcutTitle("Toggle sidebar", "sidebar.toggle")}
                aria-label={sidebarHidden ? "Show sidebar" : "Hide sidebar"}
                aria-pressed={sidebarHidden}
                onClick={toggleSidebar}
              >
                <PanelLeft size={17} />
              </button>
            </>
          )}
        </div>
        <div className="topbar-context">
          <ConnectionSwitcher />
          {focusedWorkspace ? (
            <button
              type="button"
              className="topbar-button workspace-switch"
              title={
                mobile
                  ? "Workspaces"
                  : shortcutTitle("Find a pane or workspace", "panes.search")
              }
              onClick={
                mobile
                  ? mobileView === "workspaces"
                    ? hideWorkspaceSearch
                    : openWorkspaces
                  : openPaneJumpSearch
              }
              disabled={!mobile && paneJumpOptions.length === 0}
            >
              <span>{workspaceDisplayName(focusedWorkspace)}</span>
              <ChevronDown size={14} aria-hidden="true" />
            </button>
          ) : null}
        </div>
        <CommandCombobox
          key={`${resourceUiKey}:commands`}
          onCreateWorkspace={() =>
            setCreateWorkspaceScope(
              roamgateLocalStorage.getItem(AGENT_LIST_SCOPE_STORAGE_KEY) ===
                "all",
            )
          }
          onOpenFileExplorer={openFileExplorer}
          onOpenFile={openFileExplorerFile}
          onOpenDiffViewer={openDiffViewer}
          onShowShortcuts={mobile ? undefined : openShortcutCheatSheet}
        />
        <div className="topbar-actions">
          <NodeHomeStatus />
          <UsageChip compact={mobile} />
          {needsYouCount ? (
            <button
              type="button"
              className="topbar-button needs-you-button"
              title="The agents that need you: blocked or done since you looked"
              onClick={openNeedsYou}
            >
              <span className="needs-you-mark" aria-hidden="true" />
              {needsYouCount}
              {mobile ? null : ` need${needsYouCount === 1 ? "s" : ""} you`}
            </button>
          ) : null}
          <CompanionChip />
          {!mobile ? (
            <>
              {assistantEntry}
              <Popover open={taskInboxOpen} onOpenChange={setTaskInboxOpen}>
                <PopoverTrigger asChild>{taskInboxEntry}</PopoverTrigger>
                {taskInboxPopover}
              </Popover>
            </>
          ) : null}
          <ConfigMenu
            key={`${resourceUiKey}:config`}
            triggerRef={menuButtonRef}
            onOpenConfiguration={(section) => {
              preferencesTrigger.current = menuButtonRef.current;
              setConfiguration(section);
            }}
            zenMode={zenMode}
            onZenModeChange={applyZenMode}
            onShowShortcuts={openShortcutCheatSheet}
          />
        </div>
      </header>
      {mobile && mobileView === "session" && !zenMode ? viewNavigation : null}
      {/* Zen hides the top bar: the call's chip, and Zen's way out, join
          the strip so the call stays on screen without covering anything. */}
      <CompanionStrip control={zenMode}>
        {zenMode && !mobile ? zenIsland : null}
      </CompanionStrip>

      {zenMode && !mobile && !companionCallOpen ? zenIsland : null}

      <Suspense fallback={null}>
        <FieldDictation />
      </Suspense>

      {mobile && mobileTabSheetOpen ? (
        <Suspense fallback={null}>
          <MobileTabSheet
            open
            onClose={() => setMobileTabSheetOpen(false)}
            onShowSession={activateTerminalSurface}
          />
        </Suspense>
      ) : null}
      {mobile && mobileMoreOpen ? (
        <button
          type="button"
          className="mobile-more-backdrop"
          aria-label="Close more options"
          onClick={() => setMobileMoreOpen(false)}
        />
      ) : null}
      <div
        className="mobile-controls-stack"
        id="mobile-more-options"
        role="region"
        aria-label="More options"
        onClick={(event) => {
          // Choosing a view or tool from the ⋮ menu dismisses it.
          if (
            mobileMoreOpen &&
            (event.target as Element).closest?.("button:not(:disabled)")
          )
            setMobileMoreOpen(false);
        }}
      >
        {mobile && mobileMoreOpen ? (
          <div className="mobile-more-head mobile-popup-head">
            <span>More options</span>
            <CloseButton
              label="Close more options"
              onClick={() => setMobileMoreOpen(false)}
            />
          </div>
        ) : null}
        <nav
          className="mobile-nav mobile-workspace-tools"
          aria-label="Workspace tools"
        >
          <button
            type="button"
            className={mobileView === "workspaces" ? "active" : ""}
            title={shortcutTitle("Workspaces", "workspaces.open")}
            aria-label={
              mobileView === "workspaces"
                ? "Hide workspaces"
                : "Show workspaces"
            }
            aria-pressed={mobileView === "workspaces"}
            onClick={
              mobileView === "workspaces" ? hideWorkspaceSearch : openWorkspaces
            }
          >
            <PanelTop size={16} />
            <span className="mobile-nav-label">Workspaces</span>
          </button>
          {mobile ? taskInboxEntry : null}
          {mobile ? assistantEntry : null}
        </nav>
        <div className="mobile-terminal-controls">
          <nav
            className="mobile-nav mobile-terminal-tools"
            aria-label="Chat, terminal, files, and changes"
          >
            {mobileChatButton}
            <button
              type="button"
              className={
                mobileView === "session" && !mobileChatShown ? "active" : ""
              }
              title="Terminal"
              aria-label="Show terminal session"
              onClick={() => {
                // An agent pane shown as a chat shows its terminal again; a
                // Claude chat is its conversation mode: open in terminal is
                // the user's switch, offered.
                if (activePane && activePaneChat) {
                  if (activeModeBound) offerActiveModeSwitch("terminal");
                  else
                    setPaneView(
                      s.activeConnectionId,
                      activePane.pane_id,
                      "terminal",
                    );
                }
                activateTerminalSurface();
              }}
            >
              <SquareTerminal size={16} />
              <span className="mobile-nav-label">Terminal</span>
            </button>
            <button
              type="button"
              className={mobileView === "files" ? "active" : ""}
              title={shortcutTitle("Files", "files.toggle")}
              aria-label="Show workspace files"
              onClick={() => openFileExplorer()}
            >
              <FolderTree size={16} />
              <span className="mobile-nav-label">Files</span>
            </button>
            <button
              type="button"
              className={mobileView === "changes" ? "active" : ""}
              title={shortcutTitle("Changes", "diff.toggle")}
              aria-label="Show workspace changes"
              onClick={() => openDiffViewer()}
            >
              <FileDiff size={16} />
              <span className="mobile-nav-label">Changes</span>
            </button>
          </nav>
        </div>
        <nav className="mobile-nav" aria-label="Workspace view switcher">
          <button
            type="button"
            className={mobileView === "commits" ? "active" : ""}
            title="Commits"
            aria-label="Show commit history"
            onClick={() => openInspector("commits")}
          >
            <GitGraph size={16} />
            <span className="mobile-nav-label">Commits</span>
          </button>
          <button
            type="button"
            className={mobileView === "annotations" ? "active" : ""}
            title={shortcutTitle("Threads", "annotations.toggle")}
            aria-label="Show the workspace's threads"
            aria-pressed={annotationsOpen}
            onClick={toggleAnnotations}
          >
            <MessageSquareText size={16} />
            <span className="mobile-nav-label">
              Threads
              {annotations.length > 0 ? ` ${annotations.length}` : ""}
            </span>
          </button>
          <button
            type="button"
            title={shortcutTitle("Review this branch", "review.toggle")}
            aria-label="Review this branch"
            onClick={() => {
              setMobileMoreOpen(false);
              void toggleReview();
            }}
          >
            <GitPullRequestArrow size={16} />
            <span className="mobile-nav-label">Review</span>
          </button>
          <button
            type="button"
            className={mobileView === "work" ? "active" : ""}
            title={shortcutTitle("Work", "work.board")}
            aria-label="Open the Work board"
            aria-description={workBadgeTitle(workBadge)}
            onClick={() => {
              setMobileMoreOpen(false);
              openWork();
            }}
          >
            <ClipboardList size={16} />
            <span className="mobile-nav-label">Work</span>
            {workForYou > 0 ? (
              <span className="mobile-nav-badge" aria-hidden="true">
                {workForYou}
              </span>
            ) : null}
          </button>
          <button
            type="button"
            className={mobileView === "reviews" ? "active" : ""}
            title={shortcutTitle("Reviews", "reviews.inbox")}
            aria-label="Open the reviews inbox"
            onClick={() => {
              setMobileMoreOpen(false);
              openMrReviews();
            }}
          >
            <GitPullRequest size={16} />
            <span className="mobile-nav-label">Reviews</span>
          </button>
          <button
            type="button"
            className={mobileView === "activity" ? "active" : ""}
            title={shortcutTitle("Activity", "activity.open")}
            aria-label="Open activity timeline"
            onClick={() => {
              setMobileMoreOpen(false);
              openActivityTimeline();
            }}
          >
            <Activity size={16} />
            <span className="mobile-nav-label">Activity</span>
          </button>
          <button
            type="button"
            title={shortcutTitle("New tab", "tab.create")}
            aria-label="New tab"
            onClick={() => {
              setMobileMoreOpen(false);
              const workspace = store
                .get()
                .workspaces.find((each) => each.focused);
              if (workspace)
                void store.createTab(workspace.workspace_id, {
                  numberedLabel: true,
                });
            }}
          >
            <SquarePlus size={16} />
            <span className="mobile-nav-label">New tab</span>
          </button>
          <button
            type="button"
            className={s.overlayOpen ? "active" : ""}
            title={shortcutTitle("Overlay tab", "overlay.toggle")}
            aria-label={
              s.overlayOpen ? "Hide the overlay tab" : "Show the overlay tab"
            }
            aria-pressed={s.overlayOpen}
            onClick={() => {
              setMobileMoreOpen(false);
              toggleOverlayTab();
            }}
          >
            <PictureInPicture2 size={16} />
            <span className="mobile-nav-label">Overlay tab</span>
          </button>
          <button
            type="button"
            title="Settings"
            aria-label="Settings"
            onClick={() => {
              setMobileMoreOpen(false);
              openConfiguration();
            }}
          >
            <Settings size={16} />
            <span className="mobile-nav-label">Settings</span>
          </button>
          {/* A Claude pane's view is its mode's: this menu's own Chat and
              Terminal are its switch, so it has no entry of its own here. */}
          {activePaneHasAgent && activePane && !activeModeBound ? (
            <button
              type="button"
              className={activePaneChat ? "active" : ""}
              title={shortcutTitle(
                activePaneChat ? "Show the terminal" : "Show as a chat",
                "pane.chat",
              )}
              aria-label={
                activePaneChat
                  ? "Show the agent's terminal"
                  : "Show the agent as a chat"
              }
              aria-pressed={activePaneChat}
              onClick={() => {
                togglePaneView(s.activeConnectionId, activePane.pane_id);
                setMobileMoreOpen(false);
                activateTerminalSurface();
              }}
            >
              {activePaneChat ? (
                <SquareTerminal size={16} />
              ) : (
                <MessagesSquare size={16} />
              )}
              <span className="mobile-nav-label">
                {activePaneChat ? "Terminal in pane" : "Chat in pane"}
              </span>
            </button>
          ) : null}
          {zenMode ? (
            // Zen hides the top bar and its Settings, where Zen is turned on.
            <button
              type="button"
              aria-label="Exit Zen mode"
              onClick={() => {
                setMobileMoreOpen(false);
                applyZenMode(false);
              }}
            >
              <Minimize2 size={16} />
              <span className="mobile-nav-label">Exit Zen mode</span>
            </button>
          ) : null}
        </nav>
      </div>

      {s.updateInfo?.update_available || s.notice || freshnessNotice
        ? createPortal(
            <div className="toast-viewport" aria-live="polite">
              {freshnessNotice ? (
                <Toast
                  className="toast toast-info"
                  role="status"
                  onDismiss={hideFreshnessNotice}
                  notificationKey="frontend-freshness"
                >
                  <ToastMark kind="info" />
                  <div className="toast-content">
                    <strong>A new version of Roamgate is available</strong>
                    <p>
                      This page reloads once it can: it waits for{" "}
                      {freshnessNotice}. Drafts in message boxes are kept.
                    </p>
                    <div className="toast-actions">
                      <button
                        type="button"
                        className="toast-action primary"
                        onClick={() => reloadForNewerBuild()}
                      >
                        Reload now
                      </button>
                    </div>
                  </div>
                  <CloseButton
                    variant="toast"
                    label="Hide the new version notice for now"
                    onClick={hideFreshnessNotice}
                  />
                </Toast>
              ) : null}
              {s.updateInfo?.update_available ? (
                <Toast
                  className={`toast toast-info ${
                    s.updateInstalling ? "toast-loading" : ""
                  }`}
                  role="status"
                  onDismiss={() => store.dismissUpdate()}
                  notificationKey={s.updateInfo.latest_version}
                  dismissDisabled={s.updateInstalling}
                >
                  <ToastMark kind="info" loading={s.updateInstalling} />
                  <div className="toast-content">
                    <strong>
                      Roamgate {s.updateInfo.latest_version} is available
                    </strong>
                    <p>
                      Current {s.updateInfo.current_version}
                      {s.updateInfo.can_auto_update
                        ? " | ready to update and restart"
                        : s.updateInfo.reason
                          ? ` | ${s.updateInfo.reason}`
                          : ""}
                    </p>
                    <div className="toast-actions">
                      {s.updateInfo.can_auto_update ? (
                        <button
                          type="button"
                          className="toast-action primary"
                          onClick={() => store.installUpdate()}
                          disabled={s.updateInstalling}
                        >
                          {s.updateInstalling
                            ? "Updating..."
                            : "Update & restart"}
                        </button>
                      ) : null}
                      <button
                        type="button"
                        className="toast-action"
                        onClick={() => store.dismissUpdate()}
                        disabled={s.updateInstalling}
                      >
                        Dismiss
                      </button>
                    </div>
                  </div>
                  <CloseButton
                    variant="toast"
                    label="Dismiss update notification"
                    onClick={() => store.dismissUpdate()}
                    disabled={s.updateInstalling}
                  />
                </Toast>
              ) : null}
              {s.notice ? (
                <Toast
                  className={`toast toast-${s.notice.kind} ${
                    s.notice.loading ? "toast-loading" : ""
                  }`}
                  role={s.notice.kind === "error" ? "alert" : "status"}
                  notificationKey={s.notice.id}
                  onDismiss={() => {
                    // Swipes dismiss after their exit animation; keep any
                    // newer notice that replaced this one meanwhile.
                    if (store.get().notice?.id === s.notice?.id)
                      store.clearNotice();
                  }}
                >
                  <ToastMark kind={s.notice.kind} loading={s.notice.loading} />
                  <div className="toast-content">
                    <strong>{s.notice.message}</strong>
                    <NoticeDetail notice={s.notice} />
                    {s.notice.actionLabel &&
                    (s.notice.actionPaneId ||
                      s.notice.actionWorkspaceId ||
                      s.notice.actionClipboardText !== undefined) ? (
                      <div className="toast-actions">
                        <button
                          type="button"
                          className="toast-action primary"
                          onClick={() => handleNoticeAction(s.notice!)}
                        >
                          {s.notice.actionLabel}
                        </button>
                      </div>
                    ) : null}
                  </div>
                  <CloseButton
                    variant="toast"
                    label="Dismiss notification"
                    onClick={() => store.clearNotice()}
                  />
                </Toast>
              ) : null}
            </div>,
            document.body,
          )
        : null}

      <div className={`body mobile-view-${mobileView}`}>
        <div className="sidebar">
          {!mobile ? modeSwitch : null}
          {!mobile ? viewNavigation : null}
          <div className="sidebar-content">
            {mobile ? modeSwitch : null}
            {mobile ? (
              <div className="workspace-search">
                <WorkspaceSearchField
                  value={workspaceSearch}
                  onChange={setWorkspaceSearch}
                />
                <button
                  type="button"
                  className={`workspace-tree-toggle${workspaceTreeShown ? " is-active" : ""}`}
                  aria-pressed={workspaceTreeShown}
                  aria-label={
                    workspaceTreeShown
                      ? "Show recent workspaces"
                      : "Show all workspaces"
                  }
                  onClick={() => {
                    setWorkspaceSearch("");
                    saveWorkspaceSheetAll(!workspaceTreeShown);
                    setWorkspaceTreeShown(!workspaceTreeShown);
                  }}
                >
                  {workspaceTreeShown ? (
                    <History size={18} aria-hidden="true" />
                  ) : (
                    <ListTree size={18} aria-hidden="true" />
                  )}
                  <span>{workspaceTreeShown ? "Recent" : "All"}</span>
                </button>
              </div>
            ) : null}
            {workspaceSearchResults || workspaceRecentEntries ? (
              <div
                className="pane-jump-list workspace-search-results"
                role="list"
                aria-label={
                  workspaceSearchResults
                    ? "Matching workspaces"
                    : "Recent workspaces"
                }
              >
                {workspaceSearchResults?.length === 0 ? (
                  <p className="pane-jump-empty" role="status">
                    {workspaceSearchSessions.loading
                      ? "Searching every connection..."
                      : "No workspace matches."}
                  </p>
                ) : null}
                {(workspaceSearchResults ?? workspaceRecentEntries ?? []).map(
                  (entry) => (
                    <button
                      key={entry.key}
                      type="button"
                      role="listitem"
                      className={`pane-jump-item${entry.current ? " is-current" : ""}`}
                      onClick={() => {
                        setWorkspaceSearch("");
                        const isFocusedWorkspace =
                          entry.workspaceId ===
                            focusedWorkspace?.workspace_id &&
                          (entry.connectionId ??
                            entry.source?.connectionId ??
                            s.activeConnectionId) === s.activeConnectionId;
                        if (entry.current || isFocusedWorkspace)
                          leaveWorkspaces();
                        else jumpToPaneEntry(entry);
                      }}
                    >
                      {entry.agent ? (
                        <span className="pane-jump-agent-identity">
                          <AgentIcon agent={entry.agent} compact />
                          <PaneJumpStatusDot
                            entry={entry}
                            background={workspaceBackgroundOf(entry)}
                          />
                        </span>
                      ) : null}
                      <span className="pane-jump-text">
                        <span className="pane-jump-title-line">
                          <strong>
                            <SearchHighlight
                              text={entry.title}
                              positions={paneSearchHighlights(entry).title}
                            />
                          </strong>
                          <ConnectionBadge
                            label={otherConnectionLabel(
                              entry,
                              s.activeConnectionId,
                              s.connections,
                            )}
                          />
                          {entry.current ? (
                            <span className="pane-jump-current-badge">
                              Current
                            </span>
                          ) : null}
                          {entry.agentStatus ? (
                            <PaneJumpStatusLabel
                              entry={{
                                ...entry,
                                agentStatus: entry.agentStatus,
                              }}
                              background={workspaceBackgroundOf(entry)}
                            />
                          ) : null}
                        </span>
                        <span className="pane-jump-subtitle">
                          <span className="pane-jump-tab">
                            <SearchHighlight
                              text={entry.tabLabel}
                              positions={paneSearchHighlights(entry).tabLabel}
                            />
                          </span>
                          {entry.cwd ? (
                            <span className="pane-jump-cwd">
                              {" | "}
                              <SearchHighlight
                                text={entry.cwd}
                                positions={paneSearchHighlights(entry).cwd}
                              />
                            </span>
                          ) : null}
                        </span>
                        {entry.waitsOn ? (
                          <span className="pane-jump-waits">
                            {entry.waitsOn}
                          </span>
                        ) : null}
                      </span>
                    </button>
                  ),
                )}
              </div>
            ) : (
              <WorkspaceTree
                onCreateWorkspace={setCreateWorkspaceScope}
                agentsFirst={
                  (mobile
                    ? layoutPreferences.mobileSidebarOrder
                    : layoutPreferences.desktopSidebarOrder) === "agents-first"
                }
                // One tree for every connection: it follows the active one
                // instead of being rebuilt, and refetched, at each switch.
                key="workspaces"
                onSelect={(workspace) =>
                  keepInspectorForWorkspace(workspace.workspace_id)
                }
                onBrowseFiles={(workspace) =>
                  openFileExplorer(workspace.workspace_id)
                }
                onReviewChanges={(workspace) =>
                  openDiffViewer(workspace.workspace_id)
                }
                onSelectAgent={(pane) =>
                  keepInspectorForWorkspace(pane.workspace_id, pane)
                }
                onBrowseFilesForAgent={browseFilesForPane}
                onReviewChangesForAgent={reviewChangesForPane}
                onViewAgentHistory={(pane) =>
                  setAgentHistoryInspectorOpen(true, pane)
                }
              />
            )}
          </div>
          {!mobile ? (
            <nav className="sidebar-footer" aria-label="Application">
              {!focusedWorkspace && (
                <button
                  type="button"
                  onClick={() => openActivityTimeline()}
                  title={shortcutTitle("Activity", "activity.open")}
                >
                  <Activity size={16} /> Activity
                </button>
              )}
              <button
                type="button"
                title={shortcutTitle("Enter Zen mode", "zen.toggle")}
                aria-label="Enter Zen mode"
                onClick={toggleZenMode}
              >
                <Focus size={16} />
              </button>
              <button
                type="button"
                title={shortcutTitle("Keyboard shortcuts", "shortcuts.show")}
                aria-label="Keyboard shortcuts"
                onClick={openShortcutCheatSheet}
              >
                <Keyboard size={17} />
              </button>
              <button
                type="button"
                title="Preferences"
                aria-label="Preferences"
                onClick={(event) => {
                  preferencesTrigger.current = event.currentTarget;
                  setConfiguration("Appearance");
                }}
              >
                <Settings size={16} />
              </button>
            </nav>
          ) : null}
        </div>
        <div
          className="resizer"
          onPointerDown={startResize}
          title="Drag to resize sidebar"
        />
        <main className="main">
          <TabBar
            key={`${resourceUiKey}:tabs`}
            mobile={mobile}
            inspectorOpen={inspectorState?.open === true}
            annotationsOpen={annotationsOpen}
            annotationCount={annotations.length}
            onToggleInspector={toggleWorkspaceInspector}
            onToggleAnnotations={toggleAnnotations}
            onToggleReview={() => void toggleReview()}
          />
          <div
            className={`workspace-surfaces ${annotationsDocked ? "has-annotations" : ""} ${assistantDocked ? "has-assistant" : ""}`}
          >
            <div
              ref={inspectorStageRef}
              className={`workspace-stage ${
                inspectorState?.open
                  ? `has-inspector inspector-dock-${inspectorState.dock}`
                  : ""
              } ${inspectorState?.open && inspectorState.expanded ? "is-inspector-expanded" : ""}`}
            >
              {!focusedWorkspace && standaloneActivity ? (
                <ActivityPanel
                  visible={!mobile || mobileView === "session"}
                  standalone
                  request={standaloneActivity}
                  onClose={() => setStandaloneActivity(null)}
                />
              ) : (
                <div className="workspace-terminal-surface">
                  <TerminalPaneLayout
                    mobileInputTarget={
                      historyInputPending ||
                      assistantVisible ||
                      (mobile && s.overlayOpen)
                        ? null
                        : mobileInputTarget
                    }
                    onActivateTerminalSurface={activateTerminalSurface}
                    visible={!mobile || mobileView === "session"}
                    terminalTheme={terminalTheme}
                    terminalFontFamily={terminalFontFamily}
                    terminalFontScale={terminalFontScale}
                    mobileShortcuts={mobileTerminalShortcuts}
                    mobileSideShortcuts={mobileTerminalSideShortcuts}
                    composerOpen={
                      terminalComposerOpen &&
                      !historyInputPending &&
                      !assistantVisible
                    }
                    onComposerOpenChange={setTerminalComposerOpen}
                    agentHistoryOpen={agentHistoryOpen}
                    onAgentHistoryOpenChange={setAgentHistoryInspectorOpen}
                    onOpenWorkspaceFile={handleTerminalWorkspaceFile}
                    zenMode={zenMode && !mobile}
                    onExitZenMode={() => applyZenMode(false)}
                  />
                </div>
              )}
              {mobile ? (
                <OverlayTabHost
                  sheet
                  mobileInputTarget={mobileInputTarget}
                  onHide={hideOverlayTab}
                  onActivateTerminalSurface={activateTerminalSurface}
                  terminalTheme={terminalTheme}
                  terminalFontFamily={terminalFontFamily}
                  terminalFontScale={terminalFontScale}
                  mobileShortcuts={mobileTerminalShortcuts}
                  mobileSideShortcuts={mobileTerminalSideShortcuts}
                  onOpenWorkspaceFile={handleTerminalWorkspaceFile}
                />
              ) : null}
              {inspectorState?.open && !inspectorState.expanded ? (
                <div
                  className="workspace-inspector-resizer"
                  role="separator"
                  aria-label={`Resize ${inspectorState.dock} Inspector`}
                  aria-orientation={
                    inspectorState.dock === "right" ? "vertical" : "horizontal"
                  }
                  tabIndex={0}
                  onKeyDown={resizeInspectorWithKeyboard}
                  onPointerDown={startInspectorResize}
                />
              ) : null}
              {inspectorState ? (
                <div
                  className={`workspace-inspector-slot ${
                    inspectorState.open ? "" : "is-closed"
                  }`}
                  style={
                    inspectorState.expanded
                      ? undefined
                      : inspectorState.dock === "right"
                        ? { width: inspectorState.size }
                        : { height: inspectorState.size }
                  }
                >
                  <Suspense
                    fallback={
                      <TerminalLoadingFallback label="Loading Inspector" />
                    }
                  >
                    <WorkspaceInspectorHost
                      key={`${resourceUiKey}:${resourceOwnerKey(inspectorState.scope)}`}
                      state={inspectorState}
                      onReady={finishInspectorFocus}
                      annotations={[
                        ...readAnnotationDraft(inspectorState.scope),
                        ...inspectorFeedback.map((entry) => entry.annotation),
                      ]}
                      feedbackThreads={inspectorFeedbackThreads}
                      onCreateAnnotation={addAnnotation}
                      onAddReviewImage={addReviewImage}
                      onShowInReview={(path, line) =>
                        void showFileInReview(path, line)
                      }
                      onReviewCommit={(sha) => void reviewCommit(sha)}
                      onReviewGone={unpinChangesReview}
                      onFocusAgentPane={(paneId) => {
                        stepReviewAsideRef.current();
                        void store.focusPane(paneId);
                      }}
                      reviewGoTo={changesGoTo}
                      reviewOpening={changesOpening}
                      onReanchorFileAnnotations={reanchorFileAnnotations}
                      onReanchorDiffAnnotations={reanchorDiffAnnotations}
                      onEditAnnotation={(id) => {
                        if (!connectionClient.isCurrent()) return;
                        setAnnotationDraftScope(inspectorState.scope, true);
                        setFocusedAnnotationId(id);
                        setAnnotationsOpen(true);
                        if (mobile) setMobileView("annotations");
                      }}
                      visible={!mobile || mobileView === inspectorState.view}
                      workspace={inspectorWorkspace}
                      historyPane={inspectorHistoryPane}
                      fileSelection={activeFilePreview}
                      onSelectFileTab={(path) => {
                        if (inspectorWorkspace)
                          loadInspectorFilePreview(
                            inspectorWorkspace.workspace_id,
                            inspectorFileEntry(path),
                          );
                      }}
                      previewRequestRef={fileQuickOpenRequestRef}
                      diffSelection={activeDiff}
                      connectionClient={connectionClient}
                      onFileSelectionChange={(selection) =>
                        handleFilePreviewChange(
                          resourceStateKey(inspectorState.scope),
                          selection,
                        )
                      }
                      onDiffSelectionChange={(selection) =>
                        handleDiffSelectionChange(
                          resourceStateKey(inspectorState.scope),
                          selection,
                        )
                      }
                      onRefreshFile={() => {
                        if (inspectorWorkspace && activeFilePreview.entry)
                          loadInspectorFilePreview(
                            inspectorWorkspace.workspace_id,
                            activeFilePreview.entry,
                            activeFilePreview.fragment,
                          );
                      }}
                      onOpenDiffFile={openDiffFileInExplorer}
                      onOpenDocument={(path, fragment) => {
                        if (inspectorWorkspace)
                          openFileExplorerFile(
                            inspectorWorkspace.workspace_id,
                            inspectorFileEntry(path),
                            undefined,
                            fragment,
                          );
                      }}
                      onViewChange={setInspectorView}
                      onDockChange={setInspectorDock}
                      onExpandedChange={setInspectorExpanded}
                      onClose={closeInspector}
                      onCloseReview={(how) => {
                        // `:q` closes the inspector when no review toggle
                        // showed Changes; Esc then leaves it as it is.
                        const toggled = reviewToggleReturnRef.current;
                        const current = inspectorStateRef.current;
                        if (
                          toggled &&
                          current &&
                          toggled.owner === resourceOwnerKey(current.scope)
                        )
                          toggleReviewInChangesRef.current({ close: true });
                        else if (how === "command") closeInspector();
                      }}
                      onShowReviews={openLocalReviews}
                      onBack={clearInspectorDetail}
                      workForYou={workForYou}
                      workForYouAll={workBadge.all}
                      onStepAside={stepInspectorAside}
                    />
                  </Suspense>
                </div>
              ) : null}
            </div>
            <AnnotationPanel
              key={annotationStorageKey}
              open={annotationsOpen && !!annotationScope}
              annotations={annotations}
              floating={annotationsFloating && !mobile && !!annotationScope}
              onToggleFloating={mobile ? undefined : toggleAnnotationsFloating}
              agentPanes={annotationAgentPanes}
              preferredPaneId={annotationPreferredPaneId}
              busy={annotationDeliveryBusy}
              onAddImage={addReviewImage}
              focusedAnnotationId={focusedAnnotationId}
              onClose={closeAnnotations}
              onUpdateComment={(id, comment) => {
                if (heldComments.has(id)) heldComments.edit(id, comment);
                else
                  commitAnnotations((current) =>
                    current.map((annotation) =>
                      annotation.id === id
                        ? { ...annotation, comment }
                        : annotation,
                    ),
                  );
              }}
              onDelete={(id) => {
                if (heldComments.has(id)) heldComments.remove(id);
                else
                  commitAnnotations((current) =>
                    current.filter((annotation) => annotation.id !== id),
                  );
                if (focusedAnnotationId === id) setFocusedAnnotationId(null);
              }}
              onMove={(id, delta) => {
                if (heldComments.has(id)) heldComments.move(id, delta);
                else
                  commitAnnotations((current) =>
                    moveReviewAnnotation(current, id, delta),
                  );
              }}
              onGoToAgent={
                deliveredPaneId &&
                annotationAgentPanes.some(
                  (pane) => pane.pane_id === deliveredPaneId,
                )
                  ? goToDeliveredAgent
                  : undefined
              }
              conversations={
                annotationWorkspace && s.activeConnectionId ? (
                  <FileLinksContext.Provider value={conversationFileLinks}>
                    <WorkspaceConversations
                      connectionId={s.activeConnectionId}
                      workspaceId={annotationWorkspace.workspace_id}
                      onGo={goToWorkspaceThread}
                      onClose={closeAnnotations}
                    />
                  </FileLinksContext.Provider>
                ) : null
              }
              onGo={(id) => {
                for (const snapshot of annotationReviews.values()) {
                  const thread = snapshot.threads.find(
                    (each) => each.id === id,
                  );
                  if (thread) {
                    goToWorkspaceThread(thread, snapshot);
                    return;
                  }
                }
                // A note the server has not taken yet: a terminal's pane.
                const note = localAnnotations.find((each) => each.id === id);
                if (note?.source === "terminal")
                  void store.focusPane(note.paneId);
              }}
              onClear={clearAnnotations}
              onCopy={() => void copyFeedback()}
              onSend={(paneId, submit) => void sendFeedback(paneId, submit)}
            />
            {assistantMounted ? (
              <Suspense
                fallback={
                  assistantVisible ? (
                    <aside
                      className={`assistant-panel ${assistantFloating && !mobile ? "is-floating" : ""} ${mobile ? "is-mobile" : ""}`}
                      aria-label="Ranger"
                    >
                      <div className="assistant-panel-empty">
                        Loading Ranger...
                      </div>
                    </aside>
                  ) : null
                }
              >
                <AssistantPanel
                  open={assistantVisible}
                  preferencesOpen={configuration !== null}
                  onOpenSettings={(section, trigger) => {
                    preferencesTrigger.current = trigger;
                    setConfiguration(section);
                  }}
                  floating={assistantFloating && !mobile}
                  mobile={mobile}
                  mobileInputTarget={mobileInputTarget}
                  requestedTask={assistantTaskTarget}
                  onRequestedTaskHandled={consumeAssistantTaskTarget}
                  onClose={closeAssistant}
                  onToggleFloating={toggleAssistantFloating}
                  onOpenSource={(source) => void openAssistantSource(source)}
                />
              </Suspense>
            ) : null}
          </div>
        </main>
      </div>
      {mobile ? (
        <MobileBottomBar
          inputRef={setMobileInputTarget}
          chatButton={
            activePaneHasAgent || historyInspectorOpen ? mobileChatButton : null
          }
          tabCount={focusedWorkspaceTabCount}
          paneCount={
            focusedWorkspace
              ? s.panes.filter(
                  (pane) => pane.workspace_id === focusedWorkspace.workspace_id,
                ).length
              : 0
          }
          attention={focusedWorkspaceAttention}
          tabsOpen={mobileTabSheetOpen}
          moreOpen={mobileMoreOpen}
          moreButtonRef={mobileMoreButtonRef}
          onTabsOpenChange={setMobileTabSheetOpen}
          onMoreOpenChange={setMobileMoreOpen}
          hidden={mobileBottomBarHidden(mobileView, inspectorState)}
          workspaces={{
            open: mobileView === "workspaces",
            onToggle:
              mobileView === "workspaces"
                ? hideWorkspaceSearch
                : openWorkspaces,
          }}
        />
      ) : null}
      {mobile ? (
        <Popover open={taskInboxOpen} onOpenChange={setTaskInboxOpen}>
          <PopoverAnchor virtualRef={mobileMoreButtonRef} />
          {taskInboxPopover}
        </Popover>
      ) : null}
      <CreateWorkspaceDialog
        open={createWorkspaceScope !== null}
        allServers={createWorkspaceScope === true}
        onClose={() => setCreateWorkspaceScope(null)}
      />
      <ModeSwitchDialog />
      {/* Before the tooltip layer, which shares the modal z-index. */}
      {shortcutCheatSheetOpen && !mobile ? (
        <Suspense fallback={null}>
          <ShortcutCheatSheet onClose={closeShortcutCheatSheet} />
        </Suspense>
      ) : null}
      {viewportDebugEnabled ? (
        <Suspense fallback={null}>
          <ViewportDebugOverlay />
        </Suspense>
      ) : null}
      {mobile ? null : (
        <OverlayTabHost
          sheet={false}
          mobileInputTarget={mobileInputTarget}
          onHide={hideOverlayTab}
          onActivateTerminalSurface={activateTerminalSurface}
          terminalTheme={terminalTheme}
          terminalFontFamily={terminalFontFamily}
          terminalFontScale={terminalFontScale}
          mobileShortcuts={mobileTerminalShortcuts}
          mobileSideShortcuts={mobileTerminalSideShortcuts}
          onOpenWorkspaceFile={handleTerminalWorkspaceFile}
        />
      )}
      <PopupOverlay
        terminalTheme={terminalTheme}
        terminalFontFamily={terminalFontFamily}
        terminalFontScale={terminalFontScale}
      />
      {paneJumpOpen ? (
        <PaneJumpOverlay
          entries={paneJumpOptions}
          scope={paneJumpListScope}
          work={paneJumpWork}
          selectedIndex={paneJumpIndex}
          search={paneJumpSearch}
          onSearchChange={changePaneJumpSearch}
          onSelectIndex={pickPaneJumpIndex}
          onCommit={commitPaneJump}
          onClose={closePaneJump}
        />
      ) : null}
    </div>
  );

  return (
    <>
      {workspace}
      {configuration ? (
        <Suspense
          fallback={
            <main className="configuration-page configuration-loading">
              <p role="status">Loading preferences...</p>
              <button type="button" onClick={closeConfiguration}>
                Back to workspace
              </button>
            </main>
          }
        >
          <ConfigurationPage
            initialSection={configuration}
            onClose={closeConfiguration}
            theme={theme}
            accentColor={accentColor}
            mobileTerminalShortcuts={mobileTerminalShortcuts}
            mobileTerminalSideShortcuts={mobileTerminalSideShortcuts}
            terminalThemeSelection={terminalThemeSelection}
            customTerminalThemes={customTerminalThemes}
            onThemeChange={setTheme}
            blackBackground={blackBackground}
            onBlackBackgroundChange={setBlackBackground}
            onAccentColorChange={setAccentColor}
            uiScale={uiScale}
            onUiScaleChange={setUiScale}
            terminalFontScale={terminalFontScale}
            onTerminalFontScaleChange={setTerminalFontScale}
            terminalFontName={terminalFontName}
            onTerminalFontNameChange={(name) =>
              setTerminalFontName(normalizeTerminalFontFamily(name))
            }
            onMobileTerminalShortcutsChange={setMobileTerminalShortcuts}
            onMobileTerminalSideShortcutsChange={setMobileTerminalSideShortcuts}
            onTerminalThemeSelectionChange={setTerminalThemeSelection}
            onCustomTerminalThemesChange={setCustomTerminalThemes}
          />
        </Suspense>
      ) : null}
      <GlobalTooltip />
    </>
  );
}

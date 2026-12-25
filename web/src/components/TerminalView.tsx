import { useRenderTrace } from "../renderTrace";
import { createPortal } from "react-dom";
import {
  createReviewAnnotation,
  MAX_QUOTE_LENGTH,
  terminalAnnotationTitle,
  type TerminalReviewAnnotation,
} from "../annotations";
import {
  WORKSPACE_ANNOTATION_REQUEST_EVENT,
  type WorkspaceAnnotationRequest,
} from "../workspaceResource";
import {
  AnnotationComposerPopover,
  type AnnotationComposerDraft,
} from "./AnnotationComposerPopover";
import { isMobileLayout, LAYOUT_CHANGE_EVENT } from "../layoutPreferences";
import { terminalFontOptions } from "../appearance";
import { detectShortcutPlatform } from "../shortcutBindings";
import { PaneDragHandle, PaneMoveMenu } from "./PaneMoveMenu";
import { useSystemBack } from "../systemBack";
import {
  getShortcutSnapshot,
  shortcutMatches,
  shortcutTitle,
  terminalLinkModifierMatches,
} from "../shortcutPreferences";
import {
  ClipboardAddon,
  type ClipboardSelectionType,
} from "@xterm/addon-clipboard";
import { FitAddon } from "@xterm/addon-fit";
import { UnicodeGraphemesAddon } from "@xterm/addon-unicode-graphemes";
import type { IBufferRange, ITheme } from "@xterm/xterm";
import { Terminal } from "@xterm/xterm";
import { installTerminalCompositionRepair } from "../terminalComposition";
import {
  Columns2,
  Folder,
  Keyboard,
  Maximize2,
  MessagesSquare,
  Minimize2,
  Rows2,
  SquareTerminal,
  X,
} from "lucide-react";
import {
  type CSSProperties,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import "@xterm/xterm/css/xterm.css";
import { bridge, type ConnectionClient } from "../api";
import { mobileTerminalShortcutExecution } from "../mobileTerminalShortcutAction";
import {
  defaultMobileTerminalShortcutRows,
  defaultMobileTerminalSideShortcuts,
  type MobileTerminalShortcut,
  type MobileTerminalShortcutRows,
  type MobileTerminalSideShortcuts,
  mobileTerminalShortcutOption,
} from "../mobileTerminalShortcuts";
import {
  activePaneIdForSnapshot,
  focusedPaneIdForSnapshot,
  paneCanClose,
  paneInSnapshot,
} from "../paneJump";
import { otherWriterPlaceIn } from "../otherWriter";
import { scopedPaneState, usePaneScope } from "../paneScope";
import { HerdrSetupCard } from "./HerdrSetupCard";
import {
  shallowEqual,
  store,
  terminalNavigationLoading,
  useStoreSelector,
} from "../store";
import {
  copyTextFromUserGesture,
  createTerminalClipboardProvider,
  decodeTerminalClipboard,
} from "../terminalClipboard";
import {
  beginTerminalComposerUpload,
  finishTerminalComposerUpload,
  retainTerminalComposerUploadPaths,
  terminalComposerSubmissionPending,
  terminalComposerDraftKeyIsActive,
  insertIntoTerminalComposerDraft,
  terminalComposerCloseWarning,
  terminalComposerDraftKey,
  terminalComposerDraftPaneIds,
} from "../terminalComposer";
import { sendTerminalComposerText } from "../terminalComposerSend";
import {
  registerTerminalConnectionDisposer,
  type TerminalConnectionIdentity,
  terminalConnectionKey,
  terminalPushMatches,
} from "../terminalConnection";
import {
  type ResolvedTerminalFile,
  TerminalFileResolutionCache,
} from "../terminalFileLinks";
import {
  TerminalEndpointPresentation,
  terminalMouseUsesSelection,
} from "../terminalEndpointPresentation";
import {
  terminalFocusBlockedByOverlay,
  terminalOutputFocusBlockedBySelection,
  terminalPointerShouldBlurInput,
  terminalTouchInputAction,
  watchTerminalOverlayPointer,
} from "../terminalFocus";
import {
  uploadedImageMarkdown,
  uploadTerminalFile,
  uploadTerminalImage,
} from "../terminalImageUpload";
import {
  filesFromTerminalDrop,
  isNativeFileDrag,
  terminalUploadedPathsText,
} from "../terminalFileDrop";
import {
  isTerminalImeCommittedInputType,
  TerminalImeCommitGuard,
  TerminalImeFallbackTracker,
  TerminalImeKeyEventTracker,
  TerminalImeTextareaFallbackTracker,
  terminalImeEventTime,
  terminalImeFallbackText,
  terminalImeTextareaDelta,
} from "../terminalIme";
import {
  terminalDisambiguatedKeySequence,
  terminalShortcutSequence,
} from "../terminalKeys";
import { TerminalHistorySelection } from "../terminalHistorySelection";
import {
  TerminalTouchSelection,
  terminalSelectedText,
} from "../terminalTouchSelection";
import {
  registerTerminalLinkProvider,
  type TerminalResolvedLink,
  type TerminalTouchLink,
} from "../terminalLinkProvider";
import {
  TerminalFileLinkMenu,
  type TerminalFileLinkMenuState,
} from "./TerminalFileLinkMenu";
import { CreateWorkspaceDialog } from "./CreateWorkspaceDialog";
import { openWorkspaceList } from "../workOpen";
import { directoryPreviewName } from "../filesystemPaths";
import { canForwardPorts, localForwardFor } from "../portForwarding";
import {
  sanitizeTerminalHttpUrl,
  terminalFileUriPath,
  terminalForwardCandidate,
} from "../terminalLinks";
import {
  createTerminalPasteRunner,
  type TerminalPasteTextareaSnapshot,
  terminalPasteInputText,
  terminalPasteRequest,
} from "../terminalPaste";
import {
  isWorkspacePathDrag,
  workspacePathFromDrag,
} from "../workspacePathDrag";
import {
  readTerminalRecoveryReloadAt,
  shouldArmTerminalRecoveryResume,
  shouldReloadTerminalAfterResume,
  writeTerminalRecoveryReloadAt,
} from "../terminalRecovery";
import {
  rememberTerminalRelayViewport,
  TerminalAttachFrameWatchdog,
  TerminalResizeSync,
  terminalAttachWatchdogMs,
  terminalEndpointViewportSize,
  terminalRelayViewportSize,
} from "../terminalResize";
import { TerminalLocalScroll } from "../terminalLocalScroll";
import {
  createWheelScrollBatcher,
  terminalCellAt,
  terminalCellAtPoint,
  terminalPageScroll,
  terminalWheelScroll,
} from "../terminalScroll";
import {
  startWebglRenderer,
  type TerminalRendererHandle,
} from "../terminalRenderer";
import { TerminalSelectionDragGuard } from "../terminalSelectionGuard";
import {
  createEchoProbe,
  latencyDebugEnabled,
  logLatency,
} from "../latencyDebug";
import { applyTerminalTheme } from "../terminalThemes";
import { useTerminalOptionAsMeta } from "../terminalOptionKey";
import {
  agentPromptWarning,
  agentStateKind,
  paneHasAgentHistory,
} from "./agentSession";
import { AgentHistoryDrawer } from "./AgentHistoryDrawer";
import { PaneAgentTasksSheet } from "./AgentTasksSheet";
import { onAgentTasksRequest, requestAgentTasks } from "../agentTasksOpen";
import {
  type AgentActivity,
  type AgentPrompt,
  parseAgentActivity,
  parseAgentPrompt,
} from "../agentPrompt";
import {
  setPaneView,
  togglePaneView,
  usePaneView,
  useStoredPaneView,
} from "../paneView";
import { paneAgentPrompt, useReviewState } from "../review";
import { requestAgentChatHandover, useAgentChat } from "../agentChat";
import {
  foregroundConversation,
  suspendConversation,
} from "../conversationSuspend";
import { SuspendedConversationStrip } from "./SuspendedConversationStrip";
import {
  agentDisplayName,
  isConversationAgent,
} from "../../../shared/agentChat";
import {
  conversationOwns,
  modeView,
  paneShownView,
} from "../agentChatOwnership";
import { useConversationSwitch } from "../conversationSwitch";
import { ProfileChip } from "./ProfileChip";
import { LimitPauseChip, LimitPauseStrip } from "./LimitPauseChip";
import { AgentPermissionCard } from "./AgentPermissionCard";
import { ModelChip } from "./ModelChip";
import { TerminalModeStrip } from "./TerminalModeStrip";
import { takeVoiceHandoff, voiceHandoffPending } from "../voiceRoute";
import { ConfirmDialog, MessageDialog } from "./ModalDialogs";
import { ZenDock } from "./ZenIsland";
import {
  readTerminalComposerShortcutsOpen,
  TerminalComposer,
  type TerminalInputMode,
} from "./TerminalComposer";
import {
  readTerminalInputMode,
  rememberTerminalInputMode,
} from "../terminalInputMode";
import { supportsAgentTasks } from "../workspaceTreeTasks";
import "./TerminalView.css";

function focusTerminalEndpoint(
  client: ConnectionClient,
  terminalId: string | undefined,
) {
  if (
    !terminalId ||
    !client.isCurrent() ||
    !store
      .get()
      .endpointAvailability[terminalId]?.methods.includes("pane.focus")
  )
    return;
  void client
    .call("terminal.focus", { terminal_id: terminalId })
    .catch(() => null);
}

const SYSTEM_CLIPBOARD = "c" as ClipboardSelectionType;

function b64toBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return bytes;
}
function b64toText(b64: string): string | null {
  try {
    return new TextDecoder().decode(b64toBytes(b64));
  } catch {
    return null;
  }
}
function bytesToB64(bytes: Uint8Array): string {
  let s = "";
  for (let i = 0; i < bytes.length; i++) s += String.fromCharCode(bytes[i]);
  return btoa(s);
}

function sendBytes(
  client: ConnectionClient,
  bytes: Uint8Array,
  terminalId: string,
) {
  return client.call("terminal.input", {
    terminal_id: terminalId,
    data: bytesToB64(bytes),
  });
}

const CLIPBOARD_READ_TIMEOUT_MS = 2000;
const TERMINAL_EVICTION_WINDOW_MS = 60_000;
const TERMINAL_EVICTION_MAX_RETRIES = 3;
const TERMINAL_TOUCH_TAP_SLOP_PX = 8;
// A switch that resolves within this window shows no spinner at all, which
// reads as an instant switch instead of a flash of loading chrome. Set well
// above the round trip a local attach actually takes: a spinner that appears
// and leaves again is more distracting than a terminal that stays briefly
// blank, and a switch is still perceived as immediate far past this point.
const TERMINAL_LOADING_SPINNER_DELAY_MS = 500;

/** True only once `pending` has held continuously for `delayMs`. */
function useDelayedFlag(pending: boolean, delayMs: number): boolean {
  const [elapsed, setElapsed] = useState(false);
  useEffect(() => {
    if (!pending) {
      setElapsed(false);
      return;
    }
    const timer = window.setTimeout(() => setElapsed(true), delayMs);
    return () => window.clearTimeout(timer);
  }, [delayMs, pending]);
  return pending && elapsed;
}

function terminalDensity(terminalFontScale: number) {
  const compact = typeof window !== "undefined" && isMobileLayout();
  return terminalFontOptions(compact, terminalFontScale);
}

function isApplePlatform() {
  return detectShortcutPlatform() === "mac";
}

function shouldAvoidVirtualKeyboard() {
  return isMobileLayout() || window.matchMedia("(any-pointer: coarse)").matches;
}

function isEditableElement(target: EventTarget | null) {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  return ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName);
}

function isSafariBrowser() {
  return /^((?!chrome|android).)*safari/i.test(navigator.userAgent);
}

function trimCopiedLinePadding(text: string) {
  return text.replace(/[ \t]+(?=\r?\n|$)/g, "");
}

function withTimeout<T>(
  promise: Promise<T>,
  timeoutMs: number,
  errorMessage: string,
): Promise<T> {
  return new Promise((resolve, reject) => {
    const timer = window.setTimeout(() => {
      reject(new Error(errorMessage));
    }, timeoutMs);

    promise.then(
      (value) => {
        window.clearTimeout(timer);
        resolve(value);
      },
      (err) => {
        window.clearTimeout(timer);
        reject(err);
      },
    );
  });
}

export type TerminalWorkspaceFileRequest = {
  connectionId: string;
  connectionGeneration: number;
  workspaceId: string;
  paneId?: string;
  path: string;
};

/** The bottom screen of a terminal, as text, whatever is scrolled into view. */
function terminalScreenLines(term: Terminal): string[] {
  const buffer = term.buffer.active;
  const lines: string[] = [];
  for (let row = 0; row < term.rows; row++)
    lines.push(
      buffer.getLine(buffer.baseY + row)?.translateToString(true) ?? "",
    );
  return lines;
}

export function TerminalView({
  paneId,
  visible = true,
  mobileInputTarget,
  onActivateTerminalSurface,
  terminalTheme,
  terminalFontFamily,
  terminalFontScale,
  showMobileKeys = true,
  mobileShortcuts = defaultMobileTerminalShortcutRows(),
  mobileSideShortcuts = defaultMobileTerminalSideShortcuts(),
  composerOpen: controlledComposerOpen,
  onComposerOpenChange,
  agentHistoryOpen: controlledAgentHistoryOpen,
  onAgentHistoryOpenChange,
  onOpenWorkspaceFile,
}: {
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
}) {
  useRenderTrace("TerminalView");
  const paneScope = usePaneScope();
  const paneScopeRef = useRef(paneScope);
  paneScopeRef.current = paneScope;
  const ownsKeyboardRef = useRef(true);
  const s = useStoreSelector(
    (state) => ({
      ...scopedPaneState(state, paneScope),
      activeConnectionId: state.activeConnectionId,
      defaultConnectionId: state.defaultConnectionId,
      connectionGeneration: state.connectionGeneration,
      connectionPaused: state.connectionPaused,
      connections: state.connections,
      forwards: state.forwards,
      status: state.status,
      terminalAttachEpoch: state.terminalAttachEpoch,
      endpointAvailability: state.endpointAvailability,
      navigationLoading: terminalNavigationLoading(state),
      hasWorkspaces: state.workspaces.length > 0,
      error: state.error,
    }),
    shallowEqual,
  );
  ownsKeyboardRef.current = s.ownsKeyboard;
  const terminalIdentity = useMemo<TerminalConnectionIdentity>(
    () => ({
      connectionId: s.activeConnectionId,
      generation: s.connectionGeneration,
    }),
    [s.activeConnectionId, s.connectionGeneration],
  );
  const serverRuntimeGeneration =
    s.connections.find(
      (connection) => connection.id === terminalIdentity.connectionId,
    )?.generation ?? null;
  const connectionClient = useMemo(
    () =>
      bridge.connection(terminalIdentity.connectionId, serverRuntimeGeneration),
    [serverRuntimeGeneration, terminalIdentity],
  );
  const connectionScopeKey = terminalConnectionKey(terminalIdentity);
  const terminalFileResolutionCache = useMemo(
    () =>
      new TerminalFileResolutionCache(
        async (_scopeId, workspaceId, candidates) => {
          const result = (await connectionClient.call("file.resolve", {
            workspace_id: workspaceId,
            paths: candidates,
          })) as { files?: unknown };
          if (!connectionClient.isCurrent() || !Array.isArray(result?.files)) {
            return [];
          }
          return result.files.flatMap((value): ResolvedTerminalFile[] => {
            if (!value || typeof value !== "object") return [];
            const file = value as Record<string, unknown>;
            return typeof file.candidate === "string" &&
              typeof file.path === "string"
              ? [{ candidate: file.candidate, path: file.path }]
              : [];
          });
        },
        { isScopeCurrent: () => connectionClient.isCurrent() },
      ),
    [connectionClient],
  );
  const [container, setContainer] = useState<HTMLDivElement | null>(null);
  const [reviewSelection, setReviewSelection] = useState<
    | (AnnotationComposerDraft & {
        paneId: string;
        workspaceId: string;
        tabId: string;
        terminalId: string;
        composing: boolean;
      })
    | null
  >(null);
  const [uploadError, setUploadError] = useState("");
  const [fileLinkMenu, setFileLinkMenu] =
    useState<TerminalFileLinkMenuState | null>(null);
  const [touchLink, setTouchLink] = useState<
    (TerminalTouchLink & { current: () => boolean }) | null
  >(null);
  const [workspaceDirectory, setWorkspaceDirectory] = useState<string | null>(
    null,
  );
  const touchLinkIntentRef = useRef(0);
  const linkRevisionRef = useRef(0);
  const linkReadyRef = useRef(false);
  const [terminalLoading, setTerminalLoading] = useState(
    s.status === "connected" && !s.connectionPaused,
  );
  const [terminalAttachError, setTerminalAttachError] = useState("");
  const [pasteLoading, setPasteLoading] = useState(false);
  const terminalLoadingSpinner = useDelayedFlag(
    terminalLoading,
    TERMINAL_LOADING_SPINNER_DELAY_MS,
  );
  const navigationLoadingSpinner = useDelayedFlag(
    s.navigationLoading,
    TERMINAL_LOADING_SPINNER_DELAY_MS,
  );
  const [attachRetry, setAttachRetry] = useState(0);
  const inputActiveRef = useRef(false);
  const inputSessionRef = useRef(0);
  const touchHandleOffsetRef = useRef({ x: 0, y: 0 });
  const touchSelectionRef = useRef<TerminalTouchSelection | null>(null);
  const [touchHandles, setTouchHandles] = useState<
    TerminalTouchSelection["handles"]
  >([]);
  const [mobileKeysOpen, setMobileKeysOpen] = useState(false);
  const [composerShortcutsOpen, setComposerShortcutsOpen] = useState(
    readTerminalComposerShortcutsOpen,
  );
  const [localComposerOpen, setLocalComposerOpen] = useState(false);
  const [closePaneRequested, setClosePaneRequested] = useState(false);
  // A loopback URL printed on an SSH connection belongs to the remote host, so
  // opening it here reaches the wrong machine. Offer the forward instead.
  const [forwardRequest, setForwardRequest] = useState<{
    url: string;
    port: number;
    rewrite: (localPort: number) => string;
    target: { connectionId: string; generation: number };
  } | null>(null);
  const [localAgentHistoryOpen, setLocalAgentHistoryOpen] = useState(false);
  const containerRef = useCallback(
    (el: HTMLDivElement | null) => setContainer(el),
    [],
  );
  useEffect(() => {
    const guardFileDrop = (event: DragEvent) => {
      if (event.dataTransfer && isNativeFileDrag(event.dataTransfer)) {
        event.preventDefault();
      }
    };
    window.addEventListener("drop", guardFileDrop, { capture: true });
    return () =>
      window.removeEventListener("drop", guardFileDrop, { capture: true });
  }, []);
  const termRef = useRef<Terminal | null>(null);
  const endpointPresentationRef = useRef<TerminalEndpointPresentation | null>(
    null,
  );
  // Mirrors termRef as state so the attach effect re-runs when the xterm
  // instance is recreated: the init effect's cleanup resets the attach refs,
  // and without an instance change in the deps the attach effect would not
  // fire again, leaving the recreated terminal detached and blank.
  const [termInstance, setTermInstance] = useState<Terminal | null>(null);
  // Theme changes update xterm in place without recreating the terminal.
  const terminalThemeRef = useRef(terminalTheme);
  const optionAsMeta = useTerminalOptionAsMeta();
  const optionAsMetaRef = useRef(optionAsMeta);
  const terminalFontFamilyRef = useRef(terminalFontFamily);
  const terminalFontScaleRef = useRef(terminalFontScale);
  const fitRef = useRef<FitAddon | null>(null);
  const attachedRef = useRef<string | null>(null);
  const attachingRef = useRef<string | null>(null);
  const desiredTerminalRef = useRef<string | null>(null);
  const renderedTerminalRef = useRef<string | null>(null);
  const attachEvictionsRef = useRef<number[]>([]);
  const resizeSyncRef = useRef<TerminalResizeSync | null>(null);
  const terminalAttachEpochRef = useRef(s.terminalAttachEpoch);
  const attachWatchdogRef = useRef<TerminalAttachFrameWatchdog | null>(null);
  if (attachWatchdogRef.current === null) {
    attachWatchdogRef.current = new TerminalAttachFrameWatchdog();
  }
  const attachTimeoutCountRef = useRef(0);
  const attachTimeoutTerminalRef = useRef<string | null>(null);
  // Timestamp of the last foreground resume; gates the last-resort reload.
  const resumedAtRef = useRef<number | null>(null);
  // When the page last became hidden; measures the suspension length.
  const hiddenAtRef = useRef<number | null>(null);
  const selectedPaneInLayout =
    s.selectedPaneId &&
    s.layout?.panes.some((p) => p.pane_id === s.selectedPaneId)
      ? s.selectedPaneId
      : null;
  const pane = paneId
    ? (s.panes.find((p) => p.pane_id === paneId) ?? null)
    : (s.panes.find((p) => p.pane_id === selectedPaneInLayout) ??
      s.panes.find((p) => p.pane_id === s.layout?.focused_pane_id) ??
      null);
  useEffect(() => {
    setReviewSelection(null);
  }, [
    connectionClient,
    pane?.pane_id,
    pane?.terminal_id,
    pane?.workspace_id,
    pane?.tab_id,
    s.layout?.tab_id,
  ]);
  const activePaneId =
    selectedPaneInLayout ?? s.layout?.focused_pane_id ?? null;
  const isActivePane =
    s.shown && !!pane && (!paneId || pane.pane_id === activePaneId);
  // Between the TUI's /exit and the holder's report (and between the
  // holder's exit and resuming the TUI), Herdr knows no agent in the pane:
  // keep the previous conversation agent while a handover runs or
  // conversation mode holds it, so the chat is not torn down meanwhile.
  const heldAgentRef = useRef<{ paneId: string; agent: string } | null>(null);
  const heldAgent =
    !!pane && !pane.agent && heldAgentRef.current?.paneId === pane.pane_id
      ? heldAgentRef.current.agent
      : null;
  const agentPane = useMemo(
    () => (pane && heldAgent ? { ...pane, agent: heldAgent } : pane),
    [pane, heldAgent],
  );
  const canShowAgentHistory = isActivePane && paneHasAgentHistory(agentPane);
  // An agent pane can show its conversation as a chat instead of its
  // terminal, which keeps running underneath.
  const chatAvailable = !!agentPane && paneHasAgentHistory(agentPane);
  const claudePane = isConversationAgent(agentPane?.agent);
  // A Claude pane's conversation mode: who writes to its session, the
  // terminal's Claude or a headless one the chat drives.
  const conversation = useAgentChat(
    connectionClient,
    pane?.pane_id,
    claudePane,
  );
  // One view per mode: a Claude pane shows its chat in conversation mode
  // and its terminal in terminal mode, nothing else; only the user's
  // switch moves it. Other agents, and a Claude where the bridge has no
  // conversation mode, show the view chosen for the pane. The last mode
  // seen is kept as the pane's view, shown until the bridge answers.
  const chosenView = usePaneView(s.activeConnectionId, pane?.pane_id);
  const storedView = useStoredPaneView(s.activeConnectionId, pane?.pane_id);
  const { view: shownView, modeBound } = paneShownView({
    agent: chatAvailable,
    claude: claudePane,
    chat: conversation,
    stored: storedView,
    chosen: chosenView,
  });
  const boundView = modeBound ? modeView(conversation?.state) : null;
  const chatShown = shownView === "chat";
  const boundPaneId = pane?.pane_id;
  useEffect(() => {
    if (!boundView || !boundPaneId || storedView === boundView) return;
    setPaneView(s.activeConnectionId, boundPaneId, boundView);
  }, [boundPaneId, boundView, s.activeConnectionId, storedView]);
  // Taking it over counts too: nothing is typed into the pane meanwhile.
  const conversationOwnsPane =
    conversationOwns(conversation?.state) || !!conversation?.handing;
  // Handed back, the holder resumes claude, which Herdr reports a moment
  // later: the chat stays a while for it.
  const heldUntilRef = useRef(0);
  if (conversationOwnsPane) heldUntilRef.current = Date.now() + 20_000;
  heldAgentRef.current =
    pane && isConversationAgent(pane.agent)
      ? { paneId: pane.pane_id, agent: pane.agent }
      : pane &&
          heldAgent &&
          (conversationOwnsPane || Date.now() < heldUntilRef.current)
        ? { paneId: pane.pane_id, agent: heldAgent }
        : null;
  const conversationOwnsRef = useRef(conversationOwnsPane);
  conversationOwnsRef.current = conversationOwnsPane;
  const chatState = conversation?.state ?? null;
  // The pane's agent as the user reads it ("Claude", "Maki").
  const agentName = agentDisplayName(chatState?.agent ?? pane?.agent);
  // The user's "Switch to conversation mode" (toolbar, phone, shortcut):
  // asked once Claude is not busy, shown on the terminal meanwhile.
  const conversationSwitch = useConversationSwitch({
    client: connectionClient,
    paneId: modeBound ? pane?.pane_id : null,
    phase: chatState?.phase ?? null,
    handing: !!conversation?.handing,
    agentStatus: pane?.agent_status,
  });
  // A refusal of the user's switch, shown until put away or asked again.
  const [refusalShown, setRefusalShown] = useState<string | null>(null);
  const switchRefusal = conversation?.refusal ?? null;
  useEffect(() => setRefusalShown(switchRefusal), [switchRefusal]);
  // Refused for another Claude on the session: where it is, as the
  // sidebar names it.
  const refusalWriter = conversation?.refusalWriter ?? null;
  const refusalWriterPlace = useStoreSelector((state) =>
    refusalWriter
      ? otherWriterPlaceIn(refusalWriter, {
          workspaces: state.workspaces,
          tabs: state.tabs,
          connection: state.connections.find(
            (connection) => connection.id === terminalIdentity.connectionId,
          ),
        })
      : "",
  );
  /** The user's own switch, from wherever it is asked. */
  const switchToConversation = () => {
    setRefusalShown(null);
    // Stopped in the pane's shell (Ctrl+Z): its job is brought back (fg).
    if (pane?.suspended_conversation) {
      const paneId = pane.pane_id;
      void foregroundConversation(connectionClient, paneId).then((result) => {
        if (!result.ok)
          store.notify({
            kind: "error",
            message: "The conversation was not brought back",
            detail: result.reason,
          });
      });
      return;
    }
    conversationSwitch.request();
  };
  /** "Open in terminal": the user hands the session back. */
  const openInTerminal = () => {
    if (!pane) return;
    void requestAgentChatHandover(connectionClient, pane.pane_id, "terminal");
  };
  /**
   * Ctrl+Z (or the chat header's Suspend): the conversation is suspended
   * as a job of the pane's shell; `fg` there brings it back.
   */
  const [suspending, setSuspending] = useState(false);
  const suspendToShell = (title: string | null) => {
    if (!pane) return;
    setSuspending(true);
    void suspendConversation(connectionClient, pane.pane_id, title).finally(
      () => setSuspending(false),
    );
  };
  // A voice chat handed to this pane (the router switched to it) has no
  // chat to go on in terminal mode: it ends here, and says why.
  const voicePaneId = pane?.pane_id;
  useEffect(() => {
    const connectionId = s.activeConnectionId;
    if (boundView !== "terminal" || !voicePaneId || !connectionId) return;
    if (!voiceHandoffPending(connectionId, voicePaneId)) return;
    const handed = takeVoiceHandoff(connectionId, voicePaneId);
    if (!handed) return;
    store.notify({
      kind: "info",
      message: "That session is in terminal mode",
      detail: `Voice chat ended: it talks to ${agentName} in conversation mode only. Switch the session to conversation mode to talk to it.${
        handed.message ? ` Not sent: "${handed.message}"` : ""
      }`,
      autoDismissMs: 10_000,
    });
  }, [boundView, s.activeConnectionId, voicePaneId]);
  const modeBoundRef = useRef(modeBound);
  modeBoundRef.current = modeBound;
  const switchToConversationRef = useRef(switchToConversation);
  switchToConversationRef.current = switchToConversation;
  const openInTerminalRef = useRef(openInTerminal);
  openInTerminalRef.current = openInTerminal;
  // Not working: blocked on a question, or one Herdr does not report yet (a
  // new session's "trust this folder?", before Claude's hooks run). Its
  // screen is not read while conversation mode has the session: the
  // terminal only holds the pane then.
  const agentWaiting =
    chatShown &&
    !conversationOwnsPane &&
    pane?.agent_status.toLowerCase() !== "working";
  // What the agent's permission hook waits on: its dialog is held back.
  const reviewState = useReviewState();
  const permissionPrompt = pane
    ? paneAgentPrompt(reviewState.prompts, s.activeConnectionId, pane.pane_id)
    : undefined;
  const chatShownRef = useRef(chatShown);
  chatShownRef.current = chatShown;
  // Fits the terminal a chat kept from fitting, once it shows again.
  const fitUncoveredRef = useRef<(() => void) | null>(null);
  useEffect(() => {
    if (chatShown) termRef.current?.textarea?.blur();
    else fitUncoveredRef.current?.();
  }, [chatShown]);
  const agentWorking =
    chatShown &&
    !conversationOwnsPane &&
    pane?.agent_status.toLowerCase() === "working";
  const [agentPrompt, setAgentPrompt] = useState<AgentPrompt | null>(null);
  const [agentActivity, setAgentActivity] = useState<AgentActivity | null>(
    null,
  );
  useEffect(() => {
    if (!agentWaiting && !agentWorking) {
      setAgentPrompt(null);
      setAgentActivity(null);
      return;
    }
    // What the agent asks, and what it says it is doing, are only on its
    // screen, and change as it goes.
    const read = () => {
      const term = termRef.current;
      if (!term) return;
      const screen = terminalScreenLines(term);
      // A menu can be up while the agent still counts as working (its
      // question before the hooks say it waits): read both then.
      setAgentPrompt((current) => {
        const buffer = term.buffer.active;
        const next = parseAgentPrompt(screen, (row, column) => {
          const cell = buffer.getLine(buffer.baseY + row)?.getCell(column);
          return !!cell && !cell.isBgDefault();
        });
        return JSON.stringify(current) === JSON.stringify(next)
          ? current
          : next;
      });
      if (agentWorking)
        setAgentActivity((current) => {
          const next = parseAgentActivity(screen);
          return current?.word === next?.word &&
            current?.detail === next?.detail
            ? current
            : next;
        });
    };
    read();
    // Read again as soon as the screen changes (a key moved the menu's
    // cursor), once a frame at most; the timer catches a terminal attached
    // later.
    let frame: number | null = null;
    const written = termRef.current?.onWriteParsed(() => {
      if (frame === null)
        frame = requestAnimationFrame(() => {
          frame = null;
          read();
        });
    });
    const timer = window.setInterval(read, 1000);
    return () => {
      window.clearInterval(timer);
      written?.dispose();
      if (frame !== null) cancelAnimationFrame(frame);
    };
  }, [agentWaiting, agentWorking]);
  /**
   * Takes a loopback link so the user can forward it instead of opening an
   * address that belongs to the remote host. Returns false for anything it
   * does not take, including its own failures, so the caller opens the link
   * as it always did.
   */
  const proposeForward = (url: string): boolean => {
    try {
      if (!forwardableRef.current) return false;
      const candidate = terminalForwardCandidate(url);
      if (!candidate) return false;
      // Already forwarded: open it rather than asking again. The proposal is
      // for ports that have no tunnel, not a toll on every click.
      const existing = localForwardFor(
        forwardsRef.current,
        s.activeConnectionId,
        candidate.port,
      );
      if (existing) {
        window.open(
          candidate.rewrite(existing.local_port),
          "_blank",
          "noopener,noreferrer",
        );
        return true;
      }
      setForwardRequest({
        url,
        port: candidate.port,
        rewrite: candidate.rewrite,
        target: {
          connectionId: s.activeConnectionId,
          generation: s.connectionGeneration,
        },
      });
      return true;
    } catch {
      return false;
    }
  };
  // Stable identity for the link provider: the terminal is built once, and a
  // handler rebuilt each render would rebuild it with them.
  const proposeForwardRef = useRef<(url: string) => boolean>(() => false);
  proposeForwardRef.current = proposeForward;
  const takeHttpLink = useCallback(
    (url: string) => proposeForwardRef.current(url),
    [],
  );
  const forwardConnection = s.connections.find(
    (connection) => connection.id === s.activeConnectionId,
  );
  // Needs an SSH transport to forward over, and Roamgate on the machine the
  // browser runs on: a forward binds wherever ssh runs.
  // Read at click time from a ref: the provider's handler is installed once,
  // when the terminal is created.
  const forwardsRef = useRef(s.forwards);
  forwardsRef.current = s.forwards;
  const forwardableRef = useRef(false);
  forwardableRef.current = canForwardPorts(forwardConnection?.type);
  const canClosePane = !!pane && paneCanClose(s.panes, pane.pane_id);
  const paneZoomed =
    s.layout?.zoomed === true && s.layout.focused_pane_id === pane?.pane_id;
  const composerOpen = controlledComposerOpen ?? localComposerOpen;
  const directDisabled =
    s.status !== "connected" || s.connectionPaused || !!terminalAttachError;
  const [composerMode, setComposerMode] =
    useState<TerminalInputMode>("composer");
  const composerModeRef = useRef(composerMode);
  composerModeRef.current = composerMode;
  const composerEditingRef = useRef(false);
  composerEditingRef.current = composerOpen && composerMode === "composer";
  const pendingExplicitModeRef = useRef<TerminalInputMode | null>(null);
  const closeTerminalInput = useCallback((blurInput = true) => {
    inputActiveRef.current = false;
    inputSessionRef.current++;
    const term = termRef.current;
    if (!term) return;
    term.options.disableStdin =
      shouldAvoidVirtualKeyboard() ||
      composerEditingRef.current ||
      touchSelectionRef.current?.active === true;
    if (term.textarea)
      term.textarea.readOnly = term.options.disableStdin === true;
    if (blurInput) term.blur();
  }, []);
  useLayoutEffect(() => {
    linkRevisionRef.current++;
    termRef.current?.refresh(0, termRef.current.rows - 1);
    setFileLinkMenu(null);
    setWorkspaceDirectory(null);
    if (desiredTerminalRef.current !== (pane?.terminal_id ?? null))
      endpointPresentationRef.current?.reset(true);
    touchSelectionRef.current?.reset();
    setComposerMode("composer");
    composerModeRef.current = "composer";
    composerEditingRef.current = composerOpen;
    closeTerminalInput();
  }, [
    closeTerminalInput,
    composerOpen,
    connectionClient,
    pane?.pane_id,
    pane?.terminal_id,
    pane?.workspace_id,
    pane?.tab_id,
    s.layout?.tab_id,
    s.status,
    s.connectionPaused,
    s.terminalAttachEpoch,
    attachRetry,
    termInstance,
  ]);
  useLayoutEffect(() => {
    // Selecting a split is not new link content: preserve its mouse-down link.
    // Still end mobile input/selection and dismiss actions on focus changes.
    setFileLinkMenu(null);
    setWorkspaceDirectory(null);
    touchSelectionRef.current?.reset();
    setComposerMode("composer");
    composerModeRef.current = "composer";
    composerEditingRef.current = composerOpen;
    closeTerminalInput();
  }, [closeTerminalInput, isActivePane, composerOpen]);
  const previousComposerOpenRef = useRef(false);
  useLayoutEffect(() => {
    const opening = composerOpen && !previousComposerOpenRef.current;
    // Keep an initial opening pending until xterm exists: its first instance
    // also runs the safety reset above. Once opened, replacing that instance
    // is a safety reset, not another request to restore the preference.
    previousComposerOpenRef.current =
      composerOpen && (previousComposerOpenRef.current || !!termInstance);
    if (!opening || directDisabled) {
      if (!composerOpen) pendingExplicitModeRef.current = null;
      return;
    }
    const explicitMode = pendingExplicitModeRef.current;
    if (previousComposerOpenRef.current) {
      pendingExplicitModeRef.current = null;
    }
    // Restore only on opening, after the safety effects retire the old input
    // session. Reconnects and pane changes must not activate Direct input or
    // overwrite the saved choice. Only a fresh input gesture may enable stdin.
    const mode = explicitMode ?? readTerminalInputMode();
    setComposerMode(mode);
    composerModeRef.current = mode;
    composerEditingRef.current = mode === "composer";
  }, [composerOpen, directDisabled, termInstance]);
  const setComposerOpen = useCallback(
    (open: boolean) => {
      if (controlledComposerOpen === undefined) setLocalComposerOpen(open);
      onComposerOpenChange?.(open);
    },
    [controlledComposerOpen, onComposerOpenChange],
  );
  useSystemBack(
    visible && composerOpen && isActivePane,
    () => setComposerOpen(false),
    "panel",
  );
  const agentHistoryOpen = controlledAgentHistoryOpen ?? localAgentHistoryOpen;
  const setAgentHistoryOpen = useCallback(
    (open: boolean) => {
      if (controlledAgentHistoryOpen === undefined) {
        setLocalAgentHistoryOpen(open);
      }
      onAgentHistoryOpenChange?.(open);
    },
    [controlledAgentHistoryOpen, onAgentHistoryOpenChange],
  );
  const isActivePaneRef = useRef(isActivePane);
  const previewWorkspaceIdRef = useRef(pane?.workspace_id);
  const onOpenWorkspaceFileRef = useRef(onOpenWorkspaceFile);
  useLayoutEffect(() => {
    onOpenWorkspaceFileRef.current = onOpenWorkspaceFile;
  }, [onOpenWorkspaceFile]);
  const paneTerminalIdRef = useRef(pane?.terminal_id);
  const paneIdRef = useRef(pane?.pane_id);
  const paneTabIdRef = useRef(pane?.tab_id);
  const paneLayoutRef = useRef(s.layout);
  useLayoutEffect(() => {
    isActivePaneRef.current = isActivePane;
  }, [isActivePane]);
  useLayoutEffect(() => {
    previewWorkspaceIdRef.current = pane?.workspace_id;
  }, [pane?.workspace_id]);
  useLayoutEffect(() => {
    paneTerminalIdRef.current = pane?.terminal_id;
  }, [pane?.terminal_id]);
  useLayoutEffect(() => {
    paneIdRef.current = pane?.pane_id;
  }, [pane?.pane_id]);
  useLayoutEffect(() => {
    paneTabIdRef.current = pane?.tab_id;
  }, [pane?.tab_id]);
  useLayoutEffect(() => {
    paneLayoutRef.current = s.layout;
  }, [s.layout]);
  // Invalidate across mode/target/lifecycle transitions, including away-and-back.
  // Native picker blur alone is deliberately not an invalidation.
  const pathInsertionEpochRef = useRef(0);
  const pasteUploadedPathRef = useRef<
    ((text: string, paneId: string) => Promise<boolean>) | null
  >(null);
  useLayoutEffect(() => {
    pathInsertionEpochRef.current++;
    return () => {
      pathInsertionEpochRef.current++;
    };
  }, [
    connectionClient,
    pane?.pane_id,
    pane?.terminal_id,
    isActivePane,
    visible,
    composerMode,
    composerOpen,
  ]);
  useEffect(() => {
    const targetSnapshot = () => {
      const state = store.get();
      const active = focusedPaneIdForSnapshot(state);
      return JSON.stringify([
        active,
        paneInSnapshot(state, active)?.terminal_id,
        state.activeConnectionId,
        state.connectionGeneration,
        state.status,
        state.connectionPaused,
        state.terminalAttachEpoch,
      ]);
    };
    let active = targetSnapshot();
    const unsubscribe = store.subscribe(() => {
      const next = targetSnapshot();
      if (
        next !== active ||
        store.get().status !== "connected" ||
        store.get().connectionPaused
      )
        pathInsertionEpochRef.current++;
      active = next;
    });
    return () => {
      unsubscribe();
    };
  }, []);
  const preparePathInsertion = () => {
    const destinationPaneId = paneIdRef.current;
    const terminalId = paneTerminalIdRef.current;
    const state = store.get();
    const key = terminalComposerDraftKey(
      state.activeConnectionId,
      state.connectionGeneration,
      destinationPaneId ?? "",
      terminalId ?? undefined,
    );
    const mode = isMobileLayout() ? composerModeRef.current : "direct";
    const epoch = pathInsertionEpochRef.current;
    return async (text: string) => {
      if (!text) return;
      try {
        if (mode === "composer") {
          if (
            !terminalComposerDraftKeyIsActive(key) ||
            !connectionClient.isCurrent()
          )
            throw new Error("The original draft is no longer active");
          insertIntoTerminalComposerDraft(key, text);
          return;
        }
        const current = store.get();
        if (
          !visible ||
          !destinationPaneId ||
          !terminalId ||
          epoch !== pathInsertionEpochRef.current ||
          !connectionClient.isCurrent() ||
          !isActivePaneRef.current ||
          focusedPaneIdForSnapshot(current) !== destinationPaneId ||
          paneInSnapshot(current, destinationPaneId)?.terminal_id !==
            terminalId ||
          (isMobileLayout() && composerModeRef.current !== "direct") ||
          terminalComposerSubmissionPending(key) ||
          !(await pasteUploadedPathRef.current?.(text, destinationPaneId))
        ) {
          throw new Error(
            "The original terminal or input mode is no longer available",
          );
        }
      } catch (error) {
        retainTerminalComposerUploadPaths(key, text);
        store.notify({
          kind: "error",
          message: "Path insertion failed",
          detail: `${error instanceof Error ? error.message : "Input failed"}. Path retained in the original pane's Message draft (not sent again). ${text}`,
        });
      }
    };
  };
  const preparePathInsertionRef = useRef(preparePathInsertion);
  preparePathInsertionRef.current = preparePathInsertion;
  // Output frames must not clear text the user is selecting in an overlay;
  // activating a pane always reclaims keyboard focus.
  const focusTerminalSoon = useCallback(
    (reason?: "output") => {
      if (
        chatShownRef.current ||
        !isActivePaneRef.current ||
        !ownsKeyboardRef.current ||
        composerEditingRef.current ||
        touchSelectionRef.current?.active === true
      )
        return;
      if (shouldAvoidVirtualKeyboard()) return;
      requestAnimationFrame(() => {
        window.setTimeout(() => {
          if (
            !connectionClient.isCurrent() ||
            !isActivePaneRef.current ||
            !ownsKeyboardRef.current ||
            composerEditingRef.current ||
            touchSelectionRef.current?.active === true ||
            shouldAvoidVirtualKeyboard()
          )
            return;
          const term = termRef.current;
          const active = document.activeElement;
          const activeElement = active instanceof HTMLElement ? active : null;
          const activeIsTerminalInput = !!activeElement?.closest(".xterm");
          if (!term || (isEditableElement(active) && !activeIsTerminalInput))
            return;
          // Streaming frames must not steal focus from an open popover, dialog,
          // or menu: moving focus out of an overlay dismisses it.
          if (terminalFocusBlockedByOverlay(activeElement, document)) return;
          if (
            reason === "output" &&
            terminalOutputFocusBlockedBySelection(document)
          )
            return;
          term.focus();
        }, 0);
      });
    },
    [connectionClient],
  );
  // A pane shown as a chat takes the keyboard in its message box, on
  // activation as a terminal would: not on a phone (the keyboard would
  // pop up), nor away from another field or an open overlay.
  const chatLayerRef = useRef<HTMLDivElement | null>(null);
  // The pane's buttons float over the chat's header, which keeps clear of
  // them: their width, as --pane-toolbar-width on the pane.
  const paneToolbarRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    const toolbar = paneToolbarRef.current;
    const shell = toolbar?.parentElement;
    if (!toolbar || !shell) return;
    const observer = new ResizeObserver(() =>
      shell.style.setProperty(
        "--pane-toolbar-width",
        `${toolbar.offsetWidth}px`,
      ),
    );
    observer.observe(toolbar);
    return () => observer.disconnect();
  }, []);
  const focusChatSoon = useCallback(() => {
    if (
      !isActivePaneRef.current ||
      !ownsKeyboardRef.current ||
      shouldAvoidVirtualKeyboard()
    )
      return;
    let tries = 0;
    const attempt = () => {
      if (
        !connectionClient.isCurrent() ||
        !isActivePaneRef.current ||
        !ownsKeyboardRef.current ||
        !chatShownRef.current
      )
        return;
      const layer = chatLayerRef.current;
      const active = document.activeElement;
      const activeElement = active instanceof HTMLElement ? active : null;
      if (!layer || layer.contains(activeElement)) return;
      // Another pane's terminal or message box gives way; other fields not.
      const fromPane = !!activeElement?.closest(".xterm, .terminal-chat-layer");
      if (isEditableElement(active) && !fromPane) return;
      if (terminalFocusBlockedByOverlay(activeElement, document)) return;
      const box = layer.querySelector<HTMLElement>(
        '.agent-history-composer textarea, .agent-history-composer [contenteditable="true"]',
      );
      // The box may still be loading.
      if (!box) {
        if ((tries += 1) < 20) window.setTimeout(attempt, 50);
        return;
      }
      box.focus();
    };
    requestAnimationFrame(() => window.setTimeout(attempt, 0));
  }, [connectionClient]);
  const focusEndpoint = useCallback(() => {
    focusTerminalEndpoint(connectionClient, paneTerminalIdRef.current);
  }, [connectionClient]);
  useEffect(() => {
    if (isActivePane) focusEndpoint();
  }, [focusEndpoint, isActivePane, pane?.terminal_id]);
  useEffect(() => {
    if (!container) return;
    // Clicking the already-selected pane must also reclaim its cursor after
    // another client has changed the shared same-tab focus.
    container.addEventListener("pointerdown", focusEndpoint);
    return () => container.removeEventListener("pointerdown", focusEndpoint);
  }, [container, focusEndpoint]);
  // Fits the xterm to its container, unless the container is hidden or
  // unmounted (e.g. the diff/files view covers it with display:none). Fitting
  // a hidden container would collapse the terminal to a 2x1 minimum and leak a
  // bogus resize to the server, so callers must treat null as "keep the last
  // known size everywhere".
  const fitVisibleTerminal = useCallback(() => {
    const term = termRef.current;
    const fit = fitRef.current;
    if (!term || !fit) return null;
    if (!container || !container.isConnected) return null;
    if (container.clientWidth === 0 || container.clientHeight === 0) {
      return null;
    }
    try {
      fit.fit();
    } catch {
      // A hidden or detaching terminal can reject a transient fit.
    }
    return { cols: term.cols, rows: term.rows };
  }, [container]);
  const relayViewportFor = useCallback(
    (size: { cols: number; rows: number }) => {
      // The relay sizes the displayed tab; the overlay floating above it
      // must not reflow every pane underneath when it opens or resizes.
      if (!isActivePaneRef.current || paneScopeRef.current === "overlay")
        return null;
      const relaySize = terminalRelayViewportSize(
        size,
        paneLayoutRef.current,
        paneIdRef.current,
      );
      const tabId = paneTabIdRef.current;
      if (tabId) {
        rememberTerminalRelayViewport(
          terminalIdentity.connectionId,
          terminalIdentity.generation,
          tabId,
          relaySize,
        );
      }
      return relaySize;
    },
    [terminalIdentity],
  );
  useEffect(() => {
    if (!isActivePane || !s.ownsKeyboard) return;
    if (chatShown) focusChatSoon();
    else focusTerminalSoon();
  }, [
    focusChatSoon,
    focusTerminalSoon,
    isActivePane,
    chatShown,
    s.ownsKeyboard,
  ]);
  useEffect(() => watchTerminalOverlayPointer(document), []);
  useEffect(() => {
    if (!canShowAgentHistory && agentHistoryOpen) setAgentHistoryOpen(false);
  }, [agentHistoryOpen, canShowAgentHistory, setAgentHistoryOpen]);
  useEffect(() => {
    if (!isActivePane || !canShowAgentHistory) return;
    const onKey = (e: KeyboardEvent) => {
      // The shortcut first: a page-wide query on every key typed costs a
      // long chat's page more than the key itself.
      if (e.defaultPrevented || !shortcutMatches(e, "terminal.history")) return;
      if (
        document.querySelector(
          ".configuration-page, .modal-backdrop, .command-popover",
        )
      )
        return;
      if (
        isEditableElement(e.target) &&
        !(e.target as HTMLElement).closest(".xterm")
      ) {
        return;
      }
      e.preventDefault();
      e.stopPropagation();
      setAgentHistoryOpen(!agentHistoryOpen);
    };
    window.addEventListener("keydown", onKey, { capture: true });
    return () =>
      window.removeEventListener("keydown", onKey, { capture: true });
  }, [
    agentHistoryOpen,
    canShowAgentHistory,
    isActivePane,
    setAgentHistoryOpen,
  ]);

  useEffect(() => {
    if (!isActivePane || !chatAvailable || !pane) return;
    const paneId = pane.pane_id;
    const onKey = (e: KeyboardEvent) => {
      if (
        e.defaultPrevented ||
        !shortcutMatches(e, "pane.chat") ||
        document.querySelector(
          ".configuration-page, .modal-backdrop, .agent-tasks-backdrop, .command-popover",
        )
      )
        return;
      e.preventDefault();
      e.stopPropagation();
      // A Claude pane's view is its mode's: the shortcut is the user's
      // switch, both ways.
      if (modeBoundRef.current) {
        if (chatShownRef.current) openInTerminalRef.current();
        else switchToConversationRef.current();
      } else togglePaneView(s.activeConnectionId, paneId);
    };
    window.addEventListener("keydown", onKey, { capture: true });
    return () =>
      window.removeEventListener("keydown", onKey, { capture: true });
  }, [chatAvailable, isActivePane, pane, s.activeConnectionId]);

  // What a Claude pane runs on the side: its chat opens its own list, and
  // over the terminal this one. The shortcut asks whichever shows.
  const [tasksOpen, setTasksOpen] = useState(false);
  const [tasksTaskId, setTasksTaskId] = useState<string | null>(null);
  const tasksPaneId =
    pane && supportsAgentTasks(pane.agent) ? pane.pane_id : null;
  useEffect(() => {
    if (!tasksPaneId || chatShown) {
      setTasksOpen(false);
      return;
    }
    return onAgentTasksRequest(tasksPaneId, (request) => {
      if (request) {
        setTasksTaskId(request.taskId);
        setTasksOpen(true);
        return;
      }
      setTasksTaskId(null);
      setTasksOpen((shown) => !shown);
    });
  }, [chatShown, tasksPaneId]);
  useEffect(() => {
    if (!isActivePane || !tasksPaneId) return;
    const onKey = (e: KeyboardEvent) => {
      if (
        e.defaultPrevented ||
        e.repeat ||
        !shortcutMatches(e, "pane.tasks") ||
        document.querySelector(".modal-backdrop, .command-popover") ||
        !requestAgentTasks(tasksPaneId)
      )
        return;
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener("keydown", onKey, { capture: true });
    return () =>
      window.removeEventListener("keydown", onKey, { capture: true });
  }, [isActivePane, tasksPaneId]);

  const blurTerminalInput = () => {
    termRef.current?.textarea?.blur();
  };

  const focusTerminalInput = () => {
    const term = termRef.current;
    if (
      !term ||
      chatShownRef.current ||
      composerEditingRef.current ||
      !connectionClient.isCurrent() ||
      !isActivePaneRef.current ||
      s.status !== "connected" ||
      s.connectionPaused ||
      terminalAttachError ||
      desiredTerminalRef.current !== paneTerminalIdRef.current
    )
      return;
    touchSelectionRef.current?.reset();
    inputActiveRef.current = true;
    term.options.disableStdin = false;
    if (term.textarea) term.textarea.readOnly = false;
    term.focus();
  };
  const focusTerminalInputRef = useRef(focusTerminalInput);
  focusTerminalInputRef.current = focusTerminalInput;

  const sendControl = (bytes: number[]) => {
    if (shouldAvoidVirtualKeyboard() && composerModeRef.current !== "direct")
      blurTerminalInput();
    const terminalId = desiredTerminalRef.current ?? pane?.terminal_id;
    if (!terminalId) return;
    sendBytes(connectionClient, new Uint8Array(bytes), terminalId).catch(
      () => {},
    );
  };

  const scrollPage = useCallback(
    (direction: "up" | "down", amount: "full" | "half" = "full") => {
      const term = termRef.current;
      if (!term) return;
      if (shouldAvoidVirtualKeyboard() && composerModeRef.current !== "direct")
        blurTerminalInput();
      const targetTerminalId =
        desiredTerminalRef.current ?? paneTerminalIdRef.current;
      if (
        !targetTerminalId ||
        (amount === "half" && store.terminalScrollReason(targetTerminalId))
      )
        return;
      linkRevisionRef.current++;
      term.refresh(0, term.rows - 1);
      setFileLinkMenu(null);
      connectionClient
        .call("terminal.scroll", {
          terminal_id: targetTerminalId,
          ...terminalPageScroll(direction, term.rows, amount),
        })
        .catch(() => {});
    },
    [connectionClient],
  );
  const preventShortcutFocus = (e: React.PointerEvent<HTMLButtonElement>) => {
    e.preventDefault();
    if (shouldAvoidVirtualKeyboard() && composerModeRef.current !== "direct")
      blurTerminalInput();
    e.currentTarget.blur();
  };
  const preventPaneActionFocus = (e: React.PointerEvent<HTMLButtonElement>) => {
    e.preventDefault();
    e.currentTarget.blur();
  };

  const openPathInInspector = useCallback(
    (path: string) => {
      if (!connectionClient.isCurrent()) return;
      const workspaceId = previewWorkspaceIdRef.current;
      if (!workspaceId) {
        store.notify({
          kind: "error",
          message: "Cannot browse file",
          detail: "No active workspace is available.",
        });
        return;
      }
      onOpenWorkspaceFileRef.current?.({
        connectionId: terminalIdentity.connectionId,
        connectionGeneration: terminalIdentity.generation,
        workspaceId,
        paneId: paneIdRef.current ?? undefined,
        path,
      });
    },
    [connectionClient, terminalIdentity],
  );

  const resolveTerminalFilePaths = useCallback(
    async (paths: string[]) => {
      const workspaceId = previewWorkspaceIdRef.current;
      if (!workspaceId) return new Map<string, string>();
      const resolved = await terminalFileResolutionCache.resolve(
        connectionScopeKey,
        workspaceId,
        paths,
      );
      return connectionClient.isCurrent() &&
        previewWorkspaceIdRef.current === workspaceId
        ? resolved
        : new Map<string, string>();
    },
    [connectionClient, connectionScopeKey, terminalFileResolutionCache],
  );

  // init xterm once the container element is available
  useEffect(() => {
    if (!container) return;
    let terminalEffectDisposed = false;
    const retireTouchLink = () => {
      touchLinkIntentRef.current++;
      setTouchLink(null);
    };
    let latestLinkFrame: string | undefined;
    let latestEndpointText: string | undefined;
    let oscHover: {
      text: string;
      state: string | null;
      range: IBufferRange;
      ready: boolean;
    } | null = null;
    let oscRefreshRange: IBufferRange | null = null;
    const linkState = () => {
      const presentation = endpointPresentationRef.current;
      if (
        terminalEffectDisposed ||
        !connectionClient.isCurrent() ||
        !linkReadyRef.current ||
        !desiredTerminalRef.current ||
        presentation?.linkWritePending ||
        (!latestLinkFrame &&
          latestEndpointText !== undefined &&
          presentation?.displayedFrame?.text !== latestEndpointText) ||
        (latestLinkFrame &&
          presentation?.displayedFrame?.linkFrame !== latestLinkFrame)
      )
        return null;
      return `${linkRevisionRef.current}:${desiredTerminalRef.current}:${term.cols}:${term.rows}:${term.buffer.active.viewportY}`;
    };
    // Callers verify the link first: text links against the displayed row,
    // OSC 8 links against the hovered frame.
    const showFileLinkMenu = (path: string, event: MouseEvent) => {
      const workspaceId = previewWorkspaceIdRef.current;
      if (workspaceId)
        setFileLinkMenu({
          path,
          workspaceId,
          x: event.clientX,
          y: event.clientY,
        });
    };
    const term = new Terminal({
      cursorBlink: true,
      // Composer and shortcut keys edit the prompt without ever focusing
      // xterm, which otherwise hides the cursor until its first focus.
      showCursorImmediately: true,
      disableStdin: composerEditingRef.current || shouldAvoidVirtualKeyboard(),
      fontFamily: terminalFontFamilyRef.current,
      ...terminalDensity(terminalFontScaleRef.current),
      theme: terminalThemeRef.current,
      allowProposedApi: true,
      // macOS composes Option+<key> into a character (Option+F types "ƒ"),
      // so Alt bindings never reach the shell unless the user opts in.
      macOptionIsMeta: optionAsMetaRef.current,
      linkHandler: {
        // Opt in only to route local file URIs below; all other schemes stay inert.
        allowNonHttpProtocols: true,
        hover(_event, text, range) {
          oscHover = { text, state: linkState(), range, ready: false };
          // Native hover can reuse an inactive line cache. A new range object
          // after a full refresh proves xterm actually reread the OSC8 target.
          if (!oscRefreshRange) {
            oscRefreshRange = range;
            queueMicrotask(() => {
              if (!terminalEffectDisposed) term.refresh(0, term.rows - 1);
            });
          }
        },
        leave() {
          oscHover = null;
        },
        activate(event, text) {
          event.preventDefault();
          if (
            !terminalLinkModifierMatches(event) ||
            !oscHover?.ready ||
            !oscHover.state ||
            oscHover.text !== text ||
            oscHover.state !== linkState()
          )
            return;
          const path = terminalFileUriPath(text);
          if (path) {
            term.clearSelection();
            showFileLinkMenu(path, event);
            return;
          }
          const url = sanitizeTerminalHttpUrl(text);
          if (!url) return;
          term.clearSelection();
          if (!takeHttpLink(url)) {
            window.open(url, "_blank", "noopener,noreferrer");
          }
        },
      },
      scrollbar: { showScrollbar: false },
      scrollback: 2000,
    });
    const linkRender = term.onRender(({ start, end }) => {
      // Public onRender fires before xterm's active-link invalidation listener.
      queueMicrotask(() => {
        if (!oscHover) oscRefreshRange = null;
        if (
          !terminalEffectDisposed &&
          start === 0 &&
          end === term.rows - 1 &&
          oscHover &&
          oscRefreshRange &&
          oscHover.range !== oscRefreshRange &&
          oscHover.state === linkState()
        ) {
          oscHover.ready = true;
          oscRefreshRange = null;
        }
      });
    });
    // A wheel tick and the frame it brings back both invalidate links, and a
    // repaint of the whole grid costs most of a frame's budget: repaint once
    // per animation frame, after the frame's own write has redrawn its rows.
    let linkRefreshFrame: number | null = null;
    const invalidateLinks = () => {
      retireTouchLink();
      linkRevisionRef.current++;
      if (linkRefreshFrame !== null) return;
      linkRefreshFrame = requestAnimationFrame(() => {
        linkRefreshFrame = null;
        if (!terminalEffectDisposed) term.refresh(0, term.rows - 1);
      });
    };
    const fit = new FitAddon();
    const clipboardProvider = createTerminalClipboardProvider({
      onWriteStart() {
        if (terminalEffectDisposed || !connectionClient.isCurrent()) return;
        if (store.get().notice?.actionClipboardText !== undefined) {
          store.clearNotice();
        }
      },
      onWriteError(error, text) {
        if (terminalEffectDisposed || !connectionClient.isCurrent()) return;
        store.notify({
          kind: "error",
          message: "Browser blocked terminal copy",
          detail: text
            ? `${error.message}. Use Copy to approve this clipboard write.`
            : error.message,
          ...(text ? { actionLabel: "Copy", actionClipboardText: text } : {}),
          autoDismissMs: 60_000,
        });
      },
    });
    const clipboard = new ClipboardAddon(undefined, clipboardProvider);
    term.loadAddon(clipboard);
    term.loadAddon(new UnicodeGraphemesAddon());
    term.loadAddon(fit);
    term.open(container);
    let renderer: TerminalRendererHandle | null = null;
    void startWebglRenderer(term).then((handle) => {
      if (terminalEffectDisposed) handle.dispose();
      else renderer = handle;
    });
    const compositionRepair = installTerminalCompositionRepair(term);
    if (isApplePlatform()) {
      term.element?.classList.add("xterm-apple-row-spacing-fix");
    }
    try {
      fit.fit();
    } catch {
      // ResizeObserver will retry after the terminal becomes measurable.
    }
    if (term.textarea)
      term.textarea.readOnly = term.options.disableStdin === true;
    termRef.current = term;
    setTermInstance(term);
    fitRef.current = fit;
    const linkProvider = registerTerminalLinkProvider(
      term,
      showFileLinkMenu,
      resolveTerminalFilePaths,
      () => endpointPresentationRef.current?.displayedFrame != null,
      {
        state: linkState,
        resolve: async (row, col, touch) => {
          const terminalId = desiredTerminalRef.current;
          if (
            !latestLinkFrame ||
            !terminalId ||
            !linkState() ||
            (!touch &&
              !store
                .get()
                .endpointAvailability[terminalId]?.methods.includes(
                  "pane.link.resolve",
                ))
          )
            return null;
          return connectionClient.call("terminal.link.resolve", {
            terminal_id: terminalId,
            frame: latestLinkFrame,
            row,
            col,
          }) as Promise<TerminalResolvedLink>;
        },
      },
      // Plain-text URLs are opened by the provider, not by the OSC hyperlink
      // handler, so the forward proposal has to be offered from here too.
      takeHttpLink,
    );

    const imeFallback = new TerminalImeFallbackTracker();
    const imeKeyEvent = new TerminalImeKeyEventTracker();
    const imeTextareaFallback = new TerminalImeTextareaFallbackTracker();
    const imeCommitGuard = new TerminalImeCommitGuard();
    const readTerminalTextareaSnapshot = (): TerminalPasteTextareaSnapshot => {
      const textarea = term.textarea;
      const value = textarea?.value ?? "";
      const selectionStart = textarea?.selectionStart ?? value.length;
      return {
        value,
        selectionStart,
        selectionEnd: textarea?.selectionEnd ?? selectionStart,
      };
    };
    let imeTextareaTimer: number | null = null;
    let terminalCompositionActive = false;
    let compositionSettleTimer: number | null = null;
    let compositionStartTextareaValue = "";
    let nativePasteFallbackTimer: number | null = null;
    let pasteTextareaClearTimer: number | null = null;
    let pasteTextareaBeforeInput: TerminalPasteTextareaSnapshot | null = null;
    let pastePaneIdBeforeInput: string | null = null;
    let lastTerminalTextareaSnapshot = readTerminalTextareaSnapshot();
    let replayingSelection = false;
    let replayingWheel = false;
    const acceptsEndpointInput = () =>
      !terminalEffectDisposed &&
      connectionClient.isCurrent() &&
      !composerEditingRef.current &&
      !touchSelectionRef.current?.active &&
      desiredTerminalRef.current === paneTerminalIdRef.current &&
      store.get().status === "connected" &&
      !store.get().connectionPaused;
    const acceptsInput = () =>
      acceptsEndpointInput() &&
      isActivePaneRef.current &&
      (!shouldAvoidVirtualKeyboard() || inputActiveRef.current);
    const echoProbe = latencyDebugEnabled ? createEchoProbe() : null;

    term.onData((data) => {
      invalidateLinks();
      if (replayingWheel && acceptsEndpointInput()) {
        sendBytes(
          connectionClient,
          new TextEncoder().encode(data),
          desiredTerminalRef.current!,
        ).catch(() => {});
        return;
      }
      // Replaying a delayed local selection must never synthesize pane input.
      if (!acceptsInput() || replayingSelection) return;
      if (historySelection.active) {
        historySelection.reset();
        term.clearSelection();
        endpointPresentation.cancelSelection();
      }
      const unsuppressedData = imeTextareaFallback.recordXtermData(data);
      if (!unsuppressedData) return;
      const dataAt = performance.now();
      if (!imeCommitGuard.filterXtermData(unsuppressedData, dataAt)) {
        return;
      }
      const shouldSend = imeFallback.recordXtermData(unsuppressedData, dataAt);
      if (!shouldSend) return;
      const terminalId = desiredTerminalRef.current;
      if (!terminalId) return;
      imeKeyEvent.recordXtermData(unsuppressedData);
      const bytes = new TextEncoder().encode(unsuppressedData);
      echoProbe?.sent(unsuppressedData);
      sendBytes(connectionClient, bytes, terminalId).catch(() => {});
    });

    const endpointPresentation: TerminalEndpointPresentation =
      new TerminalEndpointPresentation(
        () => term.hasSelection() || historySelection.active,
        (text, parsed, linksChanged) =>
          term.write(text, () => {
            const echoMs = echoProbe?.presented() ?? null;
            if (echoMs !== null) {
              logLatency("terminal echo", {
                terminal: desiredTerminalRef.current ?? undefined,
                input_to_frame_ms: echoMs,
              });
            }
            parsed();
            if (!terminalEffectDisposed && linksChanged)
              term.refresh(0, term.rows - 1);
          }),
        () => ({ cols: term.cols, rows: term.rows }),
        {
          accepts: (frame) => historySelection.accepts(frame),
          presented: (frame) => historySelection.presented(frame),
          reset: () => {
            historySelection.reset();
            localScroll.reset();
          },
        },
      );
    const historySelection: TerminalHistorySelection =
      new TerminalHistorySelection(term, {
        frame: () => endpointPresentation.displayedFrame,
        scroll: (direction, lines) =>
          connectionClient.call("terminal.scroll", {
            terminal_id: desiredTerminalRef.current,
            direction,
            lines,
            source: "history",
          }),
        changed: (message) =>
          store.notify({ kind: "info", message, autoDismissMs: 8000 }),
      });
    endpointPresentationRef.current = endpointPresentation;
    // The history's tail, read once, scrolls without a server round trip.
    const localScroll = new TerminalLocalScroll({
      fetch: () => {
        const terminalId = desiredTerminalRef.current;
        if (!terminalId || !connectionClient.isCurrent())
          return Promise.resolve("");
        return connectionClient
          .call("terminal.history_rows", { terminal_id: terminalId })
          .then((result) =>
            typeof (result as { text?: unknown })?.text === "string"
              ? (result as { text: string }).text
              : "",
          )
          .catch((error: unknown) => {
            const message = String((error as Error)?.message ?? error);
            // An older server, or a legacy terminal: stop asking.
            if (
              /unknown terminal method|not available|endpoint terminal/.test(
                message,
              )
            )
              return null;
            throw error;
          });
      },
      paint: (ansi) => {
        // Keep the displayed frame in sync so a return to the original
        // viewport writes it again and local rows never use its link token.
        if (!terminalEffectDisposed) endpointPresentation.update(ansi, false);
      },
      visibleText: () => {
        const buffer = term.buffer.active;
        const rows: string[] = [];
        for (let i = 0; i < term.rows; i++)
          rows.push(
            buffer.getLine(buffer.viewportY + i)?.translateToString(true) ?? "",
          );
        return rows;
      },
      now: () => performance.now(),
    });
    const selectionChange = term.onSelectionChange(() => {
      if (
        !endpointPresentation.selectionDrag &&
        !endpointPresentation.writePending &&
        !term.hasSelection()
      )
        historySelection.reset();
      endpointPresentation.flush();
    });
    const selectionResize = term.onResize(() => {
      localScroll.reset();
      invalidateLinks();
      linkReadyRef.current = false;
      latestLinkFrame = undefined;
      setFileLinkMenu(null);
      touchSelection.reset();
      setReviewSelection((current) => (current?.composing ? current : null));
      historySelection.reset();
      if (endpointPresentation.selectionDrag) onSelectionBlur();
      term.clearSelection();
      endpointPresentation.cancelSelection();
    });
    const off = bridge.onTerminal((t) => {
      // A mount owns exactly one connection generation. Drop frames from an
      // inactive connection or a prior terminal attach before touching xterm.
      if (
        !terminalPushMatches(
          terminalIdentity,
          connectionClient,
          desiredTerminalRef.current,
          t,
        )
      ) {
        return;
      }
      const text = b64toText(t.bytes);
      if (text === null) return;
      if (!t.link_frame || t.link_frame !== latestLinkFrame) invalidateLinks();
      linkReadyRef.current = true;
      latestEndpointText =
        typeof t.mouse_reporting === "boolean" ? text : undefined;
      latestLinkFrame = t.link_frame;
      // An explicitly chosen path is a stable action target, even as a TUI repaints.
      attachWatchdogRef.current?.markFrame();
      attachTimeoutCountRef.current = 0;
      setTerminalLoading(false);
      setTerminalAttachError("");
      if (typeof t.mouse_reporting === "boolean") {
        const history = t.history;
        const mouseReporting = t.mouse_reporting;
        const present = () => {
          endpointPresentation.update(
            text,
            mouseReporting,
            { cols: t.width, rows: t.height },
            history,
            t.link_frame,
          );
        };
        if (
          !localScroll.frame(
            history && !t.mouse_reporting ? history : undefined,
            { cols: t.width, rows: t.height },
            present,
          )
        )
          return;
        if (
          history &&
          !t.mouse_reporting &&
          history.top + history.rows < history.total
        )
          localScroll.prefetch();
        term.options.macOptionClickForcesSelection = true;
        present();
      } else {
        endpointPresentation.updateIncremental(text, () => {
          touchSelection.reset();
          historySelection.reset();
          term.clearSelection();
          endpointPresentation.cancelSelection();
          setReviewSelection((current) =>
            current?.composing ? current : null,
          );
          store.notify({
            kind: "info",
            message:
              "Selection display resumed: pending output reached the 1 MiB limit. Captured comments are preserved.",
          });
        });
      }
      focusTerminalSoon("output");
    });
    const offClipboard = bridge.onTerminalClipboard((clipboard) => {
      if (
        !terminalPushMatches(
          terminalIdentity,
          connectionClient,
          desiredTerminalRef.current,
          clipboard,
        )
      ) {
        return;
      }
      const text = decodeTerminalClipboard(clipboard.data);
      if (text !== null && connectionClient.isCurrent()) {
        clipboardProvider.writeText(SYSTEM_CLIPBOARD, text);
      }
    });
    const offClosed = bridge.onTerminalClosed((closed) => {
      if (
        !terminalPushMatches(
          terminalIdentity,
          connectionClient,
          desiredTerminalRef.current,
          closed,
        )
      ) {
        return;
      }
      invalidateLinks();
      linkReadyRef.current = false;
      setFileLinkMenu(null);
      store.setTerminalEndpoint(connectionClient, closed.terminal_id, null);
      // Herdr closes the direct attach when another client takes the
      // terminal over (or its stream dies). Re-attach, but bound takeover
      // wars between two clients so they cannot evict each other forever.
      touchSelection.reset();
      endpointPresentation.reset();
      attachWatchdogRef.current?.cancel();
      attachedRef.current = null;
      attachingRef.current = null;
      if (closed.reason === "terminal_configuration_changed") {
        setAttachRetry((value) => value + 1);
        return;
      }
      const now = Date.now();
      attachEvictionsRef.current = attachEvictionsRef.current.filter(
        (at) => now - at < TERMINAL_EVICTION_WINDOW_MS,
      );
      attachEvictionsRef.current.push(now);
      if (attachEvictionsRef.current.length > TERMINAL_EVICTION_MAX_RETRIES) {
        attachWatchdogRef.current?.cancel();
        setTerminalLoading(false);
        setTerminalAttachError(
          typeof closed.reason === "string" &&
            closed.reason.includes("taken over")
            ? "Terminal stream was taken over by another Roamgate client"
            : "Terminal stream closed by the server",
        );
        return;
      }
      setAttachRetry((value) => value + 1);
    });
    let disposedByConnectionLease = false;
    const unregisterConnectionDisposer = registerTerminalConnectionDisposer(
      terminalIdentity,
      (sendRemoteDetach) => {
        disposedByConnectionLease = true;
        invalidateLinks();
        linkReadyRef.current = false;
        setFileLinkMenu(null);
        const terminalId = attachedRef.current ?? desiredTerminalRef.current;
        if (sendRemoteDetach && terminalId && connectionClient.isCurrent()) {
          void connectionClient
            .call("terminal.detach", { terminal_id: terminalId })
            .catch(() => null);
        }
      },
    );

    const resizeSync = new TerminalResizeSync((size) => {
      const terminalId = attachedRef.current;
      if (!terminalId) return false;
      const relaySize = relayViewportFor(size);
      connectionClient
        .call("terminal.resize", {
          terminal_id: terminalId,
          cols: size.cols,
          rows: size.rows,
          relay_active: relaySize !== null,
          ...(relaySize
            ? { relay_cols: relaySize.cols, relay_rows: relaySize.rows }
            : {}),
        })
        .catch(() => {
          if (
            connectionClient.isCurrent() &&
            attachedRef.current === terminalId
          ) {
            resizeSync.markFailed(size);
          }
        });
      return true;
    });
    resizeSyncRef.current = resizeSync;

    const applyDensity = () => {
      touchSelection.reset();
      closeTerminalInput();
      term.options = terminalDensity(terminalFontScaleRef.current);
      const size = fitVisibleTerminal();
      if (size) resizeSync.sendNow(size);
    };
    window.addEventListener(LAYOUT_CHANGE_EVENT, applyDensity);

    let selectionBounds = container.getBoundingClientRect();
    // Fits only a box of a new size: the observer already batches a frame's
    // changes into one call, and fitting there, before paint, keeps the
    // resize and its repaint in that frame. Under a chat the box still
    // follows the phone's bottom bar, which grows a line at a time as its
    // composer wraps: fitting there reflowed and repainted a terminal nobody
    // sees, and resized the pane, on each of those keystrokes. The terminal
    // fits once the chat leaves it.
    let fitCovered = false;
    let fittedBox: { width: number; height: number } | null = null;
    const fitBox = () => {
      const bounds = container.getBoundingClientRect();
      if (
        bounds.width !== selectionBounds.width ||
        bounds.height !== selectionBounds.height
      ) {
        touchSelection.reset();
        setReviewSelection((current) => (current?.composing ? current : null));
      }
      selectionBounds = bounds;
      fitCovered = chatShownRef.current;
      if (fitCovered) return;
      if (
        fittedBox?.width === bounds.width &&
        fittedBox.height === bounds.height
      )
        return;
      const size = fitVisibleTerminal();
      if (!size) return;
      fittedBox = { width: bounds.width, height: bounds.height };
      resizeSync.schedule(size);
    };
    fitUncoveredRef.current = () => {
      if (fitCovered) fitBox();
    };
    const ro = new ResizeObserver(fitBox);
    ro.observe(container);

    const sendText = (text: string) => {
      if (!acceptsInput()) return;
      const terminalId = desiredTerminalRef.current;
      if (!terminalId) return;
      const bytes = new TextEncoder().encode(text);
      sendBytes(connectionClient, bytes, terminalId).catch(() => {});
    };
    const pasteText = async (
      text: string,
      destinationPaneId: string | null = paneIdRef.current ?? null,
      inputSession = inputSessionRef.current,
      fromDrop = false,
    ) => {
      if (
        !text ||
        !(fromDrop ? acceptsEndpointInput() : acceptsInput()) ||
        inputSession !== inputSessionRef.current ||
        destinationPaneId !== (paneIdRef.current ?? null)
      )
        return false;
      imeCommitGuard.beginIndependentInput();
      if (destinationPaneId) {
        const request = terminalPasteRequest(destinationPaneId, text);
        await connectionClient.call(request.method, request.params);
        return true;
      }
      const activeTerm = termRef.current;
      if (activeTerm) {
        activeTerm.paste(text);
        return true;
      }
      sendText(text);
      return true;
    };
    pasteUploadedPathRef.current = (text, destination) => {
      if (terminalCompositionActive)
        return Promise.reject(new Error("Terminal text composition is active"));
      return pasteText(text, destination, inputSessionRef.current, true);
    };
    const sendMissingImeText = (
      text: string,
      eventTime: number,
      observedAt: number,
    ) => {
      if (imeCommitGuard.consumeSuppressedDuplicate(text, observedAt)) return;
      const shouldSend = imeFallback.recordInput(text, eventTime, observedAt);
      if (!shouldSend) return;
      sendText(text);
    };
    const cancelImeTextareaFallback = () => {
      if (imeTextareaTimer !== null) {
        window.clearTimeout(imeTextareaTimer);
        imeTextareaTimer = null;
      }
      imeTextareaFallback.cancel();
      imeCommitGuard.completeRecoveryCycle();
    };
    const cancelCompositionSettle = () => {
      if (compositionSettleTimer === null) return;
      window.clearTimeout(compositionSettleTimer);
      compositionSettleTimer = null;
    };
    const cancelNativePasteFallback = () => {
      if (nativePasteFallbackTimer === null) return;
      window.clearTimeout(nativePasteFallbackTimer);
      nativePasteFallbackTimer = null;
    };
    const cancelPasteTextareaClear = () => {
      if (pasteTextareaClearTimer === null) return;
      window.clearTimeout(pasteTextareaClearTimer);
      pasteTextareaClearTimer = null;
    };
    const { run: runPasteOperation, dispose: disposePasteOperations } =
      createTerminalPasteRunner(
        () => connectionClient.isCurrent(),
        setPasteLoading,
      );
    const uploadFilesAndInsert = async (
      files: File[],
      upload: (file: File) => Promise<string>,
      insert = preparePathInsertionRef.current(),
      uploadKey?: string,
    ) => {
      const destination = paneIdRef.current;
      if (!destination) return;
      const key =
        uploadKey ??
        terminalComposerDraftKey(
          terminalIdentity.connectionId,
          terminalIdentity.generation,
          destination,
          paneTerminalIdRef.current ?? undefined,
        );
      if (
        terminalComposerSubmissionPending(key) ||
        !beginTerminalComposerUpload(key)
      )
        return;
      const paths: string[] = [];
      try {
        for (const file of files) paths.push(await upload(file));
        await insert(terminalUploadedPathsText(paths));
        paths.length = 0;
      } catch (error) {
        if (paths.length) {
          const retained = terminalUploadedPathsText(paths);
          retainTerminalComposerUploadPaths(key, retained);
          store.notify({
            kind: "error",
            message: "File upload incomplete",
            detail: `Successful paths retained in the original pane's Message draft: ${retained}`,
          });
        }
        throw error;
      } finally {
        finishTerminalComposerUpload(key);
      }
    };
    const pasteImage = async (
      blob: Blob,
      insert = preparePathInsertionRef.current(),
      uploadKey?: string,
    ) => {
      const file =
        blob instanceof File
          ? blob
          : new File([blob], "clipboard-image.png", {
              type: blob.type || "image/png",
            });
      await uploadFilesAndInsert(
        [file],
        (file) => uploadTerminalImage(connectionClient, file),
        insert,
        uploadKey,
      );
    };
    let clipboardPasteInFlight = false;
    const pasteFromBrowserClipboard = async () => {
      if (!acceptsInput() || clipboardPasteInFlight) return;
      const inputSession = inputSessionRef.current;
      clipboardPasteInFlight = true;
      const insertImage = preparePathInsertionRef.current();
      const uploadKey = terminalComposerDraftKey(
        terminalIdentity.connectionId,
        terminalIdentity.generation,
        paneIdRef.current ?? "",
        paneTerminalIdRef.current ?? undefined,
      );
      const destinationPaneId = paneIdRef.current ?? null;
      try {
        await runPasteOperation(async () => {
          if (!navigator.clipboard) {
            throw new Error("browser clipboard API is unavailable");
          }
          if (navigator.clipboard.read) {
            const items = await withTimeout(
              navigator.clipboard.read(),
              CLIPBOARD_READ_TIMEOUT_MS,
              "Clipboard read timed out",
            );
            for (const item of items) {
              const imageType = item.types.find((type) =>
                type.startsWith("image/"),
              );
              if (imageType) {
                const blob = await withTimeout(
                  item.getType(imageType),
                  CLIPBOARD_READ_TIMEOUT_MS,
                  "Clipboard image read timed out",
                );
                await pasteImage(blob, insertImage, uploadKey);
                return;
              }
            }
            for (const item of items) {
              if (item.types.includes("text/plain")) {
                const blob = await withTimeout(
                  item.getType("text/plain"),
                  CLIPBOARD_READ_TIMEOUT_MS,
                  "Clipboard text read timed out",
                );
                const text = await withTimeout(
                  blob.text(),
                  CLIPBOARD_READ_TIMEOUT_MS,
                  "Clipboard text read timed out",
                );
                await pasteText(text, destinationPaneId, inputSession);
                return;
              }
            }
            return;
          }
          const text = await withTimeout(
            navigator.clipboard.readText(),
            CLIPBOARD_READ_TIMEOUT_MS,
            "Clipboard text read timed out",
          );
          await pasteText(text, destinationPaneId, inputSession);
        });
      } finally {
        clipboardPasteInFlight = false;
      }
    };
    const applePlatform = isApplePlatform();
    const appleTouchPlatform = applePlatform && navigator.maxTouchPoints > 0;
    const shouldRecoverCommittedImeInput = (input: InputEvent) =>
      applePlatform &&
      !terminalCompositionActive &&
      isTerminalImeCommittedInputType(input.inputType);

    term.attachCustomKeyEventHandler((e) => {
      if (!acceptsInput()) {
        e.preventDefault();
        e.stopPropagation();
        return false;
      }
      // xterm's capture listener runs before our textarea keydown listener.
      // Its custom handler is the boundary before any synchronous onData.
      if (e.type === "keydown") {
        imeCommitGuard.beginIndependentInput();
        if (applePlatform) imeKeyEvent.begin();
      }
      if (e.type === "keydown" && e.keyCode !== 229) {
        imeTextareaFallback.cancelPending();
      }
      const sequence = terminalShortcutSequence(
        e,
        getShortcutSnapshot().preset.bindings,
      );
      if (sequence) {
        e.preventDefault();
        e.stopPropagation();
        sendText(sequence);
        return false;
      }
      if (e.type === "keydown" && shortcutMatches(e, "terminal.copy")) {
        // Keep native copy on the terminal textarea so Safari's IME focus is
        // not interrupted by the clipboard fallback's temporary readonly input.
        const nativeCopy =
          !e.altKey &&
          !e.shiftKey &&
          (e.key.toLowerCase() === "c" || e.code === "KeyC") &&
          (applePlatform ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey);
        if (nativeCopy) return false;
        e.preventDefault();
        e.stopPropagation();
        const text = trimCopiedLinePadding(
          historySelection.text ?? term.getSelection(),
        );
        if (text) {
          void copyTextFromUserGesture(text).catch((error) => {
            setUploadError(`Copy failed: ${(error as Error).message}`);
          });
        }
        return false;
      }
      if (e.type === "keydown" && shortcutMatches(e, "terminal.paste")) {
        // Native paste events carry clipboard payloads even on insecure LAN URLs.
        // Keep the platform's native gesture; custom combinations use the API.
        const nativePaste =
          !e.altKey &&
          !e.shiftKey &&
          (e.key.toLowerCase() === "v" || e.code === "KeyV") &&
          (applePlatform ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey);
        if (nativePaste) return false;
        e.preventDefault();
        e.stopPropagation();
        pasteFromBrowserClipboard().catch((err) => {
          setUploadError(`Paste failed: ${(err as Error).message}`);
        });
        return false;
      }
      if (e.type === "keydown") {
        for (const [id, direction, amount] of [
          ["terminal.pageUp", "up", "full"],
          ["terminal.pageDown", "down", "full"],
          ["terminal.halfPageUp", "up", "half"],
          ["terminal.halfPageDown", "down", "half"],
        ] as const) {
          if (!shortcutMatches(e, id)) continue;
          e.preventDefault();
          e.stopPropagation();
          scrollPage(direction, amount);
          return false;
        }
      }

      // User-configured terminal actions above take precedence over raw keys.
      // Legacy/shared attachments forward raw PTY bytes and cannot decode
      // this private frontend-to-endpoint disambiguation contract.
      const disambiguatedSequence =
        endpointPresentation.mouseReporting !== undefined
          ? terminalDisambiguatedKeySequence(e, applePlatform)
          : null;
      if (disambiguatedSequence) {
        e.preventDefault();
        e.stopPropagation();
        sendText(disambiguatedSequence);
        return false;
      }
      return true;
    });

    const flushTextareaImeFallback = (
      event: Event,
      final = false,
    ): "pending" | "unhandled" | "handled" => {
      const result = imeTextareaFallback.flush(
        term.textarea?.value ?? "",
        final,
      );
      if (result.status === "handled" && result.text) {
        const observedAt = performance.now();
        const eventAt = terminalImeEventTime(event, observedAt);
        sendMissingImeText(result.text, eventAt, observedAt);
      }
      if (result.status === "handled") {
        imeCommitGuard.completeRecoveryCycle();
      }
      return result.status;
    };
    const scheduleImeTextareaFinal = (event: Event) => {
      if (imeTextareaTimer !== null) window.clearTimeout(imeTextareaTimer);
      imeTextareaTimer = window.setTimeout(() => {
        imeTextareaTimer = null;
        flushTextareaImeFallback(event, true);
        imeTextareaFallback.complete();
        imeCommitGuard.completeRecoveryCycle();
      }, 0);
    };
    const onTerminalKeyDown = (event: KeyboardEvent) => {
      lastTerminalTextareaSnapshot = readTerminalTextareaSnapshot();
      if (
        !applePlatform ||
        event.keyCode !== 229 ||
        terminalCompositionActive
      ) {
        return;
      }
      // Do not trust event.isComposing here. Third-party iOS keyboards can set
      // it without dispatching a real composition lifecycle.
      imeTextareaFallback.begin(lastTerminalTextareaSnapshot.value);
    };
    const onTerminalKeyUp = (event: KeyboardEvent) => {
      imeKeyEvent.end();
      if (!applePlatform || !imeTextareaFallback.hasPending()) return;

      // A keydown reported as 229 can have a keyup reported as 0 or as the
      // concrete key code. Flush the pending cycle regardless of keyup code.
      // If the value is not visible yet, keep it for one final task, matching
      // xterm's upstream fallback.
      flushTextareaImeFallback(event);
      scheduleImeTextareaFinal(event);
    };
    const onTerminalCompositionStart = () => {
      imeCommitGuard.beginIndependentInput();
      imeKeyEvent.end();
      cancelCompositionSettle();
      terminalCompositionActive = true;
      cancelNativePasteFallback();
      cancelPasteTextareaClear();
      pasteTextareaBeforeInput = null;
      pastePaneIdBeforeInput = null;
      lastTerminalTextareaSnapshot = readTerminalTextareaSnapshot();
      compositionStartTextareaValue = lastTerminalTextareaSnapshot.value;
      cancelImeTextareaFallback();
    };
    const onTerminalCompositionEnd = () => {
      lastTerminalTextareaSnapshot = readTerminalTextareaSnapshot();
      // Only arm the guard when the composition actually committed text. A
      // canceled composition leaves no delta, so a stray emission right
      // after Escape can never be captured as a commit.
      imeCommitGuard.endComposition(
        performance.now(),
        terminalImeTextareaDelta(
          compositionStartTextareaValue,
          lastTerminalTextareaSnapshot.value,
        ),
      );
      cancelImeTextareaFallback();
      cancelCompositionSettle();
      // This listener runs after xterm's compositionend listener. Keep fallback
      // disabled until xterm's queued composition finalization has completed.
      compositionSettleTimer = window.setTimeout(() => {
        compositionSettleTimer = null;
        terminalCompositionActive = false;
      }, 0);
    };
    const onTerminalBlur = () => {
      // Desktop window blur retains activeElement for native focus restoration.
      // Explicitly blurring it would discard that target when switching apps.
      closeTerminalInput(shouldAvoidVirtualKeyboard());
      imeCommitGuard.beginIndependentInput();
      imeKeyEvent.end();
      cancelCompositionSettle();
      terminalCompositionActive = false;
      cancelNativePasteFallback();
      cancelPasteTextareaClear();
      pasteTextareaBeforeInput = null;
      pastePaneIdBeforeInput = null;
      lastTerminalTextareaSnapshot = readTerminalTextareaSnapshot();
      cancelImeTextareaFallback();
    };
    const onTerminalBeforeInput = (e: Event) => {
      if (!acceptsInput()) {
        e.preventDefault();
        e.stopImmediatePropagation();
        return;
      }
      // A new native mutation cannot recover the preceding input's duplicate.
      // Do not disarm commit capture: OS replay can also have beforeinput.
      imeCommitGuard.completeRecoveryCycle();
      const input = e as InputEvent;
      if (input.inputType === "insertFromPaste" && !input.isComposing) {
        imeCommitGuard.beginIndependentInput();
        if (!pasteTextareaBeforeInput) {
          pasteTextareaBeforeInput = readTerminalTextareaSnapshot();
          pastePaneIdBeforeInput = paneIdRef.current ?? null;
        }
        return;
      }
      if (shouldRecoverCommittedImeInput(input)) {
        // Some third-party keyboards emit beforeinput/input without a preceding
        // keydown, or emit input before keydown 229. Capture the pre-mutation
        // value here so the input/keyup path can recover arbitrary committed
        // text rather than punctuation only.
        imeTextareaFallback.begin(readTerminalTextareaSnapshot().value);
        scheduleImeTextareaFinal(input);
        return;
      }

      const fallbackText = terminalCompositionActive
        ? null
        : terminalImeFallbackText(input);
      if (!fallbackText || !input.cancelable) return;
      const observedAt = performance.now();
      const eventAt = terminalImeEventTime(input, observedAt);

      // xterm reads IME textarea mutations from a timer. Sending the committed
      // punctuation before that mutation keeps rapid input ordered and avoids
      // relying on the bridge round trip before the next key is processed.
      input.preventDefault();
      input.stopPropagation();
      sendMissingImeText(fallbackText, eventAt, observedAt);
    };
    const handleTerminalTextInput = (e: Event) => {
      const input = e as InputEvent;
      const xtermHandledCurrentInput = imeKeyEvent.consumeInput(input);
      const textareaSnapshot = readTerminalTextareaSnapshot();
      const textareaBeforeInput = lastTerminalTextareaSnapshot;
      const hadPasteSnapshot = pasteTextareaBeforeInput !== null;
      const beforePaste = pasteTextareaBeforeInput ?? textareaBeforeInput;
      const destinationPaneId = hadPasteSnapshot
        ? pastePaneIdBeforeInput
        : (paneIdRef.current ?? null);
      const pastedText = terminalPasteInputText(
        input,
        beforePaste,
        textareaSnapshot.value,
      );
      if (pastedText !== null) {
        cancelNativePasteFallback();
        cancelPasteTextareaClear();
        cancelImeTextareaFallback();
        pasteTextareaBeforeInput = null;
        pastePaneIdBeforeInput = null;
        const textarea = term.textarea;
        if (textarea) {
          // Restore xterm's keydown baseline until its queued 229 timer runs.
          // Clearing immediately makes xterm emit a spurious DEL.
          textarea.value = beforePaste.value;
          textarea.setSelectionRange(
            beforePaste.selectionStart,
            beforePaste.selectionEnd,
          );
          lastTerminalTextareaSnapshot = beforePaste;
          pasteTextareaClearTimer = window.setTimeout(() => {
            pasteTextareaClearTimer = null;
            if (
              term.textarea === textarea &&
              textarea.value === beforePaste.value
            ) {
              textarea.value = "";
              lastTerminalTextareaSnapshot = {
                value: "",
                selectionStart: 0,
                selectionEnd: 0,
              };
            }
          }, 0);
        }
        input.stopPropagation();
        void runPasteOperation(() =>
          pasteText(pastedText, destinationPaneId),
        ).catch((error) => {
          setUploadError(`Text paste failed: ${(error as Error).message}`);
        });
        return;
      }

      lastTerminalTextareaSnapshot = textareaSnapshot;
      if (input.inputType === "insertFromPaste") {
        input.stopPropagation();
        if (nativePasteFallbackTimer === null) {
          pasteTextareaBeforeInput = null;
          pastePaneIdBeforeInput = null;
        }
        return;
      }
      cancelNativePasteFallback();
      cancelPasteTextareaClear();
      pasteTextareaBeforeInput = null;
      pastePaneIdBeforeInput = null;

      if (xtermHandledCurrentInput) {
        // Safari still mutates the helper textarea after xterm handles some
        // printable keys in keypress. Do not replay that same committed text.
        imeTextareaFallback.cancelPending();
        return;
      }

      if (shouldRecoverCommittedImeInput(input)) {
        // beforeinput is not guaranteed on every WebKit keyboard. The previous
        // observed textarea value is the best safe append-only baseline when it
        // is absent; begin() preserves an earlier keydown/beforeinput baseline.
        imeTextareaFallback.begin(textareaBeforeInput.value);
        const flushStatus = flushTextareaImeFallback(input);
        scheduleImeTextareaFinal(input);
        if (flushStatus === "handled") return;
      }

      const fallbackText = terminalCompositionActive
        ? null
        : terminalImeFallbackText(input);
      if (!fallbackText) return;
      const observedAt = performance.now();
      const eventAt = terminalImeEventTime(input, observedAt);
      sendMissingImeText(fallbackText, eventAt, observedAt);
    };
    const onTerminalTextInput = (e: Event) => {
      if (!acceptsInput()) {
        e.stopImmediatePropagation();
        return;
      }
      try {
        handleTerminalTextInput(e);
      } finally {
        // Without beforeinput, xterm has already emitted before this listener.
        // Keep its tombstone through recovery, but never into the next input.
        if (!imeTextareaFallback.hasPending()) {
          imeCommitGuard.completeRecoveryCycle();
        }
      }
    };
    term.textarea?.addEventListener("keydown", onTerminalKeyDown, {
      capture: true,
    });
    term.textarea?.addEventListener("keyup", onTerminalKeyUp, {
      capture: true,
    });
    term.textarea?.addEventListener(
      "compositionstart",
      onTerminalCompositionStart,
      { capture: true },
    );
    term.textarea?.addEventListener("compositionend", onTerminalCompositionEnd);
    term.textarea?.addEventListener("blur", onTerminalBlur, {
      capture: true,
    });
    term.textarea?.addEventListener("beforeinput", onTerminalBeforeInput, {
      capture: true,
    });
    term.textarea?.addEventListener("input", onTerminalTextInput, {
      capture: true,
    });

    const onPaste = async (e: ClipboardEvent) => {
      if (!acceptsInput()) {
        if (container.contains(e.target as Node | null)) {
          e.preventDefault();
          e.stopPropagation();
        }
        return;
      }
      const items = Array.from(e.clipboardData?.items ?? []);
      const files = items
        .filter((it) => it.kind === "file")
        .map((it) => it.getAsFile())
        .filter((file): file is File => file !== null);
      const img = files.length > 0;
      const text = img ? "" : (e.clipboardData?.getData("text/plain") ?? "");
      const active = document.activeElement;
      const target = e.target;
      const isTerminalPaste =
        target === document ||
        container.contains(target as Node | null) ||
        (active ? container.contains(active) : false);
      if (!isTerminalPaste && isEditableElement(target)) return;
      imeCommitGuard.beginIndependentInput();
      const destinationPaneId = paneIdRef.current ?? null;
      if (!img && appleTouchPlatform && isTerminalPaste) {
        cancelImeTextareaFallback();
        cancelNativePasteFallback();
        cancelPasteTextareaClear();
        const beforePaste = readTerminalTextareaSnapshot();
        pasteTextareaBeforeInput = beforePaste;
        pastePaneIdBeforeInput = destinationPaneId;
        lastTerminalTextareaSnapshot = beforePaste;

        // Keep WebKit's native insertion so insertFromPaste can expose the full
        // text, but stop xterm's target listener from consuming truncated
        // ClipboardEvent data and clearing the textarea first.
        e.stopPropagation();
        if (text) {
          nativePasteFallbackTimer = window.setTimeout(() => {
            nativePasteFallbackTimer = null;
            if (pasteTextareaBeforeInput !== beforePaste) return;
            pasteTextareaBeforeInput = null;
            pastePaneIdBeforeInput = null;
            void runPasteOperation(() =>
              pasteText(text, destinationPaneId),
            ).catch((error) => {
              setUploadError(`Text paste failed: ${(error as Error).message}`);
            });
          }, 0);
        }
        return;
      }
      if (!img && !text) return;
      cancelImeTextareaFallback();
      cancelNativePasteFallback();
      cancelPasteTextareaClear();
      pasteTextareaBeforeInput = null;
      pastePaneIdBeforeInput = null;
      e.preventDefault();
      e.stopPropagation();
      try {
        await runPasteOperation(async () => {
          await (img
            ? uploadFilesAndInsert(files, (file) =>
                file.type.startsWith("image/")
                  ? uploadTerminalImage(connectionClient, file)
                  : uploadTerminalFile(connectionClient, file),
              )
            : pasteText(text, destinationPaneId));
        });
      } catch (err) {
        setUploadError(
          `${img ? "Image upload" : "Text paste"} failed: ${(err as Error).message}`,
        );
      }
    };
    container.addEventListener("paste", onPaste);
    document.addEventListener("paste", onPaste, { capture: true });

    const onTerminalDragOver = (e: DragEvent) => {
      if (
        !e.dataTransfer ||
        (!isWorkspacePathDrag(e.dataTransfer) &&
          !isNativeFileDrag(e.dataTransfer))
      )
        return;
      if (!connectionClient.isCurrent() || !isActivePaneRef.current) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = "copy";
    };
    const onTerminalDrop = (e: DragEvent) => {
      if (
        !e.dataTransfer ||
        (!isWorkspacePathDrag(e.dataTransfer) &&
          !isNativeFileDrag(e.dataTransfer))
      )
        return;
      e.preventDefault();
      e.stopPropagation();
      if (!connectionClient.isCurrent() || !isActivePaneRef.current) return;
      const insert = preparePathInsertionRef.current();
      if (isWorkspacePathDrag(e.dataTransfer)) {
        const path = workspacePathFromDrag(e.dataTransfer);
        if (path) void insert(path);
        return;
      }
      const files = filesFromTerminalDrop(e.dataTransfer);
      if (files === "directory") {
        setUploadError("Drop files only; directories are not supported.");
        return;
      }
      if (!files?.length) return;
      void runPasteOperation(() =>
        uploadFilesAndInsert(
          files,
          (file) => uploadTerminalFile(connectionClient, file),
          insert,
        ),
      ).catch((err) => {
        setUploadError(`File upload failed: ${(err as Error).message}`);
      });
    };
    container.addEventListener("dragover", onTerminalDragOver, {
      capture: true,
    });
    container.addEventListener("drop", onTerminalDrop, { capture: true });

    const onCopy = (e: ClipboardEvent) => {
      if (
        (!term.hasSelection() && !historySelection.active) ||
        !e.clipboardData
      )
        return;
      const selectedText =
        historySelection.text ??
        (touchSelection.active
          ? terminalSelectedText(term)
          : term.getSelection());
      if (!selectedText) return;
      e.preventDefault();
      e.stopPropagation();
      e.clipboardData.setData(
        "text/plain",
        trimCopiedLinePadding(selectedText),
      );
    };
    container.addEventListener("copy", onCopy, { capture: true });

    const onClick = (e: MouseEvent) => {
      if (
        !terminalMouseUsesSelection(
          endpointPresentation.mouseReporting,
          e,
          applePlatform,
        )
      )
        return;
      if (!isSafariBrowser() || term.hasSelection()) return;
      term.clearSelection();
      container.ownerDocument.dispatchEvent(
        new MouseEvent("mouseup", {
          bubbles: true,
          cancelable: true,
          view: window,
          button: 0,
          buttons: 0,
          clientX: e.clientX,
          clientY: e.clientY,
          screenX: e.screenX,
          screenY: e.screenY,
        }),
      );
    };
    container.addEventListener("click", onClick);

    // xterm only disarms its document-level drag listeners on mouseup. When
    // the release is lost (released outside the window, or the browser drops
    // the mouseup after the mousedown target was re-rendered mid-gesture),
    // every later move keeps growing the selection without a button pressed.
    // Detect the lost release on the first button-less move and force it.
    const selectionDragGuard = new TerminalSelectionDragGuard();
    let deferredMove: MouseEvent | null = null;
    let deferredUp: MouseEvent | null = null;
    const replayMouse = (target: EventTarget, event: MouseEvent) => {
      // The reporting mode may have changed while parsing. Preserve the
      // original modifiers and add only xterm's local selection escape.
      const forceSelection = term.modes.mouseTrackingMode !== "none";
      target.dispatchEvent(
        new MouseEvent(event.type, {
          bubbles: true,
          cancelable: true,
          view: window,
          button: event.button,
          buttons: event.buttons,
          detail: event.detail,
          clientX: event.clientX,
          clientY: event.clientY,
          screenX: event.screenX,
          screenY: event.screenY,
          ctrlKey: event.ctrlKey,
          metaKey: event.metaKey,
          altKey: event.altKey || (forceSelection && applePlatform),
          shiftKey: event.shiftKey || (forceSelection && !applePlatform),
        }),
      );
    };
    let reviewSelectionDrag = false;
    let lastPointerType = "";
    // WebKit lacks sourceCapabilities. Compatibility mouse events retain the
    // touch pointer type until a genuine mouse pointerdown replaces it.
    const isTouchMouse = (e: MouseEvent) => {
      const capabilities = (
        e as MouseEvent & { sourceCapabilities?: { firesTouchEvents: boolean } }
      ).sourceCapabilities;
      return capabilities?.firesTouchEvents ?? lastPointerType === "touch";
    };
    const onTerminalMouseDown = (e: MouseEvent) => {
      if (replayingSelection) return;
      if (touchSelection.active && !isTouchMouse(e)) touchSelection.reset();
      if (
        (lastPointerType !== "mouse" &&
          window.matchMedia("(pointer: coarse)").matches) ||
        isTouchMouse(e)
      ) {
        e.preventDefault();
        e.stopImmediatePropagation();
        if (!isTouchMouse(e)) closeTerminalInput();
        return;
      }
      // A physical mouse on a hybrid desktop retains normal xterm input.
      inputActiveRef.current = true;
      term.options.disableStdin =
        composerEditingRef.current ||
        touchSelectionRef.current?.active === true;
      if (term.textarea)
        term.textarea.readOnly = term.options.disableStdin === true;
      if (
        !terminalMouseUsesSelection(
          endpointPresentation.mouseReporting,
          e,
          applePlatform,
        )
      )
        return;
      selectionDragGuard.mouseDown(e.button);
      if (e.button !== 0) return;
      reviewSelectionDrag = true;
      setReviewSelection(null);
      historySelection.reset();
      if (
        endpointPresentation.mouseReporting === undefined &&
        !endpointPresentation.writePending
      ) {
        endpointPresentation.selectionDrag = true;
        return;
      }
      const terminalId = desiredTerminalRef.current;
      deferredMove = deferredUp = null;
      if (
        !endpointPresentation.beginSelection(() => {
          if (
            terminalEffectDisposed ||
            !connectionClient.isCurrent() ||
            terminalId !== desiredTerminalRef.current ||
            !(e.target instanceof Node) ||
            !e.target.isConnected
          )
            return;
          replayingSelection = true;
          try {
            replayMouse(e.target, e);
            if (deferredMove)
              replayMouse(container.ownerDocument, deferredMove);
            if (deferredUp) replayMouse(container.ownerDocument, deferredUp);
          } finally {
            replayingSelection = false;
            deferredMove = deferredUp = null;
          }
        })
      ) {
        e.preventDefault();
        e.stopImmediatePropagation();
      }
    };
    const onDeferredMouseMove = (e: MouseEvent) => {
      if (
        !endpointPresentation.selectionPending &&
        historySelection.move(
          e,
          endpointPresentation.selectionDrag && !(e.altKey && !applePlatform),
        )
      ) {
        e.preventDefault();
        e.stopImmediatePropagation();
        return;
      }
      if (!endpointPresentation.selectionPending || deferredUp) return;
      if (e.buttons === 0) {
        // A lost release finalizes at the last held-button move, not this hover.
        deferredUp = new MouseEvent("mouseup", e);
        selectionDragGuard.mouseUp();
      } else {
        deferredMove = e;
      }
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    const offerReviewSelection = (quote: string, x: number, y: number) => {
      const source = store
        .get()
        .panes.find((candidate) => candidate.pane_id === paneIdRef.current);
      if (source && quote.trim() && quote.length <= MAX_QUOTE_LENGTH) {
        setReviewSelection({
          x: Math.max(8, Math.min(x, window.innerWidth - 140)),
          y: Math.max(8, Math.min(y + 8, window.innerHeight - 48)),
          quote,
          title: terminalAnnotationTitle(source),
          paneId: source.pane_id,
          workspaceId: source.workspace_id,
          tabId: source.tab_id,
          terminalId: source.terminal_id,
          composing: false,
        });
      } else setReviewSelection(null);
    };
    let touchMoved = false;
    const touchSelection = new TerminalTouchSelection(term, {
      begin: (activate) => {
        // Even a long press on blank output must not open the keyboard.
        touchMoved = true;
        if (!acceptsEndpointInput() || !isActivePaneRef.current) return;
        closeTerminalInput();
        historySelection.reset();
        if (endpointPresentation.beginSelection(activate)) activate();
      },
      selected: ({ row, col }) => {
        const intent = touchLinkIntentRef.current;
        const state = linkState();
        const current = () =>
          !!state &&
          state === linkState() &&
          touchSelection.active &&
          intent === touchLinkIntentRef.current;
        void linkProvider.resolveTouch(row, col, current).then((target) => {
          if (target && current()) setTouchLink({ ...target, current });
        });
      },
      changed: () => {
        retireTouchLink();
        setTouchHandles(touchSelection.handles);
        if (!touchSelection.active) {
          setReviewSelection((current) =>
            current?.composing ? current : null,
          );
          return;
        }
        term.options.disableStdin = true;
        if (term.textarea) term.textarea.readOnly = true;
        const handle = touchSelection.handles[0];
        offerReviewSelection(
          terminalSelectedText(term),
          handle?.x ?? 8,
          handle?.y ?? 8,
        );
      },
      release: () => endpointPresentation.cancelSelection(),
    });
    touchSelectionRef.current = touchSelection;
    const onTouchSelectionEscape = (event: KeyboardEvent) => {
      if (
        event.key !== "Escape" ||
        !touchSelection.active ||
        (event.target instanceof Element &&
          event.target.closest(".annotation-composer-popover"))
      )
        return;
      event.preventDefault();
      event.stopImmediatePropagation();
      touchSelection.reset();
      setReviewSelection(null);
    };
    document.addEventListener("keydown", onTouchSelectionEscape, true);
    const onDocumentMouseUp = (e: MouseEvent) => {
      if (historySelection.releasingNative) return;
      historySelection.finish();
      if (endpointPresentation.selectionPending) {
        if (deferredUp) return; // the first release froze this gesture
        deferredUp = e;
        selectionDragGuard.mouseUp();
        e.preventDefault();
        e.stopImmediatePropagation();
        return;
      }
      const offerReview =
        reviewSelectionDrag &&
        e.button === 0 &&
        !terminalLinkModifierMatches(e);
      reviewSelectionDrag = false;
      selectionDragGuard.mouseUp();
      endpointPresentation.selectionDrag = false;
      queueMicrotask(() => {
        if (
          offerReview &&
          !terminalEffectDisposed &&
          connectionClient.isCurrent()
        ) {
          offerReviewSelection(
            historySelection.text ?? term.getSelection(),
            e.clientX,
            e.clientY,
          );
        }
        if (!terminalEffectDisposed) endpointPresentation.flush();
      });
    };
    const onNativeMouseDown = (e: MouseEvent) => {
      // A new physical gesture anywhere owns document listeners now. Cancel
      // this deferred replay before a sibling terminal can start an app drag.
      // Synthetic selection replay must not cancel another pane's intent.
      if (!e.isTrusted) return;
      const target = e.target instanceof Element ? e.target : null;
      if (
        !target?.closest(
          ".terminal-annotation-action, .terminal-touch-selection-actions, .terminal-selection-handle, .annotation-composer-popover",
        )
      )
        setReviewSelection(null);
      if (historySelection.active) {
        historySelection.finish();
        selectionDragGuard.reset();
        endpointPresentation.selectionDrag = false;
      }
      if (!endpointPresentation.selectionPending) return;
      deferredMove = deferredUp = null;
      selectionDragGuard.reset();
      endpointPresentation.cancelSelection();
    };
    const onSelectionBlur = () => {
      touchSelection.cancelPending();
      historySelection.finish();
      if (endpointPresentation.selectionPending) {
        deferredMove = deferredUp = null;
        selectionDragGuard.reset();
        endpointPresentation.cancelSelection();
        return;
      }
      if (
        endpointPresentation.mouseReporting === undefined ||
        !endpointPresentation.selectionDrag
      )
        return;
      // End xterm's document listeners too; merely resetting our guard would
      // leave a lost native release extending the selection on later moves.
      container.ownerDocument.dispatchEvent(
        new MouseEvent("mouseup", {
          bubbles: true,
          cancelable: true,
          view: window,
          button: 0,
          buttons: 0,
        }),
      );
    };
    const onDocumentMouseMove = (e: MouseEvent) => {
      if (!selectionDragGuard.mouseMoveNeedsRelease(e.buttons)) return;
      container.ownerDocument.dispatchEvent(
        new MouseEvent("mouseup", {
          bubbles: true,
          cancelable: true,
          view: window,
          button: 0,
          buttons: 0,
          clientX: e.clientX,
          clientY: e.clientY,
          screenX: e.screenX,
          screenY: e.screenY,
        }),
      );
    };
    container.addEventListener("mousedown", onTerminalMouseDown, {
      capture: true,
    });
    window.addEventListener("blur", onSelectionBlur);
    document.addEventListener("mousedown", onNativeMouseDown, {
      capture: true,
    });
    document.addEventListener("mouseup", onDocumentMouseUp, { capture: true });
    document.addEventListener("mousemove", onDeferredMouseMove, {
      capture: true,
    });
    document.addEventListener("mousemove", onDocumentMouseMove);

    const wheelScroll = createWheelScrollBatcher<{
      terminalId: string;
      cell: ReturnType<typeof terminalCellAt>;
    }>((scroll, { terminalId, cell }) => {
      if (terminalEffectDisposed || !connectionClient.isCurrent()) return;
      connectionClient
        .call("terminal.scroll", {
          terminal_id: terminalId,
          ...scroll,
          ...cell,
        })
        .catch(() => {});
    });
    const onWheel = (e: WheelEvent) => {
      if (replayingWheel) return;
      invalidateLinks();
      setFileLinkMenu(null);
      touchSelection.cancelPending();
      if (touchSelection.active) {
        e.preventDefault();
        e.stopImmediatePropagation();
        return;
      }
      const selectionScroll = terminalWheelScroll(
        e.deltaY,
        e.deltaMode,
        term.rows,
      );
      if (
        selectionScroll &&
        historySelection.wheel(selectionScroll.direction, selectionScroll.lines)
      ) {
        e.preventDefault();
        e.stopPropagation();
        return;
      }
      if (endpointPresentation.mouseReporting !== undefined) {
        if (
          term.hasSelection() ||
          endpointPresentation.selectionDrag ||
          composerEditingRef.current
        ) {
          e.preventDefault();
          e.stopPropagation();
          return;
        }
        // Let xterm produce pane-local SGR coordinates and modifiers only on
        // endpoint streams. Legacy AttachScroll routing stays unchanged.
        if (
          endpointPresentation.mouseReporting &&
          term.modes.mouseTrackingMode !== "none"
        ) {
          if (acceptsInput()) return;
          e.preventDefault();
          e.stopImmediatePropagation();
          if (!acceptsEndpointInput()) return;
          // Let xterm encode only this wheel event without authorizing keyboard input.
          const disabled = term.options.disableStdin;
          replayingWheel = true;
          try {
            term.options.disableStdin = false;
            e.target?.dispatchEvent(new WheelEvent("wheel", e));
          } finally {
            term.options.disableStdin = disabled;
            replayingWheel = false;
          }
          return;
        }
      }
      const scroll = terminalWheelScroll(e.deltaY, e.deltaMode, term.rows);
      const terminalId = desiredTerminalRef.current;
      if (
        !scroll ||
        !terminalId ||
        store.terminalScrollReason(
          terminalId,
          endpointPresentation.mouseReporting,
        )
      )
        return;
      if (
        endpointPresentation.mouseReporting === false &&
        !term.hasSelection() &&
        !historySelection.active
      )
        localScroll.scroll(scroll.direction, scroll.lines, {
          cols: term.cols,
          rows: term.rows,
        });
      // The server's view follows, so live frames resume where this shows.
      wheelScroll.add(scroll, {
        terminalId,
        cell: terminalCellAt(term, e),
      });
      e.preventDefault();
      e.stopPropagation();
    };
    container.addEventListener("wheel", onWheel, {
      capture: true,
      passive: false,
    });

    let touchStartX: number | null = null;
    let touchStartY: number | null = null;
    let touchLastY: number | null = null;
    let touchRemainder = 0;
    const onTouchStart = (e: TouchEvent) => {
      lastPointerType = "touch";
      if (e.touches.length !== 1) {
        retireTouchLink();
        touchMoved = true;
        touchSelection.cancelPending();
        if (!touchSelection.active) endpointPresentation.cancelSelection();
        return;
      }
      e.stopPropagation();
      const touch = e.touches[0];
      touchStartX = touch.clientX;
      touchStartY = touch.clientY;
      touchLastY = touch.clientY;
      touchMoved = false;
      touchRemainder = 0;
      touchSelection.start({ x: touch.clientX, y: touch.clientY });
    };
    const onTouchMove = (e: TouchEvent) => {
      if (e.touches.length !== 1 || touchLastY === null) return;
      invalidateLinks();
      setFileLinkMenu(null);
      const touch = e.touches[0];
      touchSelection.move({ x: touch.clientX, y: touch.clientY });
      if (
        touchStartX !== null &&
        touchStartY !== null &&
        Math.hypot(touch.clientX - touchStartX, touch.clientY - touchStartY) >
          TERMINAL_TOUCH_TAP_SLOP_PX
      ) {
        touchMoved = true;
        if (!touchSelection.active) endpointPresentation.cancelSelection();
      }
      // Swiping output uses terminal.scroll independently of keyboard input.
      // Keep Composer's stdin/focus lock, but only selection blocks this gesture.
      if (
        endpointPresentation.mouseReporting !== undefined &&
        (term.hasSelection() || endpointPresentation.selectionDrag)
      ) {
        e.preventDefault();
        e.stopPropagation();
        return;
      }
      const deltaY = touchLastY - touch.clientY;
      touchLastY = touch.clientY;
      touchRemainder += deltaY;

      const lines = Math.trunc(touchRemainder / 24);
      if (lines !== 0) {
        touchRemainder -= lines * 24;
        const terminalId = desiredTerminalRef.current;
        if (
          terminalId &&
          !store.terminalScrollReason(
            terminalId,
            endpointPresentation.mouseReporting,
          )
        ) {
          connectionClient
            .call("terminal.scroll", {
              terminal_id: terminalId,
              direction: lines < 0 ? "up" : "down",
              lines: Math.min(term.rows, Math.abs(lines)),
              source: "wheel",
              ...terminalCellAtPoint(term, touch.clientX, touch.clientY),
            })
            .catch(() => {});
        }
      }

      e.preventDefault();
      e.stopPropagation();
    };
    const onTouchEnd = (e: TouchEvent) => {
      touchSelection.cancelPending();
      if (!touchSelection.active) endpointPresentation.cancelSelection();
      const inputAction = terminalTouchInputAction(
        touchStartX !== null && touchStartY !== null,
        touchMoved,
        composerModeRef.current === "direct",
        inputActiveRef.current,
        touchSelection.active,
      );
      touchStartX = null;
      touchStartY = null;
      touchLastY = null;
      touchMoved = false;
      touchRemainder = 0;
      // Cancel compatibility mouse events before xterm can focus or report them.
      e.preventDefault();
      e.stopImmediatePropagation();
      if (inputAction === "focus") focusTerminalInputRef.current();
      else if (inputAction === "dismiss") closeTerminalInput();
    };
    const onTouchCancel = () => {
      retireTouchLink();
      touchSelection.cancelPending();
      if (!touchSelection.active) endpointPresentation.cancelSelection();
      touchStartX = null;
      touchStartY = null;
      touchLastY = null;
      touchMoved = false;
      touchRemainder = 0;
    };
    const onDocumentPointerDown = (e: PointerEvent) => {
      if (e.pointerType) lastPointerType = e.pointerType;
      const targetInsideTerminal =
        e.target instanceof Node && container.contains(e.target);
      if (
        !targetInsideTerminal &&
        !(
          e.target instanceof Element &&
          e.target.closest(
            ".terminal-touch-selection-ui, .annotation-composer-popover",
          )
        )
      ) {
        touchSelection.cancelPending();
        if (touchSelection.active) {
          touchSelection.reset();
          setReviewSelection((current) =>
            current?.composing ? current : null,
          );
        }
      }
      // Folding/dragging controls or panning their compact row must not
      // dismiss Direct input. A compact navigation click blurs in the row.
      if (
        e.target instanceof Element &&
        e.target.closest(
          ".mobile-controls-toggle, .app[data-mobile-controls-compact] .mobile-controls-stack",
        )
      )
        return;
      if (
        composerModeRef.current === "direct" &&
        e.target instanceof Element &&
        e.target.closest(
          ".terminal-composer, .terminal-mobile-keys, .terminal-mobile-side-shortcuts",
        )
      )
        return;
      if (
        !terminalPointerShouldBlurInput(
          shouldAvoidVirtualKeyboard(),
          isEditableElement(e.target),
          targetInsideTerminal,
        )
      )
        return;
      term.textarea?.blur();
    };
    const onTerminalFocus = () => {
      if (touchSelection.active) {
        term.blur();
        return;
      }
      if (!shouldAvoidVirtualKeyboard() || inputActiveRef.current) return;
      // Fine-mouse/physical-keyboard focus restoration also works in a narrow layout.
      if (
        lastPointerType === "mouse" ||
        (!window.matchMedia("(any-pointer: coarse)").matches &&
          lastPointerType !== "touch")
      ) {
        inputActiveRef.current = true;
        term.options.disableStdin =
          composerEditingRef.current ||
          touchSelectionRef.current?.active === true;
        if (term.textarea)
          term.textarea.readOnly = term.options.disableStdin === true;
      } else {
        term.blur();
      }
    };
    const blockMobileMouse = (e: MouseEvent) => {
      if (
        (lastPointerType === "mouse" ||
          !window.matchMedia("(pointer: coarse)").matches) &&
        !isTouchMouse(e)
      )
        return;
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    term.textarea?.addEventListener("focus", onTerminalFocus);
    for (const event of [
      "mouseup",
      "click",
      "dblclick",
      "contextmenu",
    ] as const)
      container.addEventListener(event, blockMobileMouse, true);
    container.addEventListener("touchstart", onTouchStart, {
      capture: true,
      passive: true,
    });
    container.addEventListener("touchmove", onTouchMove, {
      capture: true,
      passive: false,
    });
    container.addEventListener("touchend", onTouchEnd, {
      capture: true,
      passive: false,
    });
    container.addEventListener("touchcancel", onTouchCancel, { capture: true });
    document.addEventListener("pointerdown", onDocumentPointerDown, {
      capture: true,
    });

    return () => {
      touchSelection.cancelPending();
      document.removeEventListener("keydown", onTouchSelectionEscape, true);
      touchSelectionRef.current = null;
      terminalEffectDisposed = true;
      term.textarea?.removeEventListener("focus", onTerminalFocus);
      for (const event of [
        "mouseup",
        "click",
        "dblclick",
        "contextmenu",
      ] as const)
        container.removeEventListener(event, blockMobileMouse, true);
      off();
      selectionChange.dispose();
      selectionResize.dispose();
      endpointPresentation.dispose();
      endpointPresentationRef.current = null;
      offClipboard();
      offClosed();
      unregisterConnectionDisposer();
      window.removeEventListener(LAYOUT_CHANGE_EVENT, applyDensity);
      ro.disconnect();
      fitUncoveredRef.current = null;
      resizeSync.dispose();
      resizeSyncRef.current = null;
      attachWatchdogRef.current?.cancel();
      cancelImeTextareaFallback();
      cancelCompositionSettle();
      cancelNativePasteFallback();
      cancelPasteTextareaClear();
      disposePasteOperations();
      pasteUploadedPathRef.current = null;
      term.textarea?.removeEventListener("keydown", onTerminalKeyDown, {
        capture: true,
      });
      term.textarea?.removeEventListener("keyup", onTerminalKeyUp, {
        capture: true,
      });
      term.textarea?.removeEventListener(
        "compositionstart",
        onTerminalCompositionStart,
        { capture: true },
      );
      term.textarea?.removeEventListener(
        "compositionend",
        onTerminalCompositionEnd,
      );
      term.textarea?.removeEventListener("blur", onTerminalBlur, {
        capture: true,
      });
      term.textarea?.removeEventListener("input", onTerminalTextInput, {
        capture: true,
      });
      term.textarea?.removeEventListener("beforeinput", onTerminalBeforeInput, {
        capture: true,
      });
      container.removeEventListener("paste", onPaste);
      document.removeEventListener("paste", onPaste, { capture: true });
      container.removeEventListener("dragover", onTerminalDragOver, {
        capture: true,
      });
      container.removeEventListener("drop", onTerminalDrop, { capture: true });
      container.removeEventListener("copy", onCopy, { capture: true });
      container.removeEventListener("click", onClick);
      container.removeEventListener("mousedown", onTerminalMouseDown, {
        capture: true,
      });
      window.removeEventListener("blur", onSelectionBlur);
      document.removeEventListener("mousedown", onNativeMouseDown, {
        capture: true,
      });
      document.removeEventListener("mouseup", onDocumentMouseUp, {
        capture: true,
      });
      document.removeEventListener("mousemove", onDeferredMouseMove, {
        capture: true,
      });
      document.removeEventListener("mousemove", onDocumentMouseMove);
      container.removeEventListener("wheel", onWheel, { capture: true });
      container.removeEventListener("touchstart", onTouchStart, {
        capture: true,
      });
      container.removeEventListener("touchmove", onTouchMove, {
        capture: true,
      });
      container.removeEventListener("touchend", onTouchEnd, { capture: true });
      container.removeEventListener("touchcancel", onTouchCancel, {
        capture: true,
      });
      document.removeEventListener("pointerdown", onDocumentPointerDown, {
        capture: true,
      });
      imeFallback.dispose();
      imeCommitGuard.dispose();
      linkRender.dispose();
      linkProvider.dispose();
      const terminalId = attachedRef.current ?? desiredTerminalRef.current;
      if (
        terminalId &&
        !disposedByConnectionLease &&
        connectionClient.isCurrent()
      ) {
        void connectionClient
          .call("terminal.detach", { terminal_id: terminalId })
          .catch(() => null);
      }
      compositionRepair.dispose();
      wheelScroll.cancel();
      localScroll.reset();
      if (linkRefreshFrame !== null) cancelAnimationFrame(linkRefreshFrame);
      renderer?.dispose();
      term.dispose();
      termRef.current = null;
      setTermInstance(null);
      fitRef.current = null;
      attachedRef.current = null;
      attachingRef.current = null;
      desiredTerminalRef.current = null;
      renderedTerminalRef.current = null;
    };
  }, [
    closeTerminalInput,
    connectionClient,
    container,
    fitVisibleTerminal,
    focusTerminalSoon,
    openPathInInspector,
    relayViewportFor,
    resolveTerminalFilePaths,
    scrollPage,
    takeHttpLink,
    terminalIdentity,
  ]);

  // attach / re-attach when the rendered pane changes
  useEffect(() => {
    if (!connectionClient.isCurrent()) return;
    const term = termInstance;
    const paneTerminalId = pane?.terminal_id ?? null;
    if (
      desiredTerminalRef.current !== paneTerminalId ||
      s.status !== "connected"
    ) {
      endpointPresentationRef.current?.reset(
        desiredTerminalRef.current !== paneTerminalId,
      );
    }
    if (terminalAttachEpochRef.current !== s.terminalAttachEpoch) {
      endpointPresentationRef.current?.reset();
      terminalAttachEpochRef.current = s.terminalAttachEpoch;
      attachedRef.current = null;
      attachingRef.current = null;
      attachTimeoutCountRef.current = 0;
      attachTimeoutTerminalRef.current = null;
      attachWatchdogRef.current?.cancel();
    }
    if (!paneTerminalId) {
      desiredTerminalRef.current = null;
      attachWatchdogRef.current?.cancel();
      setTerminalLoading(false);
      setTerminalAttachError("");
      return;
    }
    desiredTerminalRef.current = paneTerminalId;
    if (s.status !== "connected") {
      attachedRef.current = null;
      attachingRef.current = null;
      attachWatchdogRef.current?.cancel();
      setTerminalLoading(false);
      setTerminalAttachError("");
      return;
    }
    if (!term) return;
    focusTerminalSoon();
    if (attachedRef.current === paneTerminalId) return;
    if (attachingRef.current === paneTerminalId) return;
    const terminalId = paneTerminalId;
    const staleTerminalIds = [attachedRef.current, attachingRef.current].filter(
      (id, index, ids): id is string =>
        !!id && id !== terminalId && ids.indexOf(id) === index,
    );
    for (const staleTerminalId of staleTerminalIds) {
      void connectionClient
        .call("terminal.detach", { terminal_id: staleTerminalId })
        .catch(() => null);
    }
    if (staleTerminalIds.length > 0) {
      attachedRef.current = null;
      attachingRef.current = null;
    }
    // An attach carries this viewport and resizes the terminal for every
    // other viewer. A hidden page can still reconnect (iOS resumes a Home
    // Screen app in the background, a backgrounded tab's socket drops), so
    // defer the attach until the page is shown; the visibility recovery below
    // retries the desired terminal when it is neither attached nor attaching.
    if (document.visibilityState === "hidden") return;
    if (attachTimeoutTerminalRef.current !== terminalId) {
      attachTimeoutTerminalRef.current = terminalId;
      attachTimeoutCountRef.current = 0;
    }
    attachingRef.current = terminalId;
    setTerminalLoading(true);
    setTerminalAttachError("");
    const attachAttempt = attachWatchdogRef.current!.begin();
    const fitSize = fitVisibleTerminal();
    const cols = fitSize?.cols ?? term.cols;
    const rows = fitSize?.rows ?? term.rows;
    const relaySize = relayViewportFor({ cols, rows });
    const surfaceSize = terminalEndpointViewportSize(
      { cols, rows },
      paneLayoutRef.current?.tab_id === paneTabIdRef.current
        ? paneLayoutRef.current
        : null,
      paneIdRef.current,
    );
    // Keep the current buffer when re-attaching the same terminal (watchdog
    // retry, reconnect): the server repaints a full frame anyway, and keeping
    // the buffer avoids a blank flash plus losing local scrollback.
    if (renderedTerminalRef.current !== terminalId) {
      term.reset();
      renderedTerminalRef.current = terminalId;
    }
    resizeSyncRef.current?.markAttached({ cols, rows });
    store.setTerminalEndpoint(connectionClient, terminalId, null);
    const attachStartedAt = performance.now();
    connectionClient
      .call("terminal.attach", {
        terminal_id: terminalId,
        cols,
        rows,
        ...(surfaceSize
          ? { surface_cols: surfaceSize.cols, surface_rows: surfaceSize.rows }
          : {}),
        relay_active: relaySize !== null,
        ...(relaySize
          ? { relay_cols: relaySize.cols, relay_rows: relaySize.rows }
          : {}),
      })
      .then(
        (result) => {
          if (
            !connectionClient.isCurrent() ||
            !attachWatchdogRef.current?.isCurrent(attachAttempt)
          )
            return;
          if (desiredTerminalRef.current === terminalId)
            store.setTerminalEndpoint(
              connectionClient,
              terminalId,
              result?.endpoint,
            );
          if (attachingRef.current === terminalId) attachingRef.current = null;
          if (desiredTerminalRef.current === terminalId) {
            attachedRef.current = terminalId;
            // Attaching a split focuses it in Herdr, even in the background.
            // Restore the current selection after each completed attach; use
            // current state so a late response cannot revive an old selection.
            // Herdr keeps one focus per tab: restore this pane's own tab.
            const current = store.get();
            const selectedPaneId = activePaneIdForSnapshot(
              scopedPaneState(current, paneScopeRef.current),
            );
            focusTerminalEndpoint(
              connectionClient,
              paneInSnapshot(current, selectedPaneId)?.terminal_id,
            );
            focusTerminalSoon();
            // Resizes observed while the attach was in flight are dropped by
            // the sync's send guard; push the settled size now (deduped).
            const settledSize = fitVisibleTerminal();
            if (settledSize) resizeSyncRef.current?.sendNow(settledSize);
            const watchdogMs = terminalAttachWatchdogMs(
              performance.now() - attachStartedAt,
            );
            attachWatchdogRef.current?.arm(attachAttempt, watchdogMs, () => {
              if (
                !connectionClient.isCurrent() ||
                desiredTerminalRef.current !== terminalId
              ) {
                return;
              }
              attachTimeoutCountRef.current += 1;
              logLatency("attach watchdog fired", {
                terminal: terminalId,
                watchdog_ms: watchdogMs,
                consecutive: attachTimeoutCountRef.current,
              });
              attachedRef.current = null;
              attachingRef.current = null;
              void connectionClient
                .call("terminal.detach", { terminal_id: terminalId })
                .catch(() => null);
              if (attachTimeoutCountRef.current > 2) {
                setTerminalLoading(false);
                // Repeated attaches produced no frames right after a
                // foreground resume: the session is wedged in a way in-place
                // recovery cannot fix (silently killed socket, wedged
                // stream). Reload once, rate-limited, replicating the
                // manual refresh that restores the terminal.
                const now = Date.now();
                if (
                  shouldReloadTerminalAfterResume({
                    now,
                    resumedAt: resumedAtRef.current,
                    lastReloadAt: readTerminalRecoveryReloadAt(),
                  })
                ) {
                  writeTerminalRecoveryReloadAt(now);
                  window.location.reload();
                  return;
                }
                setTerminalAttachError(
                  "Terminal stopped receiving frames. Reload the app to reconnect.",
                );
                return;
              }
              setAttachRetry((value) => value + 1);
            });
          }
        },
        (e) => {
          if (
            !connectionClient.isCurrent() ||
            !attachWatchdogRef.current?.isCurrent(attachAttempt)
          )
            return;
          attachWatchdogRef.current?.cancel(attachAttempt);
          if (attachingRef.current === terminalId) attachingRef.current = null;
          if (desiredTerminalRef.current === terminalId) {
            attachedRef.current = null;
            setTerminalLoading(false);
            setTerminalAttachError(e instanceof Error ? e.message : String(e));
          }
          console.error("[term] attach failed", e);
        },
      );
  }, [
    container,
    fitVisibleTerminal,
    focusTerminalSoon,
    pane?.terminal_id,
    relayViewportFor,
    s.status,
    s.terminalAttachEpoch,
    attachRetry,
    connectionClient,
    termInstance,
  ]);

  useEffect(() => {
    terminalFontScaleRef.current = terminalFontScale;
    if (!termInstance) return;
    // Font geometry invalidates hit targets, not the current input session.
    linkRevisionRef.current++;
    termInstance.refresh(0, termInstance.rows - 1);
    setFileLinkMenu(null);
    setWorkspaceDirectory(null);
    touchSelectionRef.current?.reset();
    termInstance.options = terminalDensity(terminalFontScale);
    const size = fitVisibleTerminal();
    if (size) resizeSyncRef.current?.sendNow(size);
  }, [terminalFontScale, termInstance, fitVisibleTerminal]);

  useEffect(() => {
    terminalFontFamilyRef.current = terminalFontFamily;
    if (!termInstance) return;
    termInstance.options.fontFamily = terminalFontFamily;
    const size = fitVisibleTerminal();
    if (size) resizeSyncRef.current?.sendNow(size);
  }, [terminalFontFamily, termInstance, fitVisibleTerminal]);

  useEffect(() => {
    terminalThemeRef.current = terminalTheme;
    if (termInstance) applyTerminalTheme(termInstance, terminalTheme);
  }, [terminalTheme, termInstance]);

  useEffect(() => {
    optionAsMetaRef.current = optionAsMeta;
    if (termInstance) termInstance.options.macOptionIsMeta = optionAsMeta;
  }, [optionAsMeta, termInstance]);

  // Mobile browsers freeze the page while hidden: the socket can die
  // silently, rendering pauses, and composited content may come back blank.
  // On return, force a repaint and re-arm a stuck attach so the terminal
  // recovers without a full-page reload. A dead socket is handled by the
  // store-level probe, which flips the status and re-arms the attach epoch.
  useEffect(() => {
    if (typeof document === "undefined") return;
    const recoverTerminal = (fromResume: boolean) => {
      if (document.visibilityState !== "visible") return;
      if (fromResume) {
        // Arm the last-resort reload only after a genuinely long suspension
        // (mobile lock screen, app backgrounding). Desktop tab switches
        // fire visibilitychange too; a measured short one keeps the cheap
        // recovery below but never arms an automatic reload.
        const now = Date.now();
        const hiddenAt = hiddenAtRef.current;
        hiddenAtRef.current = null;
        if (shouldArmTerminalRecoveryResume({ now, hiddenAt })) {
          resumedAtRef.current = now;
        }
      }
      attachTimeoutCountRef.current = 0;
      const term = termRef.current;
      if (term) {
        try {
          term.refresh(0, term.rows - 1);
        } catch {
          // The attach recovery below still applies.
        }
      }
      const desiredTerminalId = desiredTerminalRef.current;
      if (!desiredTerminalId) return;
      if (store.get().status !== "connected") return;
      // A live attach keeps streaming on its own; only a terminal that lost
      // its attach (watchdog give-up, failed attach) or whose attach was
      // deferred while hidden needs a nudge.
      if (
        attachedRef.current === desiredTerminalId ||
        attachingRef.current === desiredTerminalId
      )
        return;
      setAttachRetry((value) => value + 1);
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === "hidden") {
        hiddenAtRef.current = Date.now();
        return;
      }
      recoverTerminal(true);
    };
    const onForegroundEvent = () => recoverTerminal(false);
    document.addEventListener("visibilitychange", onVisibilityChange);
    window.addEventListener("pageshow", onForegroundEvent);
    window.addEventListener("focus", onForegroundEvent);
    return () => {
      document.removeEventListener("visibilitychange", onVisibilityChange);
      window.removeEventListener("pageshow", onForegroundEvent);
      window.removeEventListener("focus", onForegroundEvent);
    };
  }, []);

  const submitTerminalComposer = async (text: string, submit: boolean) => {
    const targetPaneId = paneIdRef.current;
    if (!targetPaneId) throw new Error("No active pane");
    // The agent running there now, not when the draft was started.
    const agent = store
      .get()
      .panes.find((candidate) => candidate.pane_id === targetPaneId)?.agent;
    await sendTerminalComposerText(
      connectionClient,
      { paneId: targetPaneId, agent },
      text,
      submit,
    );
  };
  const uploadComposerImage = (file: File) =>
    uploadTerminalImage(connectionClient, file);
  const uploadComposerFile = (file: File) =>
    uploadTerminalFile(connectionClient, file);
  const notifyComposerError = (message: string) => {
    store.notify({
      kind: "error",
      message: "Terminal composer failed",
      detail: message,
    });
  };
  const mobileShortcutReason = (shortcut: MobileTerminalShortcut) => {
    const execution = mobileTerminalShortcutExecution(shortcut.action);
    if (execution?.type === "scroll" && pane?.terminal_id)
      return store.terminalScrollReason(pane.terminal_id);
    if (
      execution?.type === "input" &&
      endpointPresentationRef.current?.mouseReporting === undefined &&
      !mobileTerminalShortcutExecution(shortcut.action, false)
    )
      return "This key combination requires an endpoint terminal.";
    return null;
  };
  const runMobileShortcut = (shortcut: MobileTerminalShortcut) => {
    const execution = mobileTerminalShortcutExecution(
      shortcut.action,
      endpointPresentationRef.current?.mouseReporting !== undefined,
    );
    if (!execution) return;
    if (execution.type === "scroll") {
      scrollPage(execution.direction, execution.amount);
    } else {
      sendControl(execution.bytes);
    }
  };
  const hasMobileShortcuts = mobileShortcuts.some((row) =>
    row.some((shortcut) => shortcut !== null),
  );
  const hasMobileSideShortcuts = mobileSideShortcuts.some(
    (shortcut) => shortcut !== null,
  );
  const mobileShortcutColumns = Math.max(
    1,
    ...mobileShortcuts.map((row) => row.length),
  );
  const composerShortcutsVisible =
    composerOpen && visible && hasMobileShortcuts && composerShortcutsOpen;
  useLayoutEffect(() => {
    if (composerShortcutsVisible) setMobileKeysOpen(false);
  }, [composerShortcutsVisible]);

  const createWorkspaceDialog = (
    <CreateWorkspaceDialog
      open={workspaceDirectory !== null}
      initialCwd={workspaceDirectory ?? ""}
      initialName={directoryPreviewName(workspaceDirectory ?? "")}
      onClose={() => setWorkspaceDirectory(null)}
    />
  );

  if (!pane) {
    return (
      <>
        <div className="terminal-empty">
          <HerdrSetupCard
            key={connectionScopeKey}
            enabled={
              !s.connectionPaused &&
              s.activeConnectionId === s.defaultConnectionId
            }
          >
            {s.error ? (
              <div className="terminal-empty-stack" role="alert">
                <span>{s.error}</span>
                <button type="button" onClick={() => void store.refresh()}>
                  Retry
                </button>
              </div>
            ) : s.navigationLoading ? (
              // Stay blank for the grace window rather than falling through to
              // the prompt below, which would read as "nothing is happening".
              navigationLoadingSpinner ? (
                <div
                  className="terminal-loading"
                  role="status"
                  aria-live="polite"
                >
                  <span className="terminal-loading-dot" />
                  <span>Loading terminal</span>
                </div>
              ) : null
            ) : s.status === "connected" &&
              !s.connectionPaused &&
              paneScope === "main" ? (
              <div className="terminal-empty-stack terminal-start">
                <SquareTerminal
                  size={34}
                  strokeWidth={1.5}
                  aria-hidden="true"
                />
                <h2>
                  {s.hasWorkspaces
                    ? "Resume a session"
                    : "Open your first terminal"}
                </h2>
                <p>
                  {s.hasWorkspaces
                    ? "Select a workspace to open its terminal."
                    : "Create a workspace to start a shell in your project folder."}
                </p>
                {s.hasWorkspaces ? (
                  <button type="button" onClick={openWorkspaceList}>
                    Choose workspace
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick={() => setWorkspaceDirectory("")}
                  >
                    New workspace
                  </button>
                )}
              </div>
            ) : (
              <span className="muted">
                Select a workspace or agent to open its terminal.
              </span>
            )}
          </HerdrSetupCard>
        </div>
        {createWorkspaceDialog}
        <MessageDialog
          open={!!uploadError}
          title="Upload Failed"
          message={uploadError}
          onClose={() => setUploadError("")}
        />
      </>
    );
  }

  const paneDirectory = pane.foreground_cwd || pane.cwd;
  const composerDraftKey = terminalComposerDraftKey(
    s.activeConnectionId,
    s.connectionGeneration,
    pane.pane_id,
    pane.terminal_id,
  );
  const composerDraftWarning = terminalComposerCloseWarning(
    terminalComposerDraftPaneIds(s.activeConnectionId, s.connectionGeneration, [
      pane.pane_id,
    ]).length,
  );

  const terminalComposer = (
    <TerminalComposer
      key={composerDraftKey}
      draftKey={composerDraftKey}
      paneId={pane.pane_id}
      workspaceId={pane.workspace_id}
      tabId={pane.tab_id}
      terminalId={pane.terminal_id}
      open={composerOpen}
      accessoriesVisible={visible || agentHistoryOpen}
      reserved={visible && touchHandles.length > 0}
      agent={pane.agent}
      submitWarning={
        agentHistoryOpen
          ? agentPromptWarning(pane.agent, pane.agent_status)
          : null
      }
      submitWarningKey={JSON.stringify([
        agentHistoryOpen,
        pane.agent,
        agentStateKind(pane.agent_status),
        pane.state_change_seq,
      ])}
      mode={composerMode}
      onModeChange={(mode, remember) => {
        if (!connectionClient.isCurrent() || !isActivePaneRef.current) return;
        if (remember) rememberTerminalInputMode(mode);
        if (!composerOpen) pendingExplicitModeRef.current = mode;
        if (!agentHistoryOpen || mode === "direct")
          onActivateTerminalSurface?.();
        composerModeRef.current = mode;
        composerEditingRef.current = mode === "composer";
        closeTerminalInput();
        setComposerMode(mode);
        setComposerOpen(true);
      }}
      onFocusDirect={focusTerminalInput}
      directDisabled={directDisabled}
      shortcutRows={mobileShortcuts}
      onRunShortcut={runMobileShortcut}
      shortcutDisabledReason={mobileShortcutReason}
      onShortcutsVisibleChange={setComposerShortcutsOpen}
      onClose={() => setComposerOpen(false)}
      onSubmit={submitTerminalComposer}
      onPreparePathInsertion={preparePathInsertion}
      onUploadImage={uploadComposerImage}
      onUploadFile={uploadComposerFile}
      onError={notifyComposerError}
    />
  );

  return (
    <>
      {fileLinkMenu
        ? createPortal(
            <TerminalFileLinkMenu
              state={fileLinkMenu}
              client={connectionClient}
              onClose={() => setFileLinkMenu(null)}
              onPreview={openPathInInspector}
              onWorkspace={setWorkspaceDirectory}
            />,
            document.body,
          )
        : null}
      {createWorkspaceDialog}
      {reviewSelection &&
      !reviewSelection.composing &&
      touchHandles.length === 0
        ? createPortal(
            <button
              type="button"
              className="terminal-annotation-action"
              style={{ left: reviewSelection.x, top: reviewSelection.y }}
              onMouseDown={(event) => event.preventDefault()}
              onKeyDown={(event) => {
                if (event.key === "Escape") {
                  event.preventDefault();
                  setReviewSelection(null);
                  termRef.current?.focus();
                }
              }}
              onClick={() =>
                setReviewSelection((current) =>
                  current ? { ...current, composing: true } : null,
                )
              }
            >
              Add comment
            </button>,
            document.body,
          )
        : null}
      {touchHandles.length > 0 && !reviewSelection?.composing
        ? createPortal(
            <div className="terminal-touch-selection-ui">
              <div
                className="terminal-touch-selection-actions"
                style={{
                  top:
                    Math.max(...touchHandles.map((handle) => handle.y)) + 80 <
                    window.innerHeight
                      ? Math.max(...touchHandles.map((handle) => handle.y)) + 28
                      : Math.max(
                          8,
                          Math.min(...touchHandles.map((handle) => handle.y)) -
                            76,
                        ),
                }}
                role="group"
                aria-label="Selected terminal output"
              >
                <button
                  type="button"
                  onPointerDown={(event) => event.preventDefault()}
                  onClick={() => {
                    const text = termRef.current
                      ? terminalSelectedText(termRef.current)
                      : "";
                    if (text)
                      void copyTextFromUserGesture(text).catch((error) =>
                        setUploadError(
                          `Copy failed: ${(error as Error).message}`,
                        ),
                      );
                  }}
                >
                  Copy
                </button>
                <button
                  type="button"
                  disabled={!reviewSelection}
                  onPointerDown={(event) => event.preventDefault()}
                  onClick={() => {
                    closeTerminalInput();
                    setReviewSelection((current) =>
                      current ? { ...current, composing: true } : null,
                    );
                  }}
                >
                  Add comment
                </button>
                <button
                  type="button"
                  onClick={() => {
                    touchSelectionRef.current?.reset();
                    setReviewSelection(null);
                  }}
                >
                  Done
                </button>
                {touchLink ? (
                  <button
                    type="button"
                    onPointerDown={(event) => event.preventDefault()}
                    onClick={(event) => {
                      if (!touchLink.current()) {
                        setTouchLink(null);
                        return;
                      }
                      if (touchLink.kind === "url") {
                        window.open(
                          touchLink.value,
                          "_blank",
                          "noopener,noreferrer",
                        );
                      } else {
                        const workspaceId = previewWorkspaceIdRef.current;
                        if (workspaceId)
                          setFileLinkMenu({
                            path: touchLink.value,
                            workspaceId,
                            x: event.clientX,
                            y: event.clientY,
                          });
                      }
                      touchSelectionRef.current?.reset();
                    }}
                  >
                    {touchLink.kind === "url" ? "Open link" : "File actions"}
                  </button>
                ) : null}
              </div>
              {touchHandles.map((handle) => (
                <button
                  key={handle.index}
                  type="button"
                  className="terminal-selection-handle"
                  aria-label={handle.label}
                  style={{
                    left: Math.max(
                      22,
                      Math.min(handle.x, window.innerWidth - 22),
                    ),
                    top: Math.max(
                      22,
                      Math.min(handle.y, window.innerHeight - 22),
                    ),
                  }}
                  onPointerDown={(event) => {
                    event.preventDefault();
                    if (!event.isPrimary) return;
                    touchLinkIntentRef.current++;
                    setTouchLink(null);
                    touchHandleOffsetRef.current = {
                      x: event.clientX - handle.x,
                      y: event.clientY - handle.cellY,
                    };
                    event.currentTarget.setPointerCapture(event.pointerId);
                  }}
                  onPointerMove={(event) => {
                    if (event.currentTarget.hasPointerCapture(event.pointerId))
                      touchSelectionRef.current?.drag(handle.index, {
                        x: event.clientX - touchHandleOffsetRef.current.x,
                        y: event.clientY - touchHandleOffsetRef.current.y,
                      });
                  }}
                  onPointerUp={(event) => {
                    event.preventDefault();
                    if (event.currentTarget.hasPointerCapture(event.pointerId))
                      event.currentTarget.releasePointerCapture(
                        event.pointerId,
                      );
                  }}
                  onKeyDown={(event) => {
                    const delta = {
                      ArrowLeft: -1,
                      ArrowRight: 1,
                      ArrowUp: -(termRef.current?.cols ?? 1),
                      ArrowDown: termRef.current?.cols ?? 1,
                    }[event.key];
                    if (delta) {
                      event.preventDefault();
                      touchSelectionRef.current?.nudge(handle.index, delta);
                    }
                  }}
                >
                  <svg aria-hidden="true" width="44" height="44">
                    <line
                      x1="22"
                      y1="22"
                      x2={
                        22 +
                        handle.x -
                        Math.max(22, Math.min(handle.x, window.innerWidth - 22))
                      }
                      y2={
                        22 +
                        handle.markerY -
                        Math.max(
                          22,
                          Math.min(handle.y, window.innerHeight - 22),
                        )
                      }
                    />
                  </svg>
                </button>
              ))}
            </div>,
            document.body,
          )
        : null}
      <AnnotationComposerPopover
        draft={reviewSelection?.composing ? reviewSelection : null}
        // The pane's agent reads it on the pane's host.
        onAddImage={(file) => uploadedImageMarkdown(connectionClient, file)}
        onClose={() => {
          touchSelectionRef.current?.reset();
          setReviewSelection(null);
        }}
        onSave={(comment) => {
          if (!reviewSelection || !connectionClient.isCurrent()) return;
          const source = store
            .get()
            .panes.find(
              (candidate) =>
                candidate.pane_id === reviewSelection.paneId &&
                candidate.workspace_id === reviewSelection.workspaceId &&
                candidate.tab_id === reviewSelection.tabId &&
                candidate.terminal_id === reviewSelection.terminalId,
            );
          if (!source) {
            setReviewSelection(null);
            return;
          }
          const annotation = createReviewAnnotation({
            source: "terminal",
            anchor: "quote",
            paneId: source.pane_id,
            title: reviewSelection.title,
            quote: reviewSelection.quote,
            comment,
          }) as TerminalReviewAnnotation;
          window.dispatchEvent(
            new CustomEvent<WorkspaceAnnotationRequest>(
              WORKSPACE_ANNOTATION_REQUEST_EVENT,
              {
                detail: {
                  connectionId: connectionClient.connectionId,
                  generation: connectionClient.generation,
                  workspaceId: source.workspace_id,
                  annotation,
                },
              },
            ),
          );
          touchSelectionRef.current?.reset();
          setReviewSelection(null);
        }}
      />
      <div className="terminal-shell" data-pane-id={pane.pane_id}>
        <PaneDragHandle
          paneId={pane.pane_id}
          layout={s.layout}
          onPointerDown={preventPaneActionFocus}
        />
        <div className={`terminal-main${chatShown ? " is-chat" : ""}`}>
          <div
            ref={containerRef}
            className="terminal-view"
            // Under a chat, the terminal must never take the keyboard: what
            // is typed would go to the agent unseen.
            inert={chatShown || undefined}
            tabIndex={-1}
            onFocus={(event) => {
              if (event.target === event.currentTarget) focusTerminalInput();
            }}
          />
          {tasksOpen && !chatShown && pane ? (
            <PaneAgentTasksSheet
              key={tasksTaskId ?? ""}
              pane={pane}
              initialTaskId={tasksTaskId}
              onClose={() => setTasksOpen(false)}
            />
          ) : null}
          {conversationOwnsPane && !chatShown ? (
            // Between the modes: nothing is typed into the pane meanwhile.
            <div className="terminal-conversation-layer">
              <div className="terminal-conversation-notice" role="status">
                <strong>
                  {suspending
                    ? "Suspending the conversation\u2026"
                    : chatState?.phase === "to_terminal" ||
                        conversation?.handing === "terminal"
                      ? `Opening ${agentName} in the terminal\u2026`
                      : chatState?.phase === "to_conversation" ||
                          conversation?.handing === "conversation"
                        ? "Switching to conversation mode\u2026"
                        : "This session is in conversation mode"}
                </strong>
                <p>
                  {suspending
                    ? "The shell's prompt comes back; fg there brings the conversation back."
                    : chatState?.phase === "to_terminal" ||
                        conversation?.handing === "terminal"
                      ? `${agentName} resumes here in a moment.`
                      : `${agentName} in the terminal closes, and its chat shows once conversation mode has the session.`}
                </p>
              </div>
            </div>
          ) : null}
          {claudePane && !chatShown ? (
            <LimitPauseStrip client={connectionClient} paneId={pane.pane_id} />
          ) : null}
          {modeBound &&
          !chatShown &&
          !conversationOwnsPane &&
          (conversationSwitch.state !== "none" ||
            refusalShown ||
            (chatState?.queue.length ?? 0) > 0) ? (
            <TerminalModeStrip
              state={conversationSwitch.state}
              refusal={refusalShown}
              writer={refusalWriter}
              writerPlace={refusalWriterPlace}
              queued={chatState?.queue.length ?? 0}
              agentName={agentName}
              onSwitch={switchToConversation}
              onCancel={conversationSwitch.cancel}
              onDismiss={() => setRefusalShown(null)}
              onGoToWriter={() => {
                if (refusalWriter)
                  void store.jumpToConnectionPane(
                    terminalIdentity.connectionId,
                    refusalWriter.pane_id,
                  );
              }}
              onQuitWriter={() => {
                if (!refusalWriter) return;
                setRefusalShown(null);
                conversationSwitch.quitAndSwitch(refusalWriter.pane_id);
              }}
            />
          ) : null}
          {pane.suspended_conversation && !chatShown ? (
            <SuspendedConversationStrip
              key={pane.suspended_conversation.suspended_at}
              title={pane.suspended_conversation.title}
              agentName={agentName}
              onForeground={() =>
                foregroundConversation(connectionClient, pane.pane_id)
              }
            />
          ) : null}
          {permissionPrompt && !chatShown && !conversationOwnsPane ? (
            <div className="terminal-permission-layer">
              <AgentPermissionCard prompt={permissionPrompt} compact />
            </div>
          ) : null}
          {chatShown ? (
            <div className="terminal-chat-layer" ref={chatLayerRef}>
              <AgentHistoryDrawer
                pane={agentPane ?? pane}
                open
                embedded
                paneChat={{
                  prompt: agentPrompt,
                  activity: agentActivity,
                  permission: permissionPrompt,
                  // A Claude chat is its conversation mode: the terminal
                  // comes back by handing the session back.
                  ...(modeBound ? { onSuspend: suspendToShell } : {}),
                  onShowTerminal: modeBound
                    ? openInTerminal
                    : () => {
                        setPaneView(
                          s.activeConnectionId,
                          pane.pane_id,
                          "terminal",
                        );
                        focusTerminalSoon();
                      },
                  modeBound,
                  active: isActivePane,
                  // Nothing is typed into, nor read from, a terminal that
                  // only holds the pane for conversation mode.
                  onKeys: (text) => {
                    if (!conversationOwnsRef.current)
                      void store.sendText(pane.pane_id, text);
                  },
                  readScreen: () =>
                    termRef.current && !conversationOwnsRef.current
                      ? terminalScreenLines(termRef.current)
                      : [],
                  conversation,
                  composerTarget:
                    isMobileLayout() && isActivePane ? mobileInputTarget : null,
                }}
                onOpenChange={() => {}}
              />
            </div>
          ) : null}

          {!isMobileLayout() &&
          touchHandles.length === 0 &&
          isActivePane &&
          !chatShown ? (
            <div
              className="terminal-mobile-input-actions"
              aria-label="Terminal input"
            >
              <button
                type="button"
                aria-label="Open device keyboard"
                title="Open device keyboard"
                disabled={
                  s.status !== "connected" ||
                  s.connectionPaused ||
                  !!terminalAttachError
                }
                onMouseDown={(event) => event.preventDefault()}
                onClick={focusTerminalInput}
              >
                <Keyboard size={20} />
              </button>
            </div>
          ) : null}
          {visible &&
          touchHandles.length === 0 &&
          showMobileKeys &&
          hasMobileSideShortcuts ? (
            <div
              className="terminal-mobile-side-shortcuts"
              aria-label="Terminal side shortcuts"
            >
              {mobileSideShortcuts.map((shortcut, slotIndex) => {
                if (!shortcut) {
                  return (
                    <span
                      className="terminal-mobile-side-shortcut-spacer"
                      aria-hidden="true"
                      key={`mobile-side-shortcut-${slotIndex}`}
                    />
                  );
                }
                const option = mobileTerminalShortcutOption(shortcut.action);
                return (
                  <button
                    type="button"
                    disabled={!!mobileShortcutReason(shortcut)}
                    title={
                      mobileShortcutReason(shortcut) ??
                      option?.label ??
                      shortcut.label
                    }
                    aria-label={`Run ${option?.label ?? shortcut.label}`}
                    onPointerDown={preventShortcutFocus}
                    onMouseDown={(event) => event.preventDefault()}
                    onClick={() => runMobileShortcut(shortcut)}
                    key={shortcut.id}
                  >
                    {shortcut.label}
                  </button>
                );
              })}
            </div>
          ) : null}
        </div>
        {visible &&
        touchHandles.length === 0 &&
        !composerShortcutsVisible &&
        !chatShown &&
        showMobileKeys &&
        hasMobileShortcuts ? (
          <div
            className={`terminal-mobile-keys ${
              mobileKeysOpen ? "is-open" : ""
            }`}
            aria-label="Terminal shortcuts"
          >
            <button
              type="button"
              className="terminal-mobile-keys-toggle"
              aria-label={
                mobileKeysOpen
                  ? "Hide terminal shortcuts"
                  : "Show terminal shortcuts"
              }
              aria-expanded={mobileKeysOpen}
              onPointerDown={preventShortcutFocus}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => setMobileKeysOpen((value) => !value)}
            >
              <Keyboard size={17} />
            </button>
            <div className="terminal-mobile-keys-panel">
              <div
                className="terminal-mobile-keys-grid"
                style={
                  {
                    "--mobile-shortcut-columns": mobileShortcutColumns,
                  } as CSSProperties
                }
              >
                {mobileShortcuts.map((row, rowIndex) => (
                  <div
                    className="terminal-mobile-keys-row"
                    key={`mobile-shortcut-row-${rowIndex}`}
                  >
                    {row.map((shortcut, slotIndex) => {
                      if (!shortcut) {
                        return (
                          <span
                            className="terminal-mobile-key-spacer"
                            aria-hidden="true"
                            key={`mobile-shortcut-${rowIndex}-${slotIndex}`}
                          />
                        );
                      }
                      const option = mobileTerminalShortcutOption(
                        shortcut.action,
                      );
                      return (
                        <button
                          type="button"
                          disabled={!!mobileShortcutReason(shortcut)}
                          title={
                            mobileShortcutReason(shortcut) ??
                            option?.label ??
                            shortcut.label
                          }
                          aria-label={`Send ${option?.label ?? shortcut.label}`}
                          onPointerDown={preventShortcutFocus}
                          onMouseDown={(event) => event.preventDefault()}
                          onClick={() => runMobileShortcut(shortcut)}
                          key={shortcut.id}
                        >
                          {shortcut.label}
                        </button>
                      );
                    })}
                  </div>
                ))}
              </div>
            </div>
          </div>
        ) : null}
        {chatShown
          ? null
          : isMobileLayout() && mobileInputTarget
            ? isActivePane
              ? createPortal(terminalComposer, mobileInputTarget)
              : null
            : composerOpen
              ? terminalComposer
              : null}
        <div
          ref={paneToolbarRef}
          className={`terminal-pane-toolbar${chatShown ? " is-over-chat" : ""}`}
          aria-label="Pane actions"
        >
          {paneDirectory && !chatShown && paneScope === "main" ? (
            <button
              type="button"
              className="pane-directory"
              title={"Copy working directory\n" + paneDirectory}
              onPointerDown={preventPaneActionFocus}
              onClick={() => {
                void copyTextFromUserGesture(paneDirectory).then(
                  () =>
                    store.notify({
                      kind: "info",
                      message: "Working directory copied",
                      autoDismissMs: 1800,
                    }),
                  (error) =>
                    store.notify({
                      kind: "error",
                      message: "Copy failed",
                      detail: String(error),
                    }),
                );
              }}
            >
              <Folder size={14} aria-hidden="true" />
              <span>
                {directoryPreviewName(paneDirectory) || paneDirectory}
              </span>
            </button>
          ) : null}
          {/* Over a chat, its own top row shows the terminal. A Claude
              pane's terminal offers its switch to conversation mode. */}
          {modeBound && !chatShown ? (
            <button
              type="button"
              className="terminal-pane-action is-labelled"
              title={shortcutTitle(
                conversationSwitch.busy
                  ? `Switch to conversation mode once ${agentName}'s turn ends`
                  : "Switch to conversation mode",
                "pane.chat",
              )}
              aria-label="Switch to conversation mode"
              disabled={
                conversationOwnsPane || conversationSwitch.state !== "none"
              }
              onPointerDown={preventPaneActionFocus}
              onClick={switchToConversation}
            >
              <MessagesSquare size={14} />
              <span>Conversation mode</span>
            </button>
          ) : chatAvailable && !chatShown ? (
            <button
              type="button"
              className="terminal-pane-action"
              title={shortcutTitle("Show as a chat", "pane.chat")}
              aria-label="Show as a chat"
              onPointerDown={preventPaneActionFocus}
              onClick={() =>
                setPaneView(s.activeConnectionId, pane.pane_id, "chat")
              }
            >
              <MessagesSquare size={14} />
            </button>
          ) : null}
          {/* Paused by a usage limit: when it resumes, Resume now,
              Don't resume. */}
          {claudePane ? (
            <LimitPauseChip
              client={connectionClient}
              paneId={pane.pane_id}
              onError={(message) =>
                store.notify({
                  kind: "error",
                  message: "Could not resume the session",
                  detail: message,
                })
              }
            />
          ) : null}
          {/* The session's model, account and launch profile, Run with:
              another, Continue with after a limit. Over a chat, its
              header has the chip. */}
          <ProfileChip
            client={connectionClient}
            paneId={pane.pane_id}
            enabled={claudePane && !chatShown}
            agentStatus={pane.agent_status}
            showModel
            chatMode={false}
            onError={(message) =>
              store.notify({
                kind: "error",
                message: "Profile switch refused",
                detail: message,
              })
            }
          />
          {/* Another agent's terminal (Pi, Codex): the model it names. */}
          <ModelChip
            client={connectionClient}
            paneId={pane.pane_id}
            enabled={!claudePane && !!agentPane?.agent && !chatShown}
            agentStatus={pane.agent_status}
          />
          {s.endpointAvailability[pane.terminal_id] &&
          store.terminalScrollReason(pane.terminal_id) ? (
            <span
              className="muted"
              role="status"
              title={store.terminalScrollReason(pane.terminal_id) ?? undefined}
            >
              History unavailable: pane.scroll not advertised
            </span>
          ) : null}
          {!paneZoomed ? (
            <>
              {/* In the overlay, its title bar has the splits. */}
              {paneScope === "overlay" ? null : (
                <>
                  <button
                    type="button"
                    className="terminal-pane-action"
                    title="Split pane right"
                    aria-label="Split pane right"
                    onPointerDown={preventPaneActionFocus}
                    onClick={() => store.splitPane(pane.pane_id, "right")}
                  >
                    <Columns2 size={14} />
                  </button>
                  <button
                    type="button"
                    className="terminal-pane-action"
                    title="Split pane down"
                    aria-label="Split pane down"
                    onPointerDown={preventPaneActionFocus}
                    onClick={() => store.splitPane(pane.pane_id, "down")}
                  >
                    <Rows2 size={14} />
                  </button>
                </>
              )}
              <PaneMoveMenu
                paneId={pane.pane_id}
                layout={s.layout}
                onPointerDown={preventPaneActionFocus}
              />
            </>
          ) : null}
          {canClosePane || paneZoomed ? (
            <button
              type="button"
              className="terminal-pane-action"
              title={paneZoomed ? "Restore pane" : "Maximize pane"}
              aria-label={paneZoomed ? "Restore pane" : "Maximize pane"}
              onPointerDown={preventPaneActionFocus}
              onClick={() => store.zoomPane(pane.pane_id)}
            >
              {paneZoomed ? <Minimize2 size={14} /> : <Maximize2 size={14} />}
            </button>
          ) : null}
          {canClosePane ? (
            <button
              type="button"
              className="terminal-pane-action is-danger"
              title="Close pane"
              aria-label="Close pane"
              onPointerDown={preventPaneActionFocus}
              onClick={() => setClosePaneRequested(true)}
            >
              <X size={14} />
            </button>
          ) : null}
          {/* Over a chat it ends the chat's header: Zen's way out joins it. */}
          {chatShown ? (
            <ZenDock buttonClassName="terminal-pane-action" />
          ) : null}
        </div>
        {isMobileLayout() && isActivePane && !chatShown && claudePane ? (
          <div className="terminal-mobile-profile">
            <ProfileChip
              client={connectionClient}
              paneId={pane.pane_id}
              enabled
              agentStatus={pane.agent_status}
              showModel
              chatMode={false}
              onError={(message) =>
                store.notify({
                  kind: "error",
                  message: "Profile switch refused",
                  detail: message,
                })
              }
            />
          </div>
        ) : null}
        {s.connectionPaused ? (
          <div className="terminal-loading" role="status" aria-live="polite">
            <span className="terminal-loading-dot" />
            <span>Connection paused</span>
          </div>
        ) : terminalAttachError ? (
          <div
            className="terminal-loading is-error"
            role="alert"
            aria-live="assertive"
          >
            <span>{terminalAttachError}</span>
          </div>
        ) : (terminalLoadingSpinner && !chatShown) || pasteLoading ? (
          <div className="terminal-loading" role="status" aria-live="polite">
            <span className="terminal-loading-dot" />
            <span>{pasteLoading ? "Pasting..." : "Loading terminal"}</span>
          </div>
        ) : null}
      </div>
      <ConfirmDialog
        open={!!forwardRequest}
        title="Forward port"
        message={
          forwardRequest
            ? `This address is on ${forwardConnection?.label ?? "the remote host"}, not this machine. Forward port ${forwardRequest.port} over SSH and open it here?`
            : ""
        }
        confirmLabel="Forward"
        onClose={() => setForwardRequest(null)}
        onConfirm={() => {
          const request = forwardRequest;
          setForwardRequest(null);
          if (!request) return;
          void store
            .openForward(request.port, { target: request.target })
            .then((forward) => {
              // Open what was actually bound: the local port differs from the
              // remote's when that number is already taken here.
              if (!forward) return;
              window.open(
                request.rewrite(forward.local_port),
                "_blank",
                "noopener,noreferrer",
              );
            })
            .catch((error: unknown) => {
              store.notify({
                kind: "error",
                message: "Port forwarding failed",
                detail: error instanceof Error ? error.message : String(error),
              });
            });
        }}
      />
      <ConfirmDialog
        open={closePaneRequested}
        title="Close Pane"
        message={`Close this terminal pane?${composerDraftWarning}`}
        confirmLabel="Close"
        danger
        onClose={() => setClosePaneRequested(false)}
        onConfirm={() => {
          store.closePane(pane.pane_id);
        }}
      />
      <MessageDialog
        open={!!uploadError}
        title="Upload Failed"
        message={uploadError}
        onClose={() => setUploadError("")}
      />
    </>
  );
}

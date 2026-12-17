import {
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Compass,
  ExternalLink,
  History,
  LoaderCircle,
  Maximize2,
  Minimize2,
  Pin,
  PinOff,
  Plus,
  RefreshCw,
  Search,
  Settings,
  ShieldCheck,
  X,
} from "lucide-react";
import {
  type CSSProperties,
  Fragment,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  type AssistantAction,
  type AssistantMention,
  type AssistantMessage,
  type AssistantMentionTarget,
  type AssistantQueuedMessage,
  type AssistantSnapshot,
  type AssistantSource,
  type AssistantToolActivity,
  type AssistantWorkspaceRef,
} from "../../../shared/assistant";
import type { OpenAssistantSettings } from "./AssistantSettings";
import {
  useAssistantControls,
  truncatedScopeMessage,
} from "./useAssistantControls";
import type { RangerTaskNotificationTarget } from "../taskNotifications";
import {
  assistantActionExecuting,
  assistantQueueSupported,
  getAssistantMentions,
  permittedAssistantWorkspaces,
  readAssistantState,
  refreshAssistant,
  sendAssistant,
} from "../assistant";
import { formatUiDateTime } from "../uiLocale";
import { useStoreSelector } from "../store";
import { useSystemBack } from "../systemBack";
import { ConfirmDialog } from "./ModalDialogs";
import { Popover, PopoverContent, PopoverTrigger } from "./ui/popover";
import { AssistantChatControls } from "./AssistantChatControls";
import { sameAssistantSelection } from "../assistantModels";
import { AssistantTasks, TaskProposalCard } from "./AssistantTasks";
import { AssistantThinking } from "./AssistantThinking";
import { AssistantQueue } from "./AssistantQueue";
import { assistantMentionKey } from "../assistantMentions";
import {
  getAssistantToolDetails,
  useEarlierAssistantMessages,
} from "../assistantPaging";
import { rangerChatSource } from "../chatSource";
import {
  RangerChat,
  recallRangerQueued,
  type RangerMessageExtras,
} from "./RangerChat";
import "./AssistantPanel.css";

function connectionReady(snapshot: AssistantSnapshot) {
  return (
    !!snapshot.config.provider &&
    !!snapshot.config.model &&
    snapshot.providers.some(
      (provider) =>
        provider.id === snapshot.config.provider && provider.configured,
    ) &&
    snapshot.models.some(
      (model) =>
        model.provider === snapshot.config.provider &&
        model.id === snapshot.config.model,
    )
  );
}

const activityLabels = new Map([
  ["workspace_status", "Workspace status"],
  ["workspace_diff", "Workspace changes"],
  ["workspace_terminal", "Terminal output"],
  ["workspace_history", "Agent history"],
  ["list_ranger_tasks", "Ranger tasks"],
  ["send_user_notification", "Notification"],
]);

/**
 * A tool call's card. A long finished call comes without its arguments and
 * output (`details`): the card reads them when it opens.
 */
function AssistantToolCard({
  tool: shown,
  messageId,
}: {
  tool: AssistantToolActivity;
  messageId?: string;
}) {
  const [read, setRead] = useState<AssistantToolActivity | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const reading = useRef(false);
  const tool = read && shown.details ? { ...shown, ...read } : shown;
  const pending = Boolean(shown.details && messageId && !read);
  return (
    <details
      className="assistant-activity-card assistant-tool-details"
      onToggle={(event) => {
        if (!event.currentTarget.open || !pending || reading.current) return;
        if (!messageId) return;
        reading.current = true;
        setFailure(null);
        getAssistantToolDetails(messageId, shown.id)
          .then(setRead)
          .catch((error: unknown) =>
            setFailure(error instanceof Error ? error.message : String(error)),
          )
          .finally(() => {
            reading.current = false;
          });
      }}
    >
      <summary>
        <span>{activityLabels.get(tool.name) ?? tool.name}</span>
        <span className={`assistant-tool-state is-${tool.status}`}>
          {tool.status}
        </span>
      </summary>
      <div className="assistant-tool-content">
        {pending ? (
          <p
            className={`assistant-hint${failure ? " is-error" : ""}`}
            role={failure ? "alert" : undefined}
          >
            {failure ?? "Loading call details..."}
          </p>
        ) : (
          <>
            {tool.arguments !== undefined ? (
              <>
                <strong>Arguments</strong>
                <pre tabIndex={0}>{tool.arguments}</pre>
              </>
            ) : null}
            {tool.output !== undefined ? (
              <>
                <strong>{tool.status === "failed" ? "Error" : "Result"}</strong>
                <pre tabIndex={0}>{tool.output}</pre>
              </>
            ) : null}
            {tool.arguments === undefined && tool.output === undefined ? (
              <p className="assistant-hint">Call details are unavailable.</p>
            ) : null}
            {tool.arguments !== undefined && tool.output === undefined ? (
              <p className="assistant-hint">
                {tool.status === "running"
                  ? "Result pending."
                  : "Result unavailable."}
              </p>
            ) : null}
            {tool.arguments === undefined && tool.output !== undefined ? (
              <p className="assistant-hint">Arguments unavailable.</p>
            ) : null}
          </>
        )}
      </div>
    </details>
  );
}

export function AssistantMessageActivity({
  message,
  running,
  onOpenSource,
}: {
  message: Pick<AssistantMessage, "tools" | "sources"> & { id?: string };
  running: boolean;
  onOpenSource: (source: AssistantSource) => void;
}) {
  const details = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    if (details.current) details.current.open = running;
  }, [running]);
  return (
    <details className="assistant-tools" ref={details}>
      <summary>
        {running && message.tools.some((tool) => tool.status === "running")
          ? "Reading workspace context"
          : "Work performed"}{" "}
        ({message.tools.length + message.sources.length})
      </summary>
      {message.tools.length ? (
        <ul>
          {message.tools.map((tool) => (
            <li key={tool.id}>
              <AssistantToolCard tool={tool} messageId={message.id} />
            </li>
          ))}
        </ul>
      ) : null}
      {message.sources.length ? (
        <div className="assistant-sources" aria-label="Sources">
          {message.sources.map((source) => (
            <button
              type="button"
              key={source.id}
              className="assistant-activity-card"
              onClick={() => onOpenSource(source)}
            >
              <span>
                <ExternalLink size={12} /> {source.title}
              </span>
              <small>
                {activityLabels.get(`workspace_${source.kind}`)} &middot; Read{" "}
                {formatUiDateTime(source.read_at)}
              </small>
            </button>
          ))}
        </div>
      ) : null}
    </details>
  );
}

const actionNames: Record<AssistantAction["kind"], string> = {
  create_workspace: "Create workspace",
  create_worktree: "Create worktree",
  create_tab: "Create tab",
  split_pane: "Split pane",
  start_agent: "Start agent",
  send_prompt: "Send prompt",
  close_workspace: "Close workspace",
  close_pane: "Close pane",
  close_agent: "Close agent",
};

const actionStatuses: Record<AssistantAction["status"], string> = {
  pending: "Needs confirmation",
  executing: "Executing",
  succeeded: "Succeeded",
  failed: "Failed",
  uncertain: "Outcome uncertain",
  cancelled: "Cancelled",
};

const actionFields = new Map([
  ["cwd", "Working directory"],
  ["label", "Workspace label"],
  ["branch", "Branch"],
  ["pane_id", "Target pane"],
  ["tab_id", "Source tab"],
  ["terminal_id", "Source terminal"],
  ["direction", "Split direction"],
  ["pane_count", "Number of panes"],
  ["panes", "Panes to close"],
  ["closes_workspace", "Also closes workspace"],
  ["agent", "Agent"],
  ["name", "Agent name"],
  ["prompt", "Prompt"],
  ["base", "Base branch"],
  ["setup_hook", "Setup command"],
  ["setup_hook_enabled", "Run setup command"],
]);

export function ActionCard({
  action,
  busy,
  running,
  run,
}: {
  action: AssistantAction;
  busy: boolean;
  running: boolean;
  run: (action: string, params?: Record<string, unknown>) => Promise<boolean>;
}) {
  const name = actionNames[action.kind];
  const isPrompt = action.kind === "send_prompt";
  const isPaneClose =
    action.kind === "close_pane" || action.kind === "close_agent";
  const isAgentAction = isPrompt || action.kind === "start_agent";
  const acceptedPrompt =
    isPrompt &&
    action.status === "uncertain" &&
    action.detail ===
      "Herdr accepted the prompt. Delivery and the agent's response have not been independently verified. Do not resend automatically.";
  const details = (
    <dl
      className="assistant-action-details"
      aria-label={`${name} details`}
      tabIndex={0}
    >
      <dt>Connection</dt>
      <dd>
        {action.connection_label}
        <small>{action.connection_id}</small>
      </dd>
      <dt>Workspace</dt>
      <dd>
        {action.workspace_label}
        <small>{action.workspace_id}</small>
      </dd>
      {!isAgentAction ? (
        <>
          <dt>Proposed</dt>
          <dd>
            <time dateTime={action.created_at}>
              {formatUiDateTime(action.created_at)}
            </time>
          </dd>
        </>
      ) : null}
      {Object.entries(action.params)
        .filter(
          ([key]) =>
            !(isPrompt && key === "prompt") &&
            (key !== "terminal_id" ||
              action.kind === "create_tab" ||
              action.kind === "split_pane" ||
              isPaneClose),
        )
        .map(([key, value]) => (
          <Fragment key={key}>
            <dt>
              {key === "cwd" && action.kind === "create_worktree"
                ? "Source repository"
                : key === "pane_id" &&
                    (action.kind === "create_tab" ||
                      action.kind === "split_pane")
                  ? "Source pane"
                  : key === "terminal_id" && isPaneClose
                    ? "Target terminal"
                    : (actionFields.get(key) ?? key)}
            </dt>
            <dd>
              <pre>
                {key === "setup_hook_enabled" &&
                (value === "true" || value === "false")
                  ? value === "true"
                    ? "Enabled"
                    : "Disabled"
                  : key === "closes_workspace"
                    ? value === "true"
                      ? "Yes"
                      : "No"
                    : key === "direction" && action.kind === "split_pane"
                      ? value === "right"
                        ? "Right"
                        : value === "down"
                          ? "Down"
                          : value
                      : value}
              </pre>
            </dd>
          </Fragment>
        ))}
    </dl>
  );
  return (
    <div
      className={`assistant-action-card is-${action.status}${isAgentAction ? " is-agent-action" : ""}${isPrompt ? " is-prompt" : ""}`}
      role="group"
      aria-label={`${name} proposal`}
      tabIndex={-1}
    >
      <div className="assistant-action-head">
        <strong>{name}</strong>
        <span role="status">
          {isPrompt && action.status === "uncertain"
            ? "Unverified"
            : actionStatuses[action.status]}
        </span>
      </div>
      {isAgentAction ? (
        <>
          <div className="assistant-action-target assistant-prompt-target">
            <strong>{action.workspace_label}</strong>
            <span>{action.connection_label}</span>
            <code>{action.params.pane_id}</code>
            {action.params.agent ? <code>{action.params.agent}</code> : null}
          </div>
          {!isPrompt && action.params.name ? (
            <div className="assistant-action-agent-name">
              Name <code>{action.params.name}</code>
            </div>
          ) : null}
          {action.status === "pending" ? (
            <p className="assistant-action-note assistant-prompt-note">
              {isPrompt
                ? "Review before sending. The agent may change files."
                : "Start this agent with no custom command or arguments."}
            </p>
          ) : null}
          {isPrompt ? (
            <details
              className="assistant-prompt-content"
              open={
                action.status === "pending" || action.status === "executing"
              }
            >
              <summary>
                Prompt
                <span>{action.params.prompt?.length ?? 0} characters</span>
              </summary>
              <pre aria-label="Exact prompt" tabIndex={0}>
                {action.params.prompt}
              </pre>
            </details>
          ) : null}
          <details className="assistant-action-meta">
            <summary>
              Details
              <time dateTime={action.created_at}>
                {formatUiDateTime(action.created_at)}
              </time>
            </summary>
            {details}
            {!isPrompt ? <p>{action.summary}</p> : null}
            {acceptedPrompt ? <p>{action.detail}</p> : null}
          </details>
        </>
      ) : (
        <>
          <p>{action.summary}</p>
          {details}
        </>
      )}
      {action.detail ? (
        <p
          role="status"
          className={
            isAgentAction
              ? "assistant-action-note assistant-prompt-note"
              : undefined
          }
        >
          {acceptedPrompt
            ? "Accepted by Herdr; delivery unverified. Check the agent before resending."
            : action.detail}
        </p>
      ) : null}
      {action.status === "pending" ? (
        <div className="assistant-action-buttons">
          <button
            type="button"
            disabled={busy || running}
            onClick={(event) => {
              if (busy || running) return;
              event.currentTarget
                .closest<HTMLElement>(".assistant-action-card")
                ?.focus({ preventScroll: true });
              void run("action.confirm", { action_id: action.id });
            }}
          >
            Confirm action
          </button>
          <button
            type="button"
            className="ghost"
            disabled={busy || running}
            onClick={(event) => {
              if (busy || running) return;
              event.currentTarget
                .closest<HTMLElement>(".assistant-action-card")
                ?.focus({ preventScroll: true });
              void run("action.cancel", { action_id: action.id });
            }}
          >
            Cancel
          </button>
        </div>
      ) : null}
    </div>
  );
}

export function AssistantPanel({
  open,
  floating,
  mobile,
  mobileInputTarget,
  requestedTask,
  onRequestedTaskHandled,
  onClose,
  onToggleFloating,
  onOpenSource,
  onOpenSettings,
  preferencesOpen,
}: {
  onOpenSettings: OpenAssistantSettings;
  preferencesOpen?: boolean;
  open: boolean;
  floating: boolean;
  mobile: boolean;
  mobileInputTarget?: HTMLElement | null;
  requestedTask?: RangerTaskNotificationTarget | null;
  onRequestedTaskHandled?: () => void;
  onClose: () => void;
  onToggleFloating: () => void;
  onOpenSource: (source: AssistantSource) => void;
}) {
  const {
    state,
    snapshot: liveSnapshot,
    connected,
    authPending,
    executing,
    highPermission,
    allWorkspacesAllowed,
    workspaces,
    contextLoading,
    contextTruncated,
    loadContext,
    busy,
    error,
    setError,
    operationBusy,
    run,
  } = useAssistantControls(open && !preferencesOpen);
  const currentConnectionId = useStoreSelector(
    (state) => state.activeConnectionId,
  );
  const currentWorkspaceId = useStoreSelector(
    (state) =>
      state.workspaces.find((workspace) => workspace.focused)?.workspace_id,
  );
  // The chat's earlier messages, read a page at a time.
  const earlier = useEarlierAssistantMessages(liveSnapshot, setError);
  const snapshot = earlier.snapshot;
  const [confirmNew, setConfirmNew] = useState(false);
  const [maximized, setMaximized] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [modelControlsOpen, setModelControlsOpen] = useState(false);
  const [view, setView] = useState<"chat" | "tasks">("chat");
  const [panelWidth, setPanelWidth] = useState(380);
  const [maximumWidth, setMaximumWidth] = useState(380);
  useSystemBack(
    open && !preferencesOpen && mobile && modelControlsOpen,
    () => setModelControlsOpen(false),
    "popup",
  );
  useEffect(() => {
    if (!requestedTask) return;
    setHistoryOpen(false);
    setView("tasks");
  }, [requestedTask]);
  const [searchOpen, setSearchOpen] = useState(false);
  // The chat's message box, focused when the chat shows.
  const focusComposer = useCallback(() => {
    panelRef.current
      ?.querySelector<HTMLElement>(
        ".agent-history-composer :is(textarea, [contenteditable='true'])",
      )
      ?.focus({ preventScroll: true });
  }, []);
  const panelRef = useRef<HTMLElement>(null);
  const resizeStart = useRef<{
    pointerId: number;
    x: number;
    width: number;
    scale: number;
  } | null>(null);
  const historyHeadingRef = useRef<HTMLHeadingElement>(null);
  const width = Math.min(panelWidth, maximumWidth);
  const resizePanel = (next: number) =>
    setPanelWidth(Math.min(maximumWidth, Math.max(300, next)));
  useEffect(() => {
    const surfaces = panelRef.current?.parentElement;
    if (!open || !surfaces) return;
    const update = () => {
      const annotations = surfaces.querySelector<HTMLElement>(
        ":scope > .annotation-panel:not(.is-floating)",
      );
      setMaximumWidth(
        Math.max(
          380,
          surfaces.clientWidth -
            (annotations?.offsetWidth ?? 0) -
            (annotations ? 16 : 8) -
            240,
        ),
      );
    };
    update();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(update);
    observer.observe(surfaces);
    const stage = surfaces.querySelector(".workspace-stage");
    if (stage) observer.observe(stage);
    return () => observer.disconnect();
  }, [open, floating, mobile, maximized]);
  const ready = !!snapshot && connectionReady(snapshot);
  const [headerStatus, headerTone] = !connected
    ? ["Reconnecting", "warning"]
    : executing
      ? ["Executing action", "busy"]
      : snapshot?.running
        ? ["Working", "busy"]
        : ["Idle", "idle"];
  const modelLabel =
    snapshot?.models.find(
      (model) =>
        model.provider === snapshot.config.provider &&
        model.id === snapshot.config.model,
    )?.label ?? snapshot?.config.model;
  const queueSupported = assistantQueueSupported(snapshot);
  const authorizedScope = (
    available: AssistantWorkspaceRef[],
    config = snapshot?.config,
  ) =>
    permittedAssistantWorkspaces(config, available).map(
      ({ connection_id, workspace_id }) => ({
        connection_id,
        workspace_id,
      }),
    );
  const scope =
    allWorkspacesAllowed && contextTruncated ? [] : authorizedScope(workspaces);
  const unavailableScopeMessage =
    allWorkspacesAllowed && contextTruncated
      ? truncatedScopeMessage
      : "No authorized workspaces are available. Reconnect or refresh Workspace access.";

  useEffect(() => {
    if (executing || snapshot?.running) setConfirmNew(false);
  }, [executing, snapshot?.running]);

  useEffect(() => {
    setHistoryOpen(false);
    setConfirmNew(false);
    setSearchOpen(false);
  }, [snapshot?.session_id]);

  useEffect(() => {
    setModelControlsOpen(false);
    if (!open || view !== "chat") return;
    if (historyOpen) historyHeadingRef.current?.focus({ preventScroll: true });
    else {
      focusComposer();
      // A box with Vim keys loads its editor first: again once it is
      // there, unless something else took the keys meanwhile.
      const timer = setTimeout(() => {
        if (!document.activeElement || document.activeElement === document.body)
          focusComposer();
      }, 0);
      return () => clearTimeout(timer);
    }
  }, [open, mobile, mobileInputTarget, view, historyOpen, focusComposer]);

  /**
   * Sends a message from the chat's box or voice chat: the authorized
   * workspaces are read again first. While Ranger answers, it steers the
   * turn or waits for it (`whenBusy`). Throws what went wrong, which the
   * box shows and keeps the text for.
   */
  const sendRanger = async (
    text: string,
    mentions: AssistantMention[],
    whenBusy?: "steer" | "queue",
  ) => {
    const current0 = readAssistantState().snapshot;
    const busy = !!current0?.running;
    if (!connected) throw new Error("Ranger is reconnecting. Try again.");
    if (!ready) throw new Error("Connect a model to chat.");
    if (authPending) throw new Error("Complete provider sign-in first.");
    if (busy && !queueSupported)
      throw new Error("Ranger is answering. Wait for it to finish.");
    if (assistantActionExecuting(current0))
      throw new Error("Ranger is executing an action. Try again after it.");
    if (!text.trim()) return;
    if (!scope.length) throw new Error(unavailableScopeMessage);
    const available = await loadContext();
    if (!available)
      throw new Error("Unable to refresh authorized workspaces. Try again.");
    const current = readAssistantState().snapshot;
    if (
      current?.instance_id !== snapshot?.instance_id ||
      current?.session_id !== snapshot?.session_id
    )
      throw new Error(
        "The active Ranger chat changed. Select it again before sending.",
      );
    if (snapshot?.chat_selection && !sameAssistantSelection(current, snapshot))
      throw new Error(
        "The Ranger model settings changed. Check the selection before sending.",
      );
    if (
      current?.config.approval_mode === "auto" &&
      current.config.workspace_scope === "all" &&
      available.truncated
    )
      throw new Error(truncatedScopeMessage);
    const granted = authorizedScope(available.workspaces, current?.config);
    if (!granted.length) throw new Error(unavailableScopeMessage);
    setError(null);
    const mode = current?.running ? (whenBusy ?? "steer") : undefined;
    if (mentions.length || mode)
      await sendAssistant(text, granted, mentions, mode);
    else await sendAssistant(text, granted);
  };

  const editQueued = async (item: AssistantQueuedMessage) => {
    if (!(await run("queue.remove", { id: item.id }))) return;
    // Back into the chat's box, after what it holds.
    recallRangerQueued(rangerChatSource(snapshot, "").draftKey, item);
    focusComposer();
  };

  const openMention = async (target: AssistantMentionTarget) => {
    setError(null);
    try {
      const catalog = await getAssistantMentions([
        {
          connection_id: target.connection_id,
          workspace_id: target.workspace_id,
        },
      ]);
      if (
        !catalog.targets.some(
          (current) =>
            assistantMentionKey(current) === assistantMentionKey(target),
        )
      )
        throw new Error(
          "This workspace or agent reference is no longer available. Select it again before using it.",
        );
      onOpenSource({
        id: assistantMentionKey(target),
        title: target.label,
        kind: target.kind === "agent" ? "history" : "status",
        connection_id: target.connection_id,
        workspace_id: target.workspace_id,
        runtime_generation: target.runtime_generation,
        ...(target.kind === "agent" ? { pane_id: target.pane_id } : {}),
        read_at: new Date().toISOString(),
      });
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  };

  if (!open) return null;

  const displayedError = error || state.error || snapshot?.error;
  const historySupported = !!snapshot?.session_id && !!snapshot.sessions;
  const sessions = [...(snapshot?.sessions ?? [])].sort((a, b) =>
    b.updated_at.localeCompare(a.updated_at),
  );
  const currentSession = sessions.find(
    (session) => session.id === snapshot?.session_id,
  );
  const historyBlocked =
    operationBusy || !!snapshot?.running || !connected || !!authPending;
  const permittedWorkspaces = permittedAssistantWorkspaces(
    snapshot?.config,
    workspaces,
  );
  const statusIndicator = (
    <span
      role="status"
      title={headerStatus}
      className={`assistant-panel-status is-${headerTone}`}
    >
      {headerStatus}
    </span>
  );
  const chatControls = snapshot ? (
    <AssistantChatControls
      key={`${snapshot.instance_id}:${snapshot.session_id ?? ""}`}
      snapshot={snapshot}
      mobile={mobile}
      disabled={busy || !connected || !!authPending}
      onChange={(params) => {
        void run("configure_chat", params);
      }}
      onSelectedClose={() => {
        setModelControlsOpen(false);
        focusComposer();
      }}
    />
  ) : null;

  // What Ranger's messages show around their bubbles in the shared chat:
  // reasoning before, then its action and task cards and what it read.
  const messageExtras = (message: AssistantMessage): RangerMessageExtras => {
    if (!snapshot) return {};
    const last = message === snapshot.messages[snapshot.messages.length - 1];
    const running = snapshot.running && last;
    if (message.role === "user")
      return message.mentions?.length
        ? {
            after: (
              <div className="ranger-chat-mentions">
                {message.mentions.map((mention) => (
                  <button
                    key={`${mention.start}:${assistantMentionKey(mention)}`}
                    type="button"
                    className="assistant-message-mention"
                    title={`${mention.connection_label} / ${mention.workspace_label}`}
                    onClick={() => void openMention(mention)}
                  >
                    {message.text.slice(mention.start, mention.end)}
                  </button>
                ))}
              </div>
            ),
          }
        : {};
    const cards = [
      ...(message.actions ?? []).map((action) => (
        <ActionCard
          key={action.id}
          action={action}
          busy={operationBusy || !connected}
          running={snapshot.running}
          run={run}
        />
      )),
      ...(message.task_proposals ?? []).map((proposal) => (
        <TaskProposalCard
          key={proposal.id}
          proposal={proposal}
          busy={busy || !connected}
          run={run}
        />
      )),
    ];
    const activity =
      message.tools.length || message.sources.length ? (
        <AssistantMessageActivity
          message={message}
          running={running}
          onOpenSource={onOpenSource}
        />
      ) : null;
    return {
      before: message.thinking?.length ? (
        <AssistantThinking
          message={message}
          active={!message.text && running}
        />
      ) : undefined,
      after:
        cards.length || activity ? (
          <>
            {cards}
            {activity}
          </>
        ) : undefined,
    };
  };

  // Under the chat's box: Ranger's queue, model, effort and permission.
  const composerControls = snapshot ? (
    <>
      <AssistantQueue
        queue={snapshot.queue ?? []}
        running={snapshot.running}
        held={snapshot.queue_held === true}
        reviewing={snapshot.messages.some(
          (message) =>
            message.actions?.some((action) => action.status === "pending") ||
            message.task_proposals?.some(
              (proposal) => proposal.status === "pending",
            ),
        )}
        disabled={operationBusy || !connected}
        onEdit={(item) => void editQueued(item)}
        onRemove={(item) => void run("queue.remove", { id: item.id })}
        onResume={() => void run("queue.resume")}
      />
      {!mobile ? chatControls : null}
      <div className="assistant-compose-options">
        {mobile ? (
          <Popover open={modelControlsOpen} onOpenChange={setModelControlsOpen}>
            <PopoverTrigger asChild>
              <button
                type="button"
                className="assistant-model-toggle"
                aria-label="Ranger model settings"
                title={modelLabel || "Choose a model"}
              >
                <span>{modelLabel || "Model"}</span>
                <ChevronDown size={13} aria-hidden="true" />
              </button>
            </PopoverTrigger>
            <PopoverContent
              className="assistant-model-popover"
              aria-label="Model and thinking"
              side="top"
              collisionPadding={8}
              onEscapeKeyDown={(event) => {
                event.stopPropagation();
                focusComposer();
              }}
              onCloseAutoFocus={(event) => {
                event.preventDefault();
              }}
            >
              <strong>Model &amp; thinking</strong>
              {chatControls}
            </PopoverContent>
          </Popover>
        ) : null}
        <button
          type="button"
          className={`assistant-permission-trigger${highPermission ? " is-high-permission" : ""}`}
          aria-label="Ranger permissions"
          title={
            highPermission
              ? allWorkspacesAllowed
                ? "High permission: all current and future workspaces"
                : "High permission: selected workspaces"
              : "Actions require confirmation"
          }
          onClick={(event) =>
            onOpenSettings("Workspace access", event.currentTarget)
          }
        >
          <ShieldCheck size={13} aria-hidden="true" />
          <span>
            {highPermission
              ? allWorkspacesAllowed
                ? "Full access"
                : "High permission"
              : "Ask for approval"}
          </span>
          <ChevronRight size={13} aria-hidden="true" />
        </button>
      </div>
    </>
  ) : null;

  return (
    <aside
      ref={panelRef}
      className={`assistant-panel ${floating ? "is-floating" : ""} ${mobile ? "is-mobile" : maximized ? "is-maximized" : ""}`}
      style={{ "--assistant-panel-width": `${width}px` } as CSSProperties}
      aria-label="Ranger"
      onKeyDown={(event) => {
        // Global workspace shortcuts must not consume typing inside the panel.
        event.stopPropagation();
        if (
          event.key === "Escape" &&
          !event.defaultPrevented &&
          !event.nativeEvent.isComposing &&
          !confirmNew
        ) {
          event.preventDefault();
          // Escape first dismisses a text selection in the panel.
          const selection = document.getSelection();
          if (
            selection &&
            !selection.isCollapsed &&
            event.currentTarget.contains(selection.anchorNode)
          ) {
            selection.removeAllRanges();
            return;
          }
          if (mobile && modelControlsOpen) {
            setModelControlsOpen(false);
            focusComposer();
          } else if (view === "chat" && historyOpen) {
            setHistoryOpen(false);
          } else if (maximized && !mobile) setMaximized(false);
          else onClose();
        }
      }}
    >
      {!floating && !mobile && !maximized ? (
        <div
          className="assistant-panel-resizer"
          role="separator"
          aria-label="Resize Ranger"
          aria-orientation="vertical"
          aria-valuemin={300}
          aria-valuemax={Math.round(maximumWidth)}
          aria-valuenow={Math.round(width)}
          tabIndex={0}
          title="Drag to resize Ranger; double-click to reset"
          onPointerDown={(event) => {
            if (event.button !== 0 || !panelRef.current) return;
            event.preventDefault();
            const panel = panelRef.current;
            resizeStart.current = {
              pointerId: event.pointerId,
              x: event.clientX,
              width: panel.offsetWidth,
              scale:
                panel.getBoundingClientRect().width / panel.offsetWidth || 1,
            };
            event.currentTarget.setPointerCapture(event.pointerId);
          }}
          onPointerMove={(event) => {
            const start = resizeStart.current;
            if (
              !start ||
              start.pointerId !== event.pointerId ||
              !event.currentTarget.hasPointerCapture(event.pointerId)
            )
              return;
            resizePanel(start.width + (start.x - event.clientX) / start.scale);
          }}
          onPointerUp={(event) => {
            if (event.currentTarget.hasPointerCapture(event.pointerId))
              event.currentTarget.releasePointerCapture(event.pointerId);
            resizeStart.current = null;
          }}
          onPointerCancel={() => {
            resizeStart.current = null;
          }}
          onLostPointerCapture={() => {
            resizeStart.current = null;
          }}
          onDoubleClick={() => setPanelWidth(380)}
          onKeyDown={(event) => {
            const next =
              event.key === "ArrowLeft"
                ? width + 24
                : event.key === "ArrowRight"
                  ? width - 24
                  : event.key === "Home"
                    ? 300
                    : event.key === "End"
                      ? maximumWidth
                      : null;
            if (next === null) return;
            event.preventDefault();
            resizePanel(next);
          }}
        />
      ) : null}
      <header className="assistant-panel-head">
        <div>
          <div className="assistant-panel-title">
            <strong title="Experimental workspace management assistant">
              Ranger
            </strong>
            {!mobile ? (
              <span className="assistant-panel-experimental">Experimental</span>
            ) : null}
            {mobile ? statusIndicator : null}
          </div>
          <div className="assistant-panel-meta">
            <nav className="assistant-primary-nav" aria-label="Ranger views">
              {(["chat", "tasks"] as const).map((item) => (
                <button
                  type="button"
                  key={item}
                  className="ghost"
                  aria-pressed={view === item}
                  onClick={() => {
                    setView(item);
                    setHistoryOpen(false);
                  }}
                >
                  {item === "chat" ? "Chat" : "Tasks"}
                </button>
              ))}
            </nav>
            {!mobile ? statusIndicator : null}
          </div>
        </div>
        {!mobile && !maximized ? (
          <button
            type="button"
            className="assistant-icon-button"
            title={floating ? "Fixed layout" : "Floating layout"}
            aria-label={floating ? "Pin Ranger" : "Float Ranger"}
            aria-pressed={!floating}
            onClick={() => {
              setMaximized(false);
              onToggleFloating();
            }}
          >
            {floating ? <Pin size={16} /> : <PinOff size={16} />}
          </button>
        ) : null}
        {!mobile ? (
          <button
            type="button"
            className="assistant-icon-button"
            title={maximized ? "Restore window" : "Maximize window"}
            aria-label={maximized ? "Restore Ranger" : "Maximize Ranger"}
            aria-pressed={maximized}
            onClick={() => setMaximized((current) => !current)}
          >
            {maximized ? <Minimize2 size={16} /> : <Maximize2 size={16} />}
          </button>
        ) : null}
        {mobile ? (
          <>
            {historySupported ? (
              <button
                type="button"
                className="assistant-icon-button"
                aria-label="Ranger chat history"
                title="History"
                disabled={historyBlocked}
                onClick={() => {
                  setView("chat");
                  setHistoryOpen(true);
                }}
              >
                <History size={16} aria-hidden="true" />
              </button>
            ) : null}
            <button
              type="button"
              className="assistant-icon-button"
              aria-label="New chat"
              title="New chat"
              disabled={historyBlocked || !snapshot?.messages.length}
              onClick={() => {
                setView("chat");
                setHistoryOpen(false);
                setConfirmNew(true);
              }}
            >
              <Plus size={16} aria-hidden="true" />
            </button>
          </>
        ) : null}
        <button
          type="button"
          className="assistant-icon-button"
          aria-label="Ranger settings"
          title="Open Ranger preferences"
          onClick={(event) =>
            onOpenSettings("Models & credentials", event.currentTarget)
          }
        >
          <Settings size={16} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="assistant-icon-button"
          aria-label="Close Ranger"
          title="Close"
          onClick={onClose}
        >
          <X size={16} />
        </button>
      </header>

      {displayedError ? (
        <div className="assistant-error" role="alert">
          <span>{displayedError}</span>
          <button
            type="button"
            className="ghost"
            disabled={!connected || state.loading}
            onClick={() => {
              setError(null);
              void refreshAssistant().catch(() => {});
            }}
          >
            <RefreshCw size={12} /> Refresh
          </button>
        </div>
      ) : null}
      {!snapshot ? (
        <div className="assistant-panel-empty">
          {state.loading ? (
            <LoaderCircle className="assistant-spinner" size={24} />
          ) : (
            <Compass size={24} aria-hidden="true" />
          )}
          <strong>
            {state.loading
              ? "Loading Ranger"
              : !connected
                ? "Waiting for the bridge"
                : !state.supported
                  ? "Update Roamgate to use Ranger"
                  : "Could not load Ranger"}
          </strong>
          <span>
            Ranger runs on the Roamgate bridge and stays available across
            workspaces.
          </span>
        </div>
      ) : view === "tasks" ? null : historySupported && historyOpen ? (
        <section
          className="assistant-chat-history"
          aria-label="Saved Ranger chats"
        >
          <div className="assistant-history-heading">
            <h3 ref={historyHeadingRef} tabIndex={-1}>
              History
            </h3>
            <button
              type="button"
              className="ghost"
              aria-label="Close Ranger chat history"
              onClick={() => setHistoryOpen(false)}
            >
              <ChevronLeft size={14} /> Chat
            </button>
          </div>
          <div className="assistant-history-body">
            {snapshot.messages.some((message) =>
              message.actions?.some((action) => action.status === "pending"),
            ) ? (
              <p>
                Opening a chat cancels this chat's unconfirmed action previews.
              </p>
            ) : null}
            {sessions.length ? (
              <ul>
                {sessions.map((session) => (
                  <li key={session.id}>
                    <button
                      type="button"
                      className="ghost"
                      title={session.title}
                      aria-pressed={session.id === snapshot.session_id}
                      disabled={
                        historyBlocked || session.id === snapshot.session_id
                      }
                      onClick={async () => {
                        if (
                          historyBlocked ||
                          session.id === snapshot.session_id
                        )
                          return;
                        if (
                          await run("select_session", {
                            session_id: session.id,
                          })
                        )
                          setHistoryOpen(false);
                      }}
                    >
                      <strong>{session.title}</strong>
                      <span>
                        <time dateTime={session.updated_at}>
                          {formatUiDateTime(session.updated_at)}
                        </time>
                        <span>
                          {session.id === snapshot.session_id
                            ? "Current"
                            : `${session.message_count} messages`}
                        </span>
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            ) : (
              <div className="assistant-panel-empty">
                <History size={24} aria-hidden="true" />
                <strong>No saved chats yet</strong>
                <span>Your conversations are saved automatically.</span>
              </div>
            )}
          </div>
        </section>
      ) : (
        <>
          {!mobile ? (
            <div className="assistant-chat-toolbar">
              {historySupported ? (
                <div className="assistant-chat-title">
                  <strong>{currentSession?.title ?? "New chat"}</strong>
                  <span
                    title={`${snapshot.config.provider} / ${snapshot.config.model}`}
                  >
                    {modelLabel}
                  </span>
                </div>
              ) : (
                <span
                  title={`${snapshot.config.provider} / ${snapshot.config.model}`}
                >
                  {modelLabel}
                </span>
              )}
              <button
                type="button"
                className="assistant-icon-button"
                aria-label="Search this chat"
                aria-pressed={searchOpen}
                title="Search"
                disabled={!snapshot.messages.length}
                onClick={() => setSearchOpen((shown) => !shown)}
              >
                <Search size={16} aria-hidden="true" />
              </button>
              {historySupported ? (
                <button
                  type="button"
                  className="assistant-icon-button"
                  aria-label="Ranger chat history"
                  title="History"
                  disabled={historyBlocked}
                  onClick={() => {
                    if (!historyBlocked) {
                      setHistoryOpen(true);
                    }
                  }}
                >
                  <History size={16} aria-hidden="true" />
                </button>
              ) : null}
              <button
                type="button"
                className="assistant-icon-button"
                aria-label="New chat"
                title="New chat"
                disabled={historyBlocked || !snapshot.messages.length}
                onClick={() => {
                  if (!historyBlocked && snapshot.messages.length)
                    setConfirmNew(true);
                }}
              >
                <Plus size={16} aria-hidden="true" />
              </button>
            </div>
          ) : null}
          {!ready || authPending || !scope.length ? (
            <details className="assistant-setup-notice" open={!mobile}>
              <summary>
                <Settings size={13} aria-hidden="true" />
                {authPending
                  ? "Complete provider sign-in"
                  : !ready
                    ? "Connect a model to chat"
                    : contextLoading
                      ? "Loading authorized workspaces"
                      : "Workspace access needed"}
                <ChevronDown size={13} aria-hidden="true" />
              </summary>
              <div className="assistant-setup-detail">
                <span>
                  {authPending
                    ? "Provider sign-in is in progress. Open model settings to continue."
                    : !ready
                      ? "Connect a provider and choose a model to send messages."
                      : !allWorkspacesAllowed &&
                          !snapshot.config.allowed_workspaces.length
                        ? "Allow at least one workspace to send messages."
                        : contextLoading
                          ? "Loading authorized workspaces"
                          : unavailableScopeMessage}
                </span>
                <button
                  type="button"
                  className="ghost"
                  onClick={(event) =>
                    onOpenSettings(
                      ready && !authPending
                        ? "Workspace access"
                        : "Models & credentials",
                      event.currentTarget,
                    )
                  }
                >
                  <Settings size={13} />{" "}
                  {ready && !authPending
                    ? "Workspace access"
                    : "Model settings"}
                </button>
              </div>
            </details>
          ) : null}
          <RangerChat
            snapshot={snapshot}
            connectionId={currentConnectionId}
            mobile={mobile}
            composerTarget={mobile ? mobileInputTarget : null}
            searchOpen={searchOpen}
            onSearchOpenChange={setSearchOpen}
            workspaces={permittedWorkspaces}
            currentWorkspace={
              currentWorkspaceId
                ? {
                    connection_id: currentConnectionId,
                    workspace_id: currentWorkspaceId,
                  }
                : undefined
            }
            onOpenMention={(target) => void openMention(target)}
            disabled={
              !connected
                ? "Ranger is reconnecting."
                : authPending
                  ? "Complete provider sign-in to chat."
                  : !ready
                    ? "Connect a model to chat."
                    : !scope.length && !contextLoading
                      ? unavailableScopeMessage
                      : null
            }
            blocked={operationBusy || (snapshot.running && !queueSupported)}
            executing={executing}
            extras={messageExtras}
            earlier={
              snapshot.earlier_messages ? (
                <button
                  type="button"
                  className="secondary-btn assistant-earlier-messages"
                  disabled={earlier.loading || !connected}
                  onClick={() => void earlier.loadEarlier()}
                >
                  {earlier.loading
                    ? "Loading earlier messages..."
                    : `Show earlier messages (${snapshot.earlier_messages})`}
                </button>
              ) : undefined
            }
            empty={
              <div className="assistant-panel-empty">
                <Compass size={24} aria-hidden="true" />
                <strong>What would you like to work on?</strong>
                <span>
                  Ask about progress or changes, or ask Ranger to propose
                  workspace and agent actions in your authorized workspaces.
                </span>
              </div>
            }
            onSend={sendRanger}
            onStop={() => void run("stop")}
            onRemoveQueued={(id) => run("queue.remove", { id })}
            onError={setError}
          >
            {composerControls}
          </RangerChat>
        </>
      )}
      {snapshot ? (
        <AssistantTasks
          active={view === "tasks"}
          requestedTask={connected && !state.loading ? requestedTask : null}
          onRequestedTaskHandled={onRequestedTaskHandled}
          snapshot={snapshot}
          connected={connected}
          workspaces={permittedWorkspaces}
          onOpenSettings={onOpenSettings}
          onOpenSource={onOpenSource}
        />
      ) : null}
      <ConfirmDialog
        open={confirmNew}
        title="Start a new Ranger chat?"
        message={
          historySupported
            ? "The current chat will be saved in History. Unconfirmed action previews will be cancelled. Your model connection and workspace permissions stay saved."
            : "The current conversation will be cleared. Unconfirmed action previews will be cancelled. Your model connection and workspace permissions stay saved."
        }
        confirmLabel="New chat"
        onConfirm={() => void run("new_session")}
        onClose={() => setConfirmNew(false)}
      />
    </aside>
  );
}

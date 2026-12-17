export const ASSISTANT_MAX_WORKSPACES = 512;
export const ASSISTANT_MAX_MENTIONS = 32;
export const ASSISTANT_MAX_CUSTOM_MODELS = 100;
export const ASSISTANT_MAX_TOOL_ARGUMENTS = 8_000;
export const ASSISTANT_MAX_TOOL_OUTPUT = 16_000;
export const ASSISTANT_MAX_THINKING = 16_000;
export const ASSISTANT_MAX_THINKING_STEPS = 64;
export const ASSISTANT_MAX_TOOL_DETAILS = 128_000;

export type AssistantWorkspaceRef = {
  connection_id: string;
  workspace_id: string;
};

export type AssistantWorkspace = AssistantWorkspaceRef & {
  connection_label: string;
  label: string;
  runtime_generation: number;
};

export type AssistantWorkspaceCatalog = {
  workspaces: AssistantWorkspace[];
  errors: string[];
  /** Current configured connections; absent on older bridges. */
  connection_ids?: string[];
  /** Connections whose workspace listings are complete and authoritative. */
  complete_connection_ids?: string[];
  truncated?: boolean;
};

type AssistantMentionBase = AssistantWorkspaceRef & {
  runtime_generation: number;
  connection_label: string;
  workspace_label: string;
  label: string;
};

export type AssistantMentionTarget =
  | (AssistantMentionBase & { kind: "workspace" })
  | (AssistantMentionBase & {
      kind: "agent";
      pane_id: string;
      terminal_id: string;
      agent: string;
      /** Opaque identity of the selected session and pane occupant. */
      agent_identity: string;
    });

export type AssistantMention = AssistantMentionTarget & {
  /** UTF-16 offsets of the exact @label marker in the message text. */
  start: number;
  end: number;
};

export type AssistantMentionCatalog = {
  targets: AssistantMentionTarget[];
  errors: string[];
  truncated?: boolean;
};

/** The provider whose turns run on the bridge's Claude Code (`claude`). */
export const CLAUDE_CODE_PROVIDER = "claude-code";

export const ASSISTANT_THINKING_LEVELS = [
  "off",
  "minimal",
  "low",
  "medium",
  "high",
  "xhigh",
  "max",
] as const;
export type AssistantThinkingLevel = (typeof ASSISTANT_THINKING_LEVELS)[number];

export function isAssistantThinkingLevel(
  value: unknown,
): value is AssistantThinkingLevel {
  return ASSISTANT_THINKING_LEVELS.some((level) => level === value);
}

export type AssistantConfig = {
  provider: string;
  model: string;
  thinking_level?: AssistantThinkingLevel;
  credential_source: "assistant" | "pi";
  allowed_workspaces: AssistantWorkspaceRef[];
  approval_mode?: "manual" | "auto";
  /** Explicit all-workspace consent; legacy auto alone retains selected scope. */
  workspace_scope?: "all";
};

/** Compare selection rather than stream revisions to detect stale browser writes. */
export type AssistantChatSelection = Pick<
  AssistantConfig,
  "provider" | "model" | "credential_source" | "thinking_level"
> & { instance_id: string };

export const ASSISTANT_MODEL_APIS = [
  "openai-completions",
  "openai-responses",
  "anthropic-messages",
] as const;
export type AssistantModelApi = (typeof ASSISTANT_MODEL_APIS)[number];
export type AssistantModelConnection = {
  provider: string;
  model: string;
  models?: string[];
  /** Explicit capability for every submitted model; omitted preserves declarations. */
  reasoning?: boolean;
  /** Explicit supported efforts for every submitted model; omitted preserves maps. */
  thinking_levels?: AssistantThinkingLevel[];
  base_url: string;
  api: AssistantModelApi;
  api_key?: string;
  credential_source: AssistantConfig["credential_source"];
};

export function isAssistantModelApi(
  value: unknown,
): value is AssistantModelApi {
  return ASSISTANT_MODEL_APIS.some((api) => api === value);
}

export function isAssistantModelEndpoint(value: unknown): value is string {
  if (
    typeof value !== "string" ||
    value.length > 2000 ||
    /[\u0000-\u0020\u007f]/.test(value)
  )
    return false;
  try {
    const url = new URL(value);
    return (
      (url.protocol === "https:" || url.protocol === "http:") &&
      !!url.hostname &&
      !url.username &&
      !url.password &&
      !url.search &&
      !url.hash &&
      !value.includes("$")
    );
  } catch {
    return false;
  }
}

export type AssistantSource = AssistantWorkspaceRef & {
  id: string;
  title: string;
  kind: "status" | "history" | "diff" | "terminal";
  runtime_generation: number;
  pane_id?: string;
  read_at: string;
};

export type AssistantToolActivity = {
  id: string;
  name: string;
  status: "running" | "completed" | "failed";
  arguments?: string;
  output?: string;
  /** A finished call whose arguments and output stay on the server, read
   * with bridge.assistant.tool. */
  details?: true;
};

export type AssistantActionKind =
  | "create_workspace"
  | "create_worktree"
  | "create_tab"
  | "split_pane"
  | "start_agent"
  | "send_prompt"
  | "close_workspace"
  | "close_pane"
  | "close_agent";

export type AssistantAction = Omit<AssistantWorkspace, "label"> & {
  workspace_label: string;
  id: string;
  kind: AssistantActionKind;
  status:
    | "pending"
    | "executing"
    | "succeeded"
    | "failed"
    | "uncertain"
    | "cancelled";
  created_at: string;
  params: Record<string, string>;
  summary: string;
  detail: string;
};

export type AssistantMessage = {
  id: string;
  role: "user" | "assistant";
  text: string;
  /**
   * Model reasoning shown with an assistant reply, one entry per model call
   * that shared reasoning, oldest first. Steps are numbered in this order;
   * older reasoning is dropped first to fit the size limit.
   */
  thinking?: string[];
  /** Earlier steps dropped entirely, so the first entry is step N + 1. */
  thinking_skipped?: number;
  /** Set when earlier reasoning was dropped or cut to fit the size limit. */
  thinking_truncated?: true;
  mentions?: AssistantMention[];
  sent_at: string;
  tools: AssistantToolActivity[];
  sources: AssistantSource[];
  actions?: AssistantAction[];
  task_proposals?: AssistantTaskProposal[];
  /** What the reply put on screen, for the browser that asked. */
  show?: AssistantShow;
  /** Why the turn ended without the reply: the reply's, shown on it. */
  error?: string;
};

/**
 * A workspace, or a pane in it, a reply showed in Roamgate: only the browser
 * that sent `request_id` switches to it.
 */
export type AssistantShow = AssistantWorkspaceRef & {
  pane_id?: string;
  request_id: string;
};

export type AssistantTaskSchedule =
  | { type: "once"; at: string }
  | { type: "interval"; minutes: number }
  | { type: "daily"; time: string; timezone: string };

export type AssistantTaskInput = {
  title: string;
  prompt: string;
  mentions?: AssistantMentionTarget[];
  scope: AssistantWorkspaceRef[];
  /**
   * Every workspace Ranger may use when a run starts, new ones included:
   * `scope` is then the list as of the last run (or creation).
   */
  all_workspaces?: true;
  schedule: AssistantTaskSchedule;
  notification_mode?: "status" | "agent";
};

export type AssistantNotificationInput = {
  event_key: string;
  kind: "completed" | "attention";
  title: string;
  body: string;
};

export type AssistantNotificationReceipt = AssistantNotificationInput & {
  run_id: string;
  created_at: string;
  scope_key: string;
};

export type AssistantTaskRun = {
  id: string;
  task_id: string;
  status: "queued" | "running" | "waiting" | "succeeded" | "failed" | "stopped";
  scheduled_at: string;
  started_at?: string;
  finished_at?: string;
  error: string | null;
  /** What the run left out, such as workspaces past the limit. */
  notice?: string;
};

export type AssistantTaskNotification = {
  task_id: string;
  run_id: string;
  status: "succeeded" | "failed" | "waiting";
  title: string;
  body: string;
};

export function isAssistantTaskNotification(
  value: unknown,
): value is AssistantTaskNotification {
  const uuid = /^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/;
  return (
    record(value) &&
    text(value.task_id) &&
    uuid.test(value.task_id) &&
    text(value.run_id) &&
    uuid.test(value.run_id) &&
    (value.status === "succeeded" ||
      value.status === "failed" ||
      value.status === "waiting") &&
    text(value.title) &&
    !!value.title.trim() &&
    value.title.length <= 200 &&
    text(value.body) &&
    value.body.length <= 400
  );
}

export type AssistantTask = AssistantTaskInput & {
  id: string;
  status: "active" | "paused" | "cancelled";
  created_at: string;
  updated_at: string;
  next_run_at: string | null;
  workspaces: AssistantWorkspace[];
  model: { provider: string; id: string };
  approval_mode?: "manual" | "auto";
  current_run?: AssistantTaskRun;
  last_run?: AssistantTaskRun;
};

export type AssistantTaskRunDetail = AssistantTaskRun & {
  messages: AssistantMessage[];
};

export type AssistantTaskDetail = {
  task: AssistantTask;
  runs: AssistantTaskRun[];
  run?: AssistantTaskRunDetail;
};

export type AssistantTaskOperation =
  | "create"
  | "update"
  | "pause"
  | "resume"
  | "cancel"
  | "delete";

export type AssistantTaskProposal = AssistantTaskInput & {
  operation?: AssistantTaskOperation;
  detail?: string;
  id: string;
  status: "pending" | "confirmed" | "cancelled";
  created_at: string;
  task_id?: string;
};

export type AssistantAuthState = {
  id: string;
  provider: string;
  status: "waiting" | "working" | "completed" | "failed";
  message: string;
  url?: string;
  user_code?: string;
  prompt?: {
    id: string;
    type: "text" | "secret" | "select" | "manual_code";
    message: string;
    options?: { id: string; label: string }[];
  };
};

export const ASSISTANT_MAX_QUEUED = 8;

/**
 * A message sent while Ranger was answering. A steer joins the current turn
 * after its next tool round; a follow-up waits for the answer and then starts
 * the next turn. A steer that misses the turn becomes a follow-up.
 */
export type AssistantQueuedMessage = {
  id: string;
  mode: "steer" | "follow_up";
  text: string;
  mentions?: AssistantMention[];
  sent_at: string;
};

export type AssistantSessionSummary = {
  id: string;
  title: string;
  created_at: string;
  updated_at: string;
  message_count: number;
};

export type AssistantSnapshot = {
  chat_selection?: true;
  instance_id: string;
  revision: number;
  session_id?: string;
  sessions?: AssistantSessionSummary[];
  config: AssistantConfig;
  providers: {
    id: string;
    label: string;
    methods: ("api_key" | "oauth")[];
    configured: boolean;
    credential_method?: "api_key" | "oauth";
    custom?: { base_url: string; api: AssistantModelApi };
  }[];
  models: {
    provider: string;
    id: string;
    label: string;
    thinking_levels?: AssistantThinkingLevel[];
    default_thinking_level?: AssistantThinkingLevel;
    custom?: {
      base_url: string;
      api: AssistantModelApi;
      reasoning?: boolean;
    };
  }[];
  messages: AssistantMessage[];
  /** How many older messages the chat holds before messages, read with
   * bridge.assistant.messages. */
  earlier_messages?: number;
  /** Messages waiting for the running turn, oldest first. */
  queue?: AssistantQueuedMessage[];
  /** After Stop, a failure or a chat switch, the queue waits for the user. */
  queue_held?: true;
  running: boolean;
  error: string | null;
  auth: AssistantAuthState | null;
  tasks?: AssistantTask[];
  /** Ranger's chat kept open and reachable from the Claude app. */
  remote_control?: AssistantRemoteControl;
};

/**
 * Ranger's Claude Code session kept open with Remote Control on
 * (settings.json's ranger.remote_control): its name in the Claude app, the
 * account it runs on, and where it stands.
 */
export type AssistantRemoteControl = {
  state: "off" | "starting" | "connecting" | "connected" | "failed";
  name: string;
  account?: string;
  session_url?: string;
  detail?: string;
};

function record(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

function text(value: unknown): value is string {
  return typeof value === "string";
}

function workspaceRef(value: unknown): value is AssistantWorkspaceRef {
  return (
    record(value) &&
    text(value.connection_id) &&
    value.connection_id.length > 0 &&
    text(value.workspace_id) &&
    value.workspace_id.length > 0
  );
}

function generation(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function mentionText(value: unknown, max = 200): value is string {
  return (
    text(value) &&
    !!value.trim() &&
    value.length <= max &&
    !/[\u0000-\u001f\u007f]/.test(value)
  );
}

export function isAssistantMentionTarget(
  value: unknown,
): value is AssistantMentionTarget {
  return (
    record(value) &&
    mentionText(value.connection_id, 500) &&
    mentionText(value.workspace_id, 500) &&
    generation(value.runtime_generation) &&
    mentionText(value.connection_label) &&
    mentionText(value.workspace_label) &&
    mentionText(value.label) &&
    Object.keys(value).every((key) =>
      [
        "kind",
        "connection_id",
        "workspace_id",
        "runtime_generation",
        "connection_label",
        "workspace_label",
        "label",
        ...(value.kind === "agent"
          ? ["pane_id", "terminal_id", "agent", "agent_identity"]
          : []),
      ].includes(key),
    ) &&
    (value.kind === "workspace" ||
      (value.kind === "agent" &&
        mentionText(value.pane_id, 500) &&
        mentionText(value.terminal_id, 500) &&
        mentionText(value.agent) &&
        text(value.agent_identity) &&
        /^[a-f0-9]{64}$/.test(value.agent_identity)))
  );
}

export function isAssistantMentionCatalog(
  value: unknown,
): value is AssistantMentionCatalog {
  return (
    record(value) &&
    Array.isArray(value.targets) &&
    value.targets.length <= ASSISTANT_MAX_WORKSPACES + 200 &&
    value.targets.every(isAssistantMentionTarget) &&
    Array.isArray(value.errors) &&
    value.errors.every(text) &&
    (value.truncated === undefined || typeof value.truncated === "boolean")
  );
}

export function isAssistantMentions(
  value: unknown,
  messageText: string,
): value is AssistantMention[] {
  if (!Array.isArray(value) || value.length > ASSISTANT_MAX_MENTIONS)
    return false;
  let previousEnd = 0;
  return value.every((mention) => {
    if (!record(mention)) return false;
    const { start, end, ...target } = mention;
    if (
      !isAssistantMentionTarget(target) ||
      typeof start !== "number" ||
      typeof end !== "number" ||
      !Number.isSafeInteger(start) ||
      !Number.isSafeInteger(end) ||
      start < previousEnd ||
      end <= start ||
      end > messageText.length ||
      messageText.slice(start, end) !== `@${target.label}`
    )
      return false;
    previousEnd = end;
    return true;
  });
}

function timestamp(value: unknown): value is string {
  return text(value) && Number.isFinite(Date.parse(value));
}

export function isAssistantTaskInput(
  value: unknown,
): value is AssistantTaskInput {
  if (
    !record(value) ||
    !text(value.title) ||
    !value.title.trim() ||
    value.title.length > 100 ||
    !text(value.prompt) ||
    !value.prompt.trim() ||
    value.prompt.length > 32_000 ||
    (value.mentions !== undefined &&
      (!Array.isArray(value.mentions) ||
        value.mentions.length > ASSISTANT_MAX_MENTIONS ||
        !value.mentions.every(isAssistantMentionTarget))) ||
    (value.notification_mode !== undefined &&
      value.notification_mode !== "status" &&
      value.notification_mode !== "agent") ||
    !Array.isArray(value.scope) ||
    !value.scope.length ||
    value.scope.length > ASSISTANT_MAX_WORKSPACES ||
    !value.scope.every(workspaceRef) ||
    new Set(
      value.scope.map((ref) =>
        JSON.stringify([ref.connection_id, ref.workspace_id]),
      ),
    ).size !== value.scope.length ||
    !record(value.schedule)
  )
    return false;
  const scope = value.scope;
  if (
    value.mentions !== undefined &&
    value.mentions.some(
      (mention) =>
        !scope.some(
          (ref) =>
            ref.connection_id === mention.connection_id &&
            ref.workspace_id === mention.workspace_id,
        ),
    )
  )
    return false;
  const schedule = value.schedule;
  if (schedule.type === "once") return timestamp(schedule.at);
  if (schedule.type === "interval")
    return (
      typeof schedule.minutes === "number" &&
      Number.isSafeInteger(schedule.minutes) &&
      schedule.minutes >= 1 &&
      schedule.minutes <= 525600
    );
  if (
    schedule.type !== "daily" ||
    !text(schedule.time) ||
    !/^([01]\d|2[0-3]):[0-5]\d$/.test(schedule.time) ||
    !text(schedule.timezone) ||
    schedule.timezone.length > 100
  )
    return false;
  try {
    new Intl.DateTimeFormat("en", { timeZone: schedule.timezone });
    return true;
  } catch {
    return false;
  }
}

function taskRun(value: unknown): value is AssistantTaskRun {
  return (
    record(value) &&
    text(value.id) &&
    !!value.id &&
    text(value.task_id) &&
    !!value.task_id &&
    ["queued", "running", "waiting", "succeeded", "failed", "stopped"].includes(
      String(value.status),
    ) &&
    timestamp(value.scheduled_at) &&
    (value.started_at === undefined || timestamp(value.started_at)) &&
    (value.finished_at === undefined || timestamp(value.finished_at)) &&
    (value.error === null || text(value.error)) &&
    (value.notice === undefined || text(value.notice))
  );
}

function task(value: unknown): value is AssistantTask {
  if (!isAssistantTaskInput(value)) return false;
  const data: Record<string, unknown> = value;
  return (
    text(data.id) &&
    (data.approval_mode === undefined ||
      data.approval_mode === "manual" ||
      data.approval_mode === "auto") &&
    !!data.id &&
    ["active", "paused", "cancelled"].includes(String(data.status)) &&
    timestamp(data.created_at) &&
    timestamp(data.updated_at) &&
    (data.next_run_at === null || timestamp(data.next_run_at)) &&
    record(data.model) &&
    text(data.model.provider) &&
    text(data.model.id) &&
    Array.isArray(data.workspaces) &&
    data.workspaces.length === value.scope.length &&
    data.workspaces.every(
      (workspace) =>
        record(workspace) &&
        text(workspace.label) &&
        text(workspace.connection_label) &&
        generation(workspace.runtime_generation) &&
        workspaceRef(workspace),
    ) &&
    (data.current_run === undefined ||
      (taskRun(data.current_run) && data.current_run.task_id === data.id)) &&
    (data.last_run === undefined ||
      (taskRun(data.last_run) && data.last_run.task_id === data.id))
  );
}

function taskProposal(value: unknown): value is AssistantTaskProposal {
  if (!isAssistantTaskInput(value)) return false;
  const data: Record<string, unknown> = value;
  return (
    text(data.id) &&
    !!data.id &&
    text(data.status) &&
    ["pending", "confirmed", "cancelled"].includes(data.status) &&
    timestamp(data.created_at) &&
    (data.task_id === undefined || text(data.task_id)) &&
    (data.detail === undefined ||
      (text(data.detail) && data.detail.length <= 2000)) &&
    (data.operation === undefined ||
      (text(data.operation) &&
        ["create", "update", "pause", "resume", "cancel", "delete"].includes(
          String(data.operation),
        ) &&
        (data.operation === "create" ||
          (text(data.task_id) && !!data.task_id))))
  );
}

export function isAssistantTaskDetail(
  value: unknown,
): value is AssistantTaskDetail {
  if (
    !record(value) ||
    !task(value.task) ||
    !Array.isArray(value.runs) ||
    value.runs.length > 20
  )
    return false;
  const taskId = value.task.id;
  const runs = value.runs;
  if (!runs.every((run) => taskRun(run) && run.task_id === taskId))
    return false;
  const run = value.run;
  return (
    run === undefined ||
    (record(run) &&
      Array.isArray(run.messages) &&
      run.messages.length <= 80 &&
      run.messages.every(isAssistantMessage) &&
      taskRun(run) &&
      run.task_id === taskId &&
      runs.some((entry) => entry.id === run.id))
  );
}

function action(value: unknown): value is AssistantAction {
  return (
    record(value) &&
    workspaceRef({
      connection_id: value.connection_id,
      workspace_id: value.workspace_id,
    }) &&
    text(value.id) &&
    !!value.id &&
    text(value.kind) &&
    [
      "create_workspace",
      "create_worktree",
      "create_tab",
      "split_pane",
      "start_agent",
      "send_prompt",
      "close_workspace",
      "close_pane",
      "close_agent",
    ].includes(String(value.kind)) &&
    text(value.status) &&
    [
      "pending",
      "executing",
      "succeeded",
      "failed",
      "uncertain",
      "cancelled",
    ].includes(String(value.status)) &&
    generation(value.runtime_generation) &&
    text(value.connection_label) &&
    text(value.workspace_label) &&
    text(value.created_at) &&
    text(value.summary) &&
    text(value.detail) &&
    record(value.params) &&
    Object.keys(value.params).length <= 8 &&
    Object.values(value.params).every(
      (entry) => text(entry) && entry.length <= 20_000,
    )
  );
}

export function isAssistantShow(value: unknown): value is AssistantShow {
  return (
    record(value) &&
    text(value.connection_id) &&
    text(value.workspace_id) &&
    (value.pane_id === undefined || text(value.pane_id)) &&
    text(value.request_id) &&
    Object.keys(value).every((key) =>
      ["connection_id", "workspace_id", "pane_id", "request_id"].includes(key),
    )
  );
}

/** The longest error a reply keeps (`AssistantMessage.error`). */
export const ASSISTANT_MAX_MESSAGE_ERROR = 2_000;

export function isAssistantMessage(value: unknown): value is AssistantMessage {
  return (
    record(value) &&
    (value.show === undefined || isAssistantShow(value.show)) &&
    (value.error === undefined ||
      (text(value.error) &&
        value.error.length <= ASSISTANT_MAX_MESSAGE_ERROR)) &&
    text(value.id) &&
    (value.role === "user" || value.role === "assistant") &&
    text(value.text) &&
    (value.thinking === undefined ||
      (Array.isArray(value.thinking) &&
        value.thinking.length <= ASSISTANT_MAX_THINKING_STEPS &&
        value.thinking.every(text) &&
        value.thinking.join("").length <= ASSISTANT_MAX_THINKING)) &&
    (value.thinking_skipped === undefined ||
      (Number.isSafeInteger(value.thinking_skipped) &&
        Number(value.thinking_skipped) >= 0)) &&
    (value.thinking_truncated === undefined ||
      value.thinking_truncated === true) &&
    (value.mentions === undefined ||
      isAssistantMentions(value.mentions, value.text)) &&
    text(value.sent_at) &&
    (value.actions === undefined ||
      (Array.isArray(value.actions) &&
        value.actions.length <= 8 &&
        value.actions.every(action))) &&
    Array.isArray(value.tools) &&
    value.tools.every(
      (tool) =>
        record(tool) &&
        text(tool.id) &&
        text(tool.name) &&
        (tool.arguments === undefined ||
          (text(tool.arguments) &&
            tool.arguments.length <= ASSISTANT_MAX_TOOL_ARGUMENTS)) &&
        (tool.output === undefined ||
          (text(tool.output) &&
            tool.output.length <= ASSISTANT_MAX_TOOL_OUTPUT)) &&
        (tool.details === undefined || tool.details === true) &&
        ["running", "completed", "failed"].includes(String(tool.status)),
    ) &&
    Array.isArray(value.sources) &&
    value.sources.every(
      (source) =>
        record(source) &&
        text(source.connection_id) &&
        source.connection_id.length > 0 &&
        text(source.workspace_id) &&
        source.workspace_id.length > 0 &&
        text(source.id) &&
        text(source.title) &&
        ["status", "history", "diff", "terminal"].includes(
          String(source.kind),
        ) &&
        generation(source.runtime_generation) &&
        (source.pane_id === undefined || text(source.pane_id)) &&
        text(source.read_at),
    ) &&
    (value.task_proposals === undefined ||
      (Array.isArray(value.task_proposals) &&
        value.task_proposals.length <= 8 &&
        value.task_proposals.every(taskProposal)))
  );
}

export function isAssistantQueue(
  value: unknown,
): value is AssistantQueuedMessage[] {
  return (
    Array.isArray(value) &&
    value.length <= ASSISTANT_MAX_QUEUED &&
    value.every(
      (item) =>
        record(item) &&
        text(item.id) &&
        item.id.length > 0 &&
        item.id.length <= 500 &&
        (item.mode === "steer" || item.mode === "follow_up") &&
        text(item.text) &&
        item.text.length > 0 &&
        item.text.length <= 20_000 &&
        (item.mentions === undefined ||
          isAssistantMentions(item.mentions, item.text)) &&
        timestamp(item.sent_at),
    ) &&
    new Set(value.map((item) => item.id)).size === value.length
  );
}

export function isAssistantSnapshot(
  value: unknown,
): value is AssistantSnapshot {
  if (!record(value) || !record(value.config)) return false;
  const config = value.config;
  if (
    !text(value.instance_id) ||
    !value.instance_id ||
    !generation(value.revision) ||
    (value.chat_selection !== undefined && value.chat_selection !== true) ||
    (value.session_id === undefined) !== (value.sessions === undefined) ||
    (value.session_id !== undefined &&
      (!text(value.session_id) ||
        !/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(
          value.session_id,
        ))) ||
    (value.sessions !== undefined &&
      (!Array.isArray(value.sessions) ||
        !value.sessions.every(
          (session) =>
            record(session) &&
            text(session.id) &&
            /^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(session.id) &&
            text(session.title) &&
            session.title.length > 0 &&
            session.title.length <= 80 &&
            text(session.created_at) &&
            Number.isFinite(Date.parse(session.created_at)) &&
            text(session.updated_at) &&
            Number.isFinite(Date.parse(session.updated_at)) &&
            generation(session.message_count) &&
            session.message_count <= 80,
        ) ||
        new Set(value.sessions.map((session) => session.id)).size !==
          value.sessions.length ||
        (value.session_id !== undefined &&
          !value.sessions.some(
            (session) => session.id === value.session_id,
          )))) ||
    typeof value.running !== "boolean" ||
    (value.error !== null && !text(value.error)) ||
    !text(config.provider) ||
    !text(config.model) ||
    (config.thinking_level !== undefined &&
      !isAssistantThinkingLevel(config.thinking_level)) ||
    !["assistant", "pi"].includes(String(config.credential_source)) ||
    (config.approval_mode !== undefined &&
      config.approval_mode !== "manual" &&
      config.approval_mode !== "auto") ||
    (config.workspace_scope !== undefined &&
      config.workspace_scope !== "all") ||
    !Array.isArray(config.allowed_workspaces) ||
    config.allowed_workspaces.length > ASSISTANT_MAX_WORKSPACES ||
    !config.allowed_workspaces.every(workspaceRef) ||
    !Array.isArray(value.providers) ||
    !value.providers.every(
      (provider) =>
        record(provider) &&
        text(provider.id) &&
        text(provider.label) &&
        typeof provider.configured === "boolean" &&
        (provider.credential_method === undefined ||
          provider.credential_method === "api_key" ||
          provider.credential_method === "oauth") &&
        (provider.custom === undefined ||
          (record(provider.custom) &&
            isAssistantModelEndpoint(provider.custom.base_url) &&
            isAssistantModelApi(provider.custom.api))) &&
        Array.isArray(provider.methods) &&
        provider.methods.every(
          (method) => method === "api_key" || method === "oauth",
        ),
    ) ||
    !Array.isArray(value.models) ||
    !value.models.every(
      (model) =>
        record(model) &&
        text(model.provider) &&
        text(model.id) &&
        text(model.label) &&
        (model.thinking_levels === undefined ||
          (Array.isArray(model.thinking_levels) &&
            model.thinking_levels.every(isAssistantThinkingLevel) &&
            new Set(model.thinking_levels).size ===
              model.thinking_levels.length)) &&
        (model.default_thinking_level === undefined ||
          (isAssistantThinkingLevel(model.default_thinking_level) &&
            Array.isArray(model.thinking_levels) &&
            model.thinking_levels.includes(model.default_thinking_level))) &&
        (model.custom === undefined ||
          (record(model.custom) &&
            isAssistantModelEndpoint(model.custom.base_url) &&
            isAssistantModelApi(model.custom.api) &&
            (model.custom.reasoning === undefined ||
              typeof model.custom.reasoning === "boolean"))),
    ) ||
    (value.tasks !== undefined &&
      (!Array.isArray(value.tasks) ||
        value.tasks.length > 50 ||
        !value.tasks.every(task) ||
        new Set(value.tasks.map((task) => task.id)).size !==
          value.tasks.length)) ||
    !Array.isArray(value.messages) ||
    !value.messages.every(isAssistantMessage) ||
    (value.queue !== undefined && !isAssistantQueue(value.queue)) ||
    (value.queue_held !== undefined && value.queue_held !== true) ||
    (value.earlier_messages !== undefined &&
      (!Number.isSafeInteger(value.earlier_messages) ||
        (value.earlier_messages as number) < 1))
  )
    return false;
  if (value.auth === null) return true;
  const auth = value.auth;
  if (
    !record(auth) ||
    !text(auth.id) ||
    !text(auth.provider) ||
    !["waiting", "working", "completed", "failed"].includes(
      String(auth.status),
    ) ||
    !text(auth.message) ||
    (auth.url !== undefined && !text(auth.url)) ||
    (auth.user_code !== undefined && !text(auth.user_code))
  )
    return false;
  if (auth.prompt === undefined) return true;
  const prompt = auth.prompt;
  return (
    record(prompt) &&
    text(prompt.id) &&
    text(prompt.message) &&
    ["text", "secret", "select", "manual_code"].includes(String(prompt.type)) &&
    (prompt.options === undefined ||
      (Array.isArray(prompt.options) &&
        prompt.options.every(
          (option) => record(option) && text(option.id) && text(option.label),
        )))
  );
}

import TOOL_CATALOG from "../../../contract/tools/catalog.json";
import { Type } from "typebox";
import { Value } from "typebox/value";
import {
  ASSISTANT_MAX_WORKSPACES,
  type AssistantNotificationInput,
  type AssistantSource,
} from "../../../shared/assistant";
import { RANGER_THREAD_TOOL } from "../../../shared/rangerChat";
import { AssistantUserError, surfaceAssistantUserError } from "./errors";

export const ASSISTANT_DEFAULT_TERMINAL_LINES = 120;
export const ASSISTANT_MAX_TERMINAL_LINES = 1000;
const UNIX_ONLY_NOTE =
  'Unavailable for workspaces that workspace_status reports with remote_platform "windows".';

export type WorkspaceToolKind = (typeof workspaceTools)[number]["kind"];
export type WorkspaceToolResult = {
  text: string;
  sources?: AssistantSource[];
};
export type WorkspaceToolReader = (
  kind: WorkspaceToolKind,
  params: Record<string, unknown>,
  signal?: AbortSignal,
) => Promise<WorkspaceToolResult>;
export type ActionToolKind = (typeof actionTools)[number]["kind"];
export type ActionToolProposer = (
  kind: ActionToolKind,
  params: Record<string, unknown>,
  signal?: AbortSignal,
) => Promise<WorkspaceToolResult>;
export type TaskToolKind = (typeof taskTools)[number]["kind"];
export type TaskToolHandler = (
  kind: TaskToolKind,
  params: Record<string, unknown>,
  signal?: AbortSignal,
) => Promise<WorkspaceToolResult>;
export type NotificationToolSender = (
  input: AssistantNotificationInput,
  signal?: AbortSignal,
) => Promise<WorkspaceToolResult>;

export function pagedTool<
  T extends {
    name: string;
    description: string;
    parameters: ReturnType<typeof Type.Object>;
  },
>(tool: T): T {
  const entry = TOOL_CATALOG.tables.ranger.tools.find(
    (entry) => entry.name === tool.name,
  );
  if (!entry) throw new Error(`Missing Ranger tool ${tool.name}`);
  return {
    ...tool,
    description: entry.description,
    parameters: entry.input_schema as unknown as T["parameters"],
  };
}

export const workspaceTools = (
  ["status", "history", "diff", "terminal"] as const
)
  .map((kind) => ({
    name: `workspace_${kind}` as const,
    kind,
    label: `Read workspace ${kind}`,
    description:
      kind === "status"
        ? "List authorized workspaces, panes, agents and task status. A pane whose session a usage limit stopped has usage_limit: when the limit resets and when Roamgate resumes it (null: the user resumes it). Omit identifiers to list the authorized scope."
        : kind === "terminal"
          ? `Read recent terminal output from an authorized workspace. Use identifiers from workspace_status. Choose lines from 1 to ${ASSISTANT_MAX_TERMINAL_LINES} (default ${ASSISTANT_DEFAULT_TERMINAL_LINES}); request more when earlier context is needed. Available output depends on Herdr support and agent state; application-owned history may remain unavailable. Results retain at most 32,000 newest characters and indicate truncation.`
          : kind === "diff"
            ? `Read working-tree changes from an authorized workspace. Use identifiers from workspace_status. Omit path to list changed files, then pass an entry's path and kind to read its diff. Supported kinds are staged, unstaged, untracked and conflicted; omitting kind reads unstaged changes. ${UNIX_ONLY_NOTE}`
            : `Read ${kind} from an authorized workspace. Use identifiers from workspace_status. ${UNIX_ONLY_NOTE}`,
    parameters: Type.Object(
      {
        connection_id: Type.Optional(Type.String()),
        workspace_id: Type.Optional(Type.String()),
        ...(kind === "history" || kind === "terminal"
          ? { pane_id: Type.String() }
          : {}),
        ...(kind === "diff"
          ? {
              path: Type.Optional(Type.String()),
              kind: Type.Optional(
                Type.Union([
                  Type.Literal("staged"),
                  Type.Literal("unstaged"),
                  Type.Literal("untracked"),
                  Type.Literal("conflicted"),
                ]),
              ),
            }
          : {}),
        ...(kind === "terminal"
          ? {
              lines: Type.Optional(
                Type.Integer({
                  minimum: 1,
                  maximum: ASSISTANT_MAX_TERMINAL_LINES,
                  default: ASSISTANT_DEFAULT_TERMINAL_LINES,
                }),
              ),
            }
          : {}),
      },
      { additionalProperties: false },
    ),
  }))
  .map(pagedTool);

const actionTarget = {
  connection_id: Type.String(),
  workspace_id: Type.String(),
};

const taskSchedule = Type.Union([
  Type.Object(
    { type: Type.Literal("once"), at: Type.String() },
    { additionalProperties: false },
  ),
  Type.Object(
    {
      type: Type.Literal("interval"),
      minutes: Type.Integer({ minimum: 1, maximum: 525600 }),
    },
    { additionalProperties: false },
  ),
  Type.Object(
    {
      type: Type.Literal("daily"),
      time: Type.String({ pattern: "^([01][0-9]|2[0-3]):[0-5][0-9]$" }),
      timezone: Type.String({ minLength: 1, maxLength: 100 }),
    },
    { additionalProperties: false },
  ),
]);

export const taskTools = (
  [
    {
      name: "list_ranger_tasks",
      kind: "list",
      label: "Read Ranger tasks",
      description:
        "List scheduled Ranger tasks in this turn's authorized scope and the current time and timezone. Use the current time before interpreting relative dates.",
      parameters: Type.Object({}, { additionalProperties: false }),
    },
    {
      name: "propose_ranger_task",
      kind: "create",
      label: "Propose a scheduled task",
      description:
        "Propose a Ranger task with an exact prompt, authorized workspace scope and schedule. Selected workspace and Agent reference identities within that scope are preserved for monitoring. A once schedule uses a future UTC ISO 8601 timestamp ending in Z. A daily schedule uses HH:mm and an IANA timezone; skipped DST times do not run and repeated times run once. An interval starts the given number of minutes after confirmation. Choose notification_mode agent for monitoring and follow-up requests: Ranger can notify only on meaningful requested outcomes or needed input, with its own title and body. The default status mode sends fixed run status notifications. Returns a pending preview: the task is enabled only when the user clicks Confirm. Scheduled tasks may read and propose operations; they never automatically confirm management actions. Ask the user if their schedule or timezone is ambiguous. Set all_workspaces when the user wants the task to cover every workspace, including ones created later: each run then uses every workspace Ranger may use at that time. scope is still required: give the workspaces to cover now; each run replaces it with those it covers.",
      parameters: Type.Object(
        {
          title: Type.String({ minLength: 1, maxLength: 100 }),
          prompt: Type.String({ minLength: 1, maxLength: 32_000 }),
          notification_mode: Type.Optional(
            Type.Union([Type.Literal("status"), Type.Literal("agent")]),
          ),
          scope: Type.Array(
            Type.Object(actionTarget, { additionalProperties: false }),
            { minItems: 1, maxItems: ASSISTANT_MAX_WORKSPACES },
          ),
          all_workspaces: Type.Optional(Type.Literal(true)),
          schedule: taskSchedule,
        },
        { additionalProperties: false },
      ),
    },
    {
      name: "propose_ranger_task_update",
      kind: "update",
      label: "Propose a task edit",
      description:
        "Propose edits to a scheduled Ranger task from list_ranger_tasks. Supply only fields to change. Preserves its workspace scope, model and bound Agent identities; changing those settings is unavailable through this tool. Never increases its approval mode; manual confirmation requires future workspace actions to be confirmed. Editing a paused task does not resume it. Returns a pending preview: the operation is applied only when the user clicks Confirm.",
      parameters: Type.Object(
        {
          task_id: Type.String({ minLength: 1 }),
          title: Type.Optional(Type.String({ minLength: 1, maxLength: 100 })),
          prompt: Type.Optional(
            Type.String({ minLength: 1, maxLength: 32_000 }),
          ),
          schedule: Type.Optional(taskSchedule),
          notification_mode: Type.Optional(
            Type.Union([Type.Literal("status"), Type.Literal("agent")]),
          ),
        },
        { additionalProperties: false, minProperties: 2 },
      ),
    },
    ...(["pause", "resume", "cancel", "delete"] as const).map((kind) => ({
      name: `propose_ranger_task_${kind}` as const,
      kind,
      label: `Propose task ${kind}`,
      description: `${
        kind === "pause"
          ? "Pause future scheduled dispatch of a Ranger task while allowing its already-started run to finish."
          : kind === "resume"
            ? "Resume a paused Ranger task. Cancelled tasks cannot resume."
            : kind === "cancel"
              ? "Cancel a Ranger task permanently, stopping its active run and all future scheduled dispatch. Keeps its history."
              : "Delete an already cancelled Ranger task and its private run history. The task must have no remaining active or draining run. This cannot be undone."
      } Use task_id from list_ranger_tasks. Returns a pending preview: the operation is applied only when the user clicks Confirm.`,
      parameters: Type.Object(
        { task_id: Type.String({ minLength: 1 }) },
        { additionalProperties: false },
      ),
    })),
  ] as const
).map((tool) => (tool.kind === "list" ? pagedTool(tool) : tool));

export const notificationTools = [
  {
    name: "send_user_notification",
    label: "Notify the user",
    description:
      "Request a notification for a meaningful outcome or needed user input covered by this confirmed task. Use completed for verified success and attention for failure or required user input. event_key must identify the same Agent session and observed outcome across runs; reuse the exact key for an unchanged event and consult prior notification receipts. Use a concise title and body grounded in fresh workspace evidence, without credentials or authorization URLs. The server chooses the recipient and task link. A receipt records acceptance or deduplication, never proof of device delivery. Stay quiet while the monitored state is unchanged or non-actionable.",
    parameters: Type.Object(
      {
        event_key: Type.String({ minLength: 1, maxLength: 200 }),
        kind: Type.Union([
          Type.Literal("completed"),
          Type.Literal("attention"),
        ]),
        title: Type.String({ minLength: 1, maxLength: 200 }),
        body: Type.String({ minLength: 1, maxLength: 400 }),
      },
      { additionalProperties: false },
    ),
  },
] as const;

export const actionTools = [
  {
    name: "propose_workspace_create",
    kind: "create_workspace",
    label: "Propose workspace creation",
    description:
      "Propose creating a workspace from an authorized source workspace. Returns a pending proposal for the user to confirm; does not create it.",
    parameters: Type.Object(
      {
        ...actionTarget,
        label: Type.String(),
        cwd: Type.Optional(Type.String()),
      },
      { additionalProperties: false },
    ),
  },
  {
    name: "propose_worktree_create",
    kind: "create_worktree",
    label: "Propose worktree creation",
    description: `Propose creating a Git worktree from an authorized source workspace. Returns a pending proposal for the user to confirm; does not create it. ${UNIX_ONLY_NOTE}`,
    parameters: Type.Object(
      {
        ...actionTarget,
        branch: Type.String(),
        label: Type.Optional(Type.String()),
      },
      { additionalProperties: false },
    ),
  },
  {
    name: "propose_tab_create",
    kind: "create_tab",
    label: "Propose tab creation",
    description:
      "Propose creating a terminal tab in an authorized workspace. Returns a pending proposal for the user to confirm; does not create it. Read workspace_status after confirmation to discover the new pane before proposing an agent start.",
    parameters: Type.Object(actionTarget, { additionalProperties: false }),
  },
  {
    name: "propose_pane_split",
    kind: "split_pane",
    label: "Propose pane split",
    description:
      "Propose splitting an existing pane in an authorized workspace, creating a new terminal pane to its right or below it. Use pane identifiers from workspace_status. Returns a pending proposal for the user to confirm; does not split it. Read workspace_status after confirmation to discover the new pane before proposing an agent start.",
    parameters: Type.Object(
      {
        ...actionTarget,
        pane_id: Type.String(),
        direction: Type.Union([Type.Literal("right"), Type.Literal("down")]),
      },
      { additionalProperties: false },
    ),
  },
  {
    name: "propose_agent_start",
    kind: "start_agent",
    label: "Propose starting an agent",
    description:
      "Propose starting an available agent in a pane of an authorized workspace. Returns a pending proposal for the user to confirm; does not start it.",
    parameters: Type.Object(
      { ...actionTarget, pane_id: Type.String(), agent: Type.String() },
      { additionalProperties: false },
    ),
  },
  {
    name: "propose_agent_prompt",
    kind: "send_prompt",
    label: "Propose sending a prompt",
    description:
      "Propose sending a prompt to an agent pane in an authorized workspace. Returns a pending proposal for the user to confirm; does not send it.",
    parameters: Type.Object(
      { ...actionTarget, pane_id: Type.String(), prompt: Type.String() },
      { additionalProperties: false },
    ),
  },
  {
    name: "propose_workspace_close",
    kind: "close_workspace",
    label: "Propose closing a workspace",
    description:
      "Propose closing an authorized workspace and terminating its current panes and processes. Unsaved terminal work may be lost. Uses normal workspace close, never closes linked workspaces as a group, removes a Git worktree, deletes files, or deletes saved agent history. Returns a proposal handled by the current approval mode.",
    parameters: Type.Object(actionTarget, { additionalProperties: false }),
  },
  {
    name: "propose_pane_close",
    kind: "close_pane",
    label: "Propose closing a pane",
    description:
      "Propose closing an exact pane in an authorized workspace and terminating its processes. Closing the last pane also closes its tab/workspace; unsaved terminal work may be lost. Does not remove a Git worktree or delete saved agent history. Individual closes in multi-pane worktree-root workspaces are unavailable because Herdr cannot guarantee no group closure. Use identifiers from workspace_status. Returns a proposal handled by the current approval mode.",
    parameters: Type.Object(
      { ...actionTarget, pane_id: Type.String() },
      { additionalProperties: false },
    ),
  },
  {
    name: "propose_agent_close",
    kind: "close_agent",
    label: "Propose closing an agent",
    description:
      "Propose closing an exact running agent by closing its pane and terminating its processes, as in the normal Close Agent Pane action. This is not prompt interruption or saved-history deletion. The last pane also closes its tab/workspace; unsaved terminal work may be lost. Does not remove worktree files. Individual closes in multi-pane worktree-root workspaces are unavailable because Herdr cannot guarantee no group closure. Use identifiers from workspace_status. Returns a proposal handled by the current approval mode.",
    parameters: Type.Object(
      { ...actionTarget, pane_id: Type.String() },
      { additionalProperties: false },
    ),
  },
] as const;

export type ShowToolHandler = (
  params: { connection_id: string; workspace_id: string; pane_id?: string },
  signal?: AbortSignal,
) => Promise<WorkspaceToolResult>;

export const showTools = [
  {
    name: "show_in_roamgate",
    kind: "show",
    label: "Show in Roamgate",
    description:
      "Show an authorized workspace, or one of its panes, in the user's Roamgate window, the browser this question came from, switching connection when needed. Use it when the user asks to go to, open, switch to or look at a workspace or agent session. It only changes what is on screen: nothing runs and no confirmation is needed. Use identifiers from workspace_status.",
    parameters: Type.Object(
      { ...actionTarget, pane_id: Type.Optional(Type.String()) },
      { additionalProperties: false },
    ),
  },
] as const;

/** The handler must be bound to the current turn and its browser. */
export async function callShowTool(
  name: string,
  params: unknown,
  show: ShowToolHandler,
  signal?: AbortSignal,
): Promise<WorkspaceToolResult> {
  const tool = showTools.find((entry) => entry.name === name);
  if (!tool) throw new Error("Unknown show tool.");
  if (!Value.Check(tool.parameters, params))
    throw new AssistantUserError("Invalid show tool parameters.");
  try {
    signal?.throwIfAborted();
    const result = await show(params as Parameters<ShowToolHandler>[0], signal);
    signal?.throwIfAborted();
    return result;
  } catch (error) {
    surfaceAssistantUserError(
      error,
      "That workspace cannot be shown, or is outside the authorized scope.",
    );
  }
}

/** The reader must be bound to the current turn's authorized scope and leases. */
export async function callWorkspaceTool(
  name: string,
  params: unknown,
  read: WorkspaceToolReader,
  signal?: AbortSignal,
): Promise<WorkspaceToolResult> {
  const tool = workspaceTools.find((entry) => entry.name === name);
  if (!tool) throw new Error("Unknown workspace tool.");
  if (!Value.Check(tool.parameters, params))
    throw new AssistantUserError("Invalid workspace tool parameters.");
  try {
    signal?.throwIfAborted();
    const result = await read(
      tool.kind,
      params as Record<string, unknown>,
      signal,
    );
    signal?.throwIfAborted();
    return result;
  } catch (error) {
    surfaceAssistantUserError(
      error,
      "Context unavailable, stale, or outside the authorized scope.",
    );
  }
}

/** The service decides whether the validated operation needs confirmation. */
export async function callActionTool(
  name: string,
  params: unknown,
  propose: ActionToolProposer,
  signal?: AbortSignal,
): Promise<WorkspaceToolResult> {
  const tool = actionTools.find((entry) => entry.name === name);
  if (!tool) throw new Error("Unknown action tool.");
  if (!Value.Check(tool.parameters, params))
    throw new AssistantUserError("Invalid action tool parameters.");
  try {
    signal?.throwIfAborted();
    const result = await propose(
      tool.kind,
      params as Record<string, unknown>,
      signal,
    );
    signal?.throwIfAborted();
    return result;
  } catch (error) {
    surfaceAssistantUserError(
      error,
      "Action proposal unavailable, stale, or outside the authorized scope.",
    );
  }
}

/** Task admission uses the service's current approval policy. */
export async function callTaskTool(
  name: string,
  params: unknown,
  handle: TaskToolHandler,
  signal?: AbortSignal,
): Promise<WorkspaceToolResult> {
  const tool = taskTools.find((entry) => entry.name === name);
  if (!tool) throw new Error("Unknown task tool.");
  if (!Value.Check(tool.parameters, params))
    throw new AssistantUserError("Invalid task tool parameters.");
  try {
    signal?.throwIfAborted();
    const result = await handle(
      tool.kind,
      params as Record<string, unknown>,
      signal,
    );
    signal?.throwIfAborted();
    return result;
  } catch (error) {
    surfaceAssistantUserError(
      error,
      "Task unavailable, invalid, or outside the authorized scope.",
    );
  }
}

/** The sender is bound to the current confirmed scheduled task and its user. */
export async function callNotificationTool(
  name: string,
  params: unknown,
  send: NotificationToolSender,
  signal?: AbortSignal,
): Promise<WorkspaceToolResult> {
  const tool = notificationTools.find((entry) => entry.name === name);
  if (!tool) throw new Error("Unknown notification tool.");
  if (!Value.Check(tool.parameters, params))
    throw new AssistantUserError("Invalid notification tool parameters.");
  const input = params as AssistantNotificationInput;
  if (!input.event_key.trim() || !input.title.trim() || !input.body.trim())
    throw new AssistantUserError("Invalid notification tool parameters.");
  try {
    signal?.throwIfAborted();
    const result = await send(input, signal);
    signal?.throwIfAborted();
    return result;
  } catch (error) {
    surfaceAssistantUserError(
      error,
      "Notification unavailable or outside the authorized task.",
    );
  }
}

/**
 * Answers a comment thread on a part of Ranger's own messages in this chat
 * (shared/rangerChat.ts); bound to the chat the turn runs in.
 */
export type ThreadToolHandler = (
  params: { comment_id: string; text: string },
  signal?: AbortSignal,
) => Promise<WorkspaceToolResult>;

export const threadTools = [
  {
    name: RANGER_THREAD_TOOL,
    kind: "reply",
    label: "Reply in a chat thread",
    description:
      "Answer a comment thread the user left on a part of one of your messages in this chat. comment_id is the bracketed thread identifier the comment was delivered with (its first 8 characters are enough); text is your answer, in Markdown. The answer is shown in that thread, under the part of the message it is about. It changes nothing else and needs no confirmation.",
    parameters: Type.Object(
      {
        comment_id: Type.String({ minLength: 1, maxLength: 200 }),
        text: Type.String({ minLength: 1, maxLength: 16_000 }),
      },
      { additionalProperties: false },
    ),
  },
] as const;

/** The handler is bound to the turn's chat. */
export async function callThreadTool(
  name: string,
  params: unknown,
  reply: ThreadToolHandler,
  signal?: AbortSignal,
): Promise<WorkspaceToolResult> {
  const tool = threadTools.find((entry) => entry.name === name);
  if (!tool) throw new Error("Unknown thread tool.");
  if (!Value.Check(tool.parameters, params))
    throw new AssistantUserError("Invalid thread tool parameters.");
  const input = params as Parameters<ThreadToolHandler>[0];
  if (!input.text.trim())
    throw new AssistantUserError("Invalid thread tool parameters.");
  try {
    signal?.throwIfAborted();
    const result = await reply(input, signal);
    signal?.throwIfAborted();
    return result;
  } catch (error) {
    surfaceAssistantUserError(
      error,
      "That thread is not in this chat, or could not be answered.",
    );
  }
}

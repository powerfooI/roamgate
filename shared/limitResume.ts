/**
 * Resuming the agent sessions a usage limit stopped, once it resets: the
 * settings, how a stop is read from Claude Code's records, and what the
 * browsers are told of each paused session.
 */

/** The `limit_resume` settings (settings.json), defaults included. */
export type LimitResumeSettings = {
  /** Sessions a usage limit stopped are sent `message` once it resets. */
  enabled: boolean;
  /** What a resumed session is sent, as if the user typed it. */
  message: string;
  /** Seconds after the reset before it is sent. */
  margin_seconds: number;
  /**
   * Sessions a Herdr restart or a reboot cut mid-turn are sent `message`
   * once Roamgate sees them again.
   */
  after_restart: boolean;
  /** What a session a restart cut mid-turn is sent, as if the user typed it. */
  restart_message: string;
};

export const DEFAULT_LIMIT_RESUME_MESSAGE =
  "The usage limit has reset. Continue where you stopped, and restart any background agents or workflows that failed because of the limit (resume workflows from their run id).";
export const DEFAULT_RESTART_RESUME_MESSAGE =
  "Roamgate restarted (Herdr or the computer) while you were working; continue where you left off.";
export const DEFAULT_LIMIT_RESUME_MARGIN_SECONDS = 60;
export const MAX_LIMIT_RESUME_MARGIN_SECONDS = 3600;
export const MAX_LIMIT_RESUME_MESSAGE_LENGTH = 4000;

export const DEFAULT_LIMIT_RESUME: LimitResumeSettings = {
  enabled: true,
  message: DEFAULT_LIMIT_RESUME_MESSAGE,
  margin_seconds: DEFAULT_LIMIT_RESUME_MARGIN_SECONDS,
  after_restart: true,
  restart_message: DEFAULT_RESTART_RESUME_MESSAGE,
};

const SETTING_KEYS = new Set([
  "enabled",
  "message",
  "margin_seconds",
  "after_restart",
  "restart_message",
]);

/**
 * Why `raw` is not a valid (partial) `limit_resume` update, or null.
 * Every key is optional; unknown keys are refused.
 */
export function limitResumeSettingsError(
  raw: Record<string, unknown>,
): string | null {
  const unknown = Object.keys(raw).filter((key) => !SETTING_KEYS.has(key));
  if (unknown.length)
    return `limit_resume takes enabled, message, margin_seconds, after_restart and restart_message, not ${unknown.join(", ")}`;
  if (raw.enabled !== undefined && typeof raw.enabled !== "boolean")
    return "limit_resume.enabled must be true or false";
  if (raw.after_restart !== undefined && typeof raw.after_restart !== "boolean")
    return "limit_resume.after_restart must be true or false";
  for (const key of ["message", "restart_message"]) {
    const message = raw[key];
    if (message === undefined) continue;
    if (typeof message !== "string" || !message.trim())
      return `limit_resume.${key} must be some text`;
    if (message.length > MAX_LIMIT_RESUME_MESSAGE_LENGTH)
      return `limit_resume.${key} must be at most ${MAX_LIMIT_RESUME_MESSAGE_LENGTH} characters`;
  }
  if (
    raw.margin_seconds !== undefined &&
    (typeof raw.margin_seconds !== "number" ||
      !Number.isInteger(raw.margin_seconds) ||
      raw.margin_seconds < 0 ||
      raw.margin_seconds > MAX_LIMIT_RESUME_MARGIN_SECONDS)
  )
    return `limit_resume.margin_seconds must be a whole number of seconds from 0 to ${MAX_LIMIT_RESUME_MARGIN_SECONDS}`;
  return null;
}

/** The stored settings' valid keys (what settings.json keeps). */
export function normalizeLimitResumeSettings(
  raw: unknown,
): Partial<LimitResumeSettings> | undefined {
  if (!isRecord(raw)) return undefined;
  const kept: Partial<LimitResumeSettings> = {};
  for (const key of SETTING_KEYS) {
    if (raw[key] === undefined) continue;
    if (limitResumeSettingsError({ [key]: raw[key] }) !== null) continue;
    (kept as Record<string, unknown>)[key] =
      key === "message" || key === "restart_message"
        ? (raw[key] as string).trim()
        : raw[key];
  }
  return kept;
}

/** The settings in effect: the stored ones over the defaults. */
export function limitResumeSettingsOf(
  stored: Partial<LimitResumeSettings> | undefined,
): LimitResumeSettings {
  return { ...DEFAULT_LIMIT_RESUME, ...stored };
}

/** A usage limit a session stopped on, from Claude Code's own fields. */
export type UsageLimitStop = {
  /** When the limit resets (epoch ms). */
  resets_at: number;
  /** Claude Code's rateLimitType ("five_hour", "seven_day", ...). */
  kind: string;
  /** When the session stopped (the record's time, epoch ms), if said. */
  stopped_at: number | null;
  /** The stop record's uuid, if it has one. */
  uuid: string | null;
  /** What Claude Code showed ("You've hit your 5-hour limit ..."). */
  message: string;
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

/** Epoch ms from Claude Code's resetsAt (unix seconds). */
function resetMs(value: unknown): number | null {
  if (typeof value !== "number" || !Number.isFinite(value) || value <= 0)
    return null;
  return value < 1e12 ? value * 1000 : value;
}

function messageText(message: unknown): string {
  const content = isRecord(message) ? message.content : undefined;
  if (typeof content === "string") return content.trim();
  if (!Array.isArray(content)) return "";
  return content
    .map((part) =>
      isRecord(part) && typeof part.text === "string" ? part.text : "",
    )
    .join(" ")
    .trim();
}

/**
 * The usage limit an assistant record stopped on, or null. Read from the
 * structured fields Claude Code writes, in its transcript (camelCase:
 * isApiErrorMessage, apiErrorParams.rate_limit_info, quotaLimits) or in
 * stream-json (snake_case: is_api_error_message, api_error_params), never
 * from the message's words: a rejected rate limit with its reset time.
 */
export function usageLimitStopOf(record: unknown): UsageLimitStop | null {
  if (!isRecord(record) || record.type !== "assistant") return null;
  if (record.isApiErrorMessage !== true && record.is_api_error_message !== true)
    return null;
  const apiError = record.apiError ?? record.api_error;
  if (apiError !== "usage_limit_reached" && record.error !== "rate_limit")
    return null;
  const params = record.apiErrorParams ?? record.api_error_params;
  const candidates = [
    isRecord(params) ? params.rate_limit_info : undefined,
    record.quotaLimits,
  ];
  for (const info of candidates) {
    if (!isRecord(info) || info.status !== "rejected") continue;
    const resetsAt = resetMs(info.resetsAt);
    if (resetsAt === null) continue;
    const at =
      typeof record.timestamp === "string" ? Date.parse(record.timestamp) : NaN;
    return {
      resets_at: resetsAt,
      kind:
        typeof info.rateLimitType === "string" && info.rateLimitType
          ? info.rateLimitType
          : "usage",
      stopped_at: Number.isFinite(at) ? at : null,
      uuid: typeof record.uuid === "string" ? record.uuid : null,
      message: messageText(record.message).slice(0, 400),
    };
  }
  return null;
}

/**
 * Whether a transcript record is a turn of the conversation (what the
 * user or something on their behalf sent, or what the agent answered),
 * rather than Claude Code's bookkeeping (cost, queue, request blobs,
 * snapshots), a subagent's record, a local command that never reached
 * the model (/usage, /model), or a background task's notification: a
 * task the same limit stopped reports it after the stop without a turn
 * going through, and one that does go through is answered by a turn.
 */
function isConversationTurn(record: Record<string, unknown>): boolean {
  if (record.type !== "user" && record.type !== "assistant") return false;
  if (record.isMeta === true || record.isSidechain === true) return false;
  if (record.type === "user") {
    const content = isRecord(record.message)
      ? record.message.content
      : undefined;
    const text =
      typeof content === "string"
        ? content
        : Array.isArray(content) && content.length === 1
          ? isRecord(content[0]) && typeof content[0].text === "string"
            ? content[0].text
            : ""
          : "";
    if (/^\s*<(?:local-command-|command-name>|task-notification>)/.test(text))
      return false;
    if (isRecord(record.origin) && record.origin.kind === "task-notification")
      return false;
  }
  return true;
}

/**
 * A record of Codex's rollout that is a turn of the conversation: a turn
 * started or ended, or a message of the user or of the agent.
 */
function isCodexTurn(record: Record<string, unknown>): boolean {
  const payload = isRecord(record.payload) ? record.payload : null;
  const kind = payload?.type;
  if (record.type === "event_msg")
    return (
      kind === "task_started" ||
      kind === "task_complete" ||
      kind === "turn_aborted" ||
      kind === "user_message" ||
      kind === "agent_message"
    );
  if (record.type === "response_item")
    return (
      kind === "message" &&
      (payload?.role === "user" || payload?.role === "assistant")
    );
  return false;
}

/**
 * The usage limit a Codex turn ended on (`task_complete` with the error
 * `usage_limit_exceeded`), its reset from the rate limits Codex recorded
 * last before it: the window used the most.
 */
function codexLimitStop(
  before: Record<string, unknown>[],
  record: Record<string, unknown>,
): UsageLimitStop | null {
  const payload = isRecord(record.payload) ? record.payload : null;
  if (payload?.type !== "task_complete" || !isRecord(payload.error))
    return null;
  const error = payload.error;
  const info = error.codex_error_info;
  const kindOf =
    typeof info === "string"
      ? info
      : isRecord(info)
        ? (Object.keys(info)[0] ?? "")
        : "";
  if (kindOf !== "usage_limit_exceeded") return null;
  let limits: Record<string, unknown> | null = null;
  for (let index = before.length - 1; index >= 0; index--) {
    const earlier = before[index]!.payload;
    if (!isRecord(earlier) || earlier.type !== "token_count") continue;
    const rates = earlier.rate_limits;
    if (
      isRecord(rates) &&
      (isRecord(rates.primary) || isRecord(rates.secondary))
    ) {
      limits = rates;
      break;
    }
  }
  if (!limits) return null;
  let window: Record<string, unknown> | null = null;
  let most = -Infinity;
  for (const name of ["primary", "secondary"]) {
    const each = limits[name];
    if (!isRecord(each) || typeof each.used_percent !== "number") continue;
    if (each.used_percent > most) {
      most = each.used_percent;
      window = each;
    }
  }
  if (!window) return null;
  const resetsAt = resetMs(window.resets_at);
  if (resetsAt === null) return null;
  const minutes = window.window_minutes;
  const at =
    typeof record.timestamp === "string" ? Date.parse(record.timestamp) : NaN;
  return {
    resets_at: resetsAt,
    kind:
      minutes === 300 ? "five_hour" : minutes === 10080 ? "seven_day" : "usage",
    stopped_at: Number.isFinite(at) ? at : null,
    uuid: typeof payload.turn_id === "string" ? payload.turn_id : null,
    message: (typeof error.message === "string" ? error.message : "")
      .trim()
      .slice(0, 400),
  };
}

/**
 * The usage limit a session is paused by, from the end of its transcript
 * (Claude Code's JSONL, or Codex's rollout): its last turn is a
 * usage-limit stop. Anything the conversation got after the stop (the
 * user typed, a turn went through) means it is not paused any more. The
 * reset may have passed already.
 */
export function usageLimitStop(transcriptTail: string): UsageLimitStop | null {
  const records: Record<string, unknown>[] = [];
  for (const raw of transcriptTail.split("\n")) {
    const line = raw.trim();
    if (!line.startsWith("{")) continue;
    try {
      const record: unknown = JSON.parse(line);
      if (isRecord(record)) records.push(record);
    } catch {
      // A tail cut inside a record.
    }
  }
  for (let index = records.length - 1; index >= 0; index--) {
    const record = records[index]!;
    if (isCodexTurn(record))
      return codexLimitStop(records.slice(0, index), record);
    if (!isConversationTurn(record)) continue;
    return usageLimitStopOf(record);
  }
  return null;
}

/** A limit's kind as said to the user ("5-hour", "weekly"). */
export function limitKindLabel(kind: string): string {
  const known: Record<string, string> = {
    five_hour: "5-hour",
    seven_day: "weekly",
    seven_day_opus: "weekly Opus",
    seven_day_sonnet: "weekly Sonnet",
  };
  if (known[kind]) return known[kind]!;
  if (kind === "usage" || !kind) return "usage";
  return kind.replace(/_/g, " ");
}

/**
 * What becomes of a paused session: `scheduled`, resumed at resume_at;
 * `off`, the setting is off; `skipped`, the user chose "Don't resume"
 * for it; `missed`, its reset passed before Roamgate saw it paused (only
 * "Resume now"); `resuming`, being sent; `resumed`, sent for this reset
 * already and stopped on it again (never sent twice for one reset);
 * `failed`, the message could not be sent (`reason`): tried again at
 * resume_at, or not any more when that is null.
 */
export type LimitPauseState =
  | "scheduled"
  | "off"
  | "skipped"
  | "missed"
  | "resuming"
  | "resumed"
  | "failed";

/** A session paused by a usage limit, as the browsers are told. */
export type LimitPause = {
  connection_id: string;
  pane_id: string;
  session_id: string;
  owner: "terminal" | "conversation";
  kind: string;
  /** When the limit resets (epoch ms). */
  resets_at: number;
  /** When it is resumed (reset + margin); null when it will not be. */
  resume_at: number | null;
  stopped_at: number | null;
  state: LimitPauseState;
  /** When Roamgate sent the resume for this reset (state `resumed`). */
  resumed_at?: number;
  /** Why the last try failed (state `failed`). */
  reason?: string;
  message: string;
};

/** The server's push of a connection's paused sessions. */
export const LIMIT_PAUSES_EVENT = "roamgate.limit_pauses";

export function parseLimitPauses(value: unknown): LimitPause[] {
  const list = isRecord(value) ? value.pauses : value;
  if (!Array.isArray(list)) return [];
  return list.filter(
    (pause): pause is LimitPause =>
      isRecord(pause) &&
      typeof pause.connection_id === "string" &&
      typeof pause.pane_id === "string" &&
      typeof pause.session_id === "string" &&
      typeof pause.resets_at === "number" &&
      typeof pause.state === "string",
  );
}

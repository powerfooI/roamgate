import { useCallback, useEffect, useSyncExternalStore } from "react";
import type { UsageLimit } from "../../shared/agentProfiles";
import type { ConnectionClient } from "./api";

/** One offered profile, as the server lists it (agent_profile.get). */
export type OfferedProfile = {
  name: string;
  agent: string;
  /** The model it runs ("GLM 5p3"), else its name. */
  label: string;
  default: boolean;
  /** How the agent starts (a launch profile: its command and environment),
   * or whose sign-in it runs on (an account). */
  kind?: "launch" | "account";
  /** The default launch profile. */
  default_launch?: boolean;
  /** An account profile's id and sign-in. */
  account?: { id: string; auth: string };
};

/** The built-in launch profile: Claude, as installed. */
export const BUILTIN_LAUNCH = "Claude";

/** Whether an offered profile is a launch profile (an older server says
 * no kind: a profile with no account that is not the user's own agy). */
export function isLaunchOffered(profile: OfferedProfile): boolean {
  if (profile.kind) return profile.kind === "launch";
  return !profile.account && profile.agent !== "agy";
}

/** A pane session's profile (agent_profile.get). */
export type SessionProfile = {
  session_id: string | null;
  owner?: "terminal" | "conversation";
  profile?: string;
  /** Its account (null: the user's own sign-in, which the chain moves). */
  account?: string | null;
  /** Its launch profile ("Claude": as installed). */
  launch?: string;
  /** The default launch profile. */
  default_launch?: string;
  label?: string;
  /** The account chain leaves the session on its profile. */
  pinned?: boolean;
  /**
   * A switch the user asked for that waits for the session's background
   * tasks to end (a restart would stop them); applied once they do.
   */
  queued?: QueuedSwitch | null;
  default: string;
  profiles: OfferedProfile[];
  limit?: UsageLimit | null;
  returns_at?: number;
  returns_to?: string;
  /**
   * The model the session runs now, as the agent names it
   * ("claude-opus-5-5"); other agents' (Pi, Codex) too.
   */
  model?: string;
  /** Exact usage, from the session's Claude mod (when it runs one). */
  usage?: SessionUsage;
  /** The other models the chain can run Claude Code on (its model steps). */
  model_steps?: ModelSteps;
};

/** One of the chain's model steps a session can take: Claude Code stays,
 * another provider's model answers through the proxy. */
export type ModelStepOffer = {
  /** "model:astra". */
  step: string;
  family: string;
  /** The newest model of the family the proxy lists ("gpt-6.3-astra"). */
  model: string;
  /** Who answers it ("codex"). */
  provider: string;
};

/** What the account menu offers beyond accounts (agent_profile.get). */
export type ModelSteps = {
  /** The sign-in the answers bill (the user's own Codex account). */
  bills: { profile: string; usage_key?: string | null } | null;
  /** The session goes through a proxy that is up. */
  proxy: boolean;
  /** The session is a chat (the model switches live). */
  conversation: boolean;
  /** The chain's model steps. */
  chained: string[];
  /** The step the session is on. */
  on: string | null;
  steps: ModelStepOffer[];
};

/** A switch waiting for the session's background tasks to end. */
export type QueuedSwitch = {
  /** The profile it goes to. */
  profile: string;
  account?: string | null;
  /** When it was asked (ms). */
  at?: number;
  waits: "background";
};

/** "Switch to perso waits for background tasks". */
export function queuedSwitchWords(queued: QueuedSwitch): string {
  return `Switch to ${queued.account ?? queued.profile} waits for background tasks`;
}

/** What a session's Claude mod last said of its usage. */
export type SessionUsage = {
  model?: string;
  context?: { tokens?: number; window?: number; percent?: number };
  rate_limits?: { kind: string; percent_used: number; resets_at?: string }[];
  cost_usd?: number;
  at?: string;
};

const WINDOW_NAMES: Record<string, string> = {
  five_hour: "5-hour",
  seven_day: "weekly",
};

/** "Context 34% | 5-hour 61% | weekly 15%", or null without figures. */
export function usageSummary(usage: SessionUsage | undefined): string | null {
  if (!usage) return null;
  const parts: string[] = [];
  if (typeof usage.context?.percent === "number")
    parts.push(`Context ${Math.round(usage.context.percent)}%`);
  for (const each of usage.rate_limits ?? [])
    parts.push(
      `${WINDOW_NAMES[each.kind] ?? each.kind.replace(/_/g, " ")} ${Math.round(each.percent_used)}%`,
    );
  return parts.length ? parts.join(" | ") : null;
}

/**
 * What a model chip's title says: the model's whole id, the session's
 * profile, and the context and plan usage its Claude mod reports.
 */
export function modelTitle(data: SessionProfile): string {
  const lines = data.model ? [`Model: ${data.model}`] : [];
  if (data.session_id && data.profiles.length > 1) {
    const current = data.profile ?? data.default;
    if (data.launch !== undefined) {
      lines.push(`Account: ${data.account ?? "your own sign-in"}`);
      lines.push(
        `Launch profile: ${data.launch}${data.launch === data.default_launch ? " (default)" : ""}`,
      );
    } else
      lines.push(
        `Profile: ${current}${current === data.default ? " (default)" : ""}`,
      );
  }
  const usage = usageSummary(data.usage);
  if (usage) lines.push(usage);
  return lines.join("\n");
}

type Entry = {
  data: SessionProfile | null;
  switching: string | null;
  error: string | null;
  /** When the user last retried after a limit: older limits are done. */
  retriedAt: number | null;
};

const EMPTY: Entry = {
  data: null,
  switching: null,
  error: null,
  retriedAt: null,
};
const entries = new Map<string, Entry>();
const listeners = new Set<() => void>();

function keyOf(connectionId: string, paneId: string) {
  return `${connectionId}\n${paneId}`;
}

function update(key: string, change: Partial<Entry>) {
  entries.set(key, { ...(entries.get(key) ?? EMPTY), ...change });
  for (const listener of [...listeners]) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** What is known of a pane's session profile (the command menu reads it). */
export function sessionProfileOf(connectionId: string, paneId: string): Entry {
  return entries.get(keyOf(connectionId, paneId)) ?? EMPTY;
}

export function useSessionProfileEntry(
  connectionId: string,
  paneId: string | null,
): Entry {
  return useSyncExternalStore(subscribe, () =>
    paneId ? sessionProfileOf(connectionId, paneId) : EMPTY,
  );
}

export function parseSessionProfile(value: unknown): SessionProfile | null {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  if (!Array.isArray(raw.profiles) || typeof raw.default !== "string")
    return null;
  return raw as unknown as SessionProfile;
}

/** The asks in flight that a chip's own refresh joins. */
const asking = new Map<string, Promise<void>>();

/**
 * Asks the server again for a pane's session profile. `join`: an ask
 * already in flight answers (the chips of one pane refresh together).
 */
export function refreshSessionProfile(
  client: ConnectionClient,
  paneId: string,
  options: { join?: boolean } = {},
): Promise<void> {
  const key = keyOf(client.connectionId, paneId);
  const pending = options.join ? asking.get(key) : undefined;
  if (pending) return pending;
  const ask = askSessionProfile(client, paneId, key).finally(() => {
    if (asking.get(key) === ask) asking.delete(key);
  });
  asking.set(key, ask);
  return ask;
}

async function askSessionProfile(
  client: ConnectionClient,
  paneId: string,
  key: string,
): Promise<void> {
  try {
    const data = parseSessionProfile(
      await client.call("agent_profile.get", { pane_id: paneId }),
    );
    if (!client.isCurrent()) return;
    update(key, { data, error: null });
  } catch (error) {
    if (!client.isCurrent()) return;
    update(key, { error: (error as Error).message });
  }
}

/** What a switch changes: a profile (an account keeps the session's
 * launch profile; a launch profile alone runs on the user's own sign-in),
 * or the account (null: the user's own sign-in) or the launch profile
 * alone. */
export type SessionChange =
  string | { account: string | null } | { launch: string };

function changeName(change: SessionChange): string {
  if (typeof change === "string") return change;
  if ("launch" in change) return change.launch;
  return change.account ?? "your own sign-in";
}

/**
 * Runs the pane's session with another profile: the same session resumes
 * with it (the terminal's TUI exits and comes back; conversation mode
 * restarts its process). After a usage limit, `resetsAt` sends it back to
 * the default once the limit resets (when the setting says so).
 */
export async function switchSessionProfile(
  client: ConnectionClient,
  paneId: string,
  change: SessionChange,
  resetsAt?: number | null,
  pin = false,
): Promise<{ ok: boolean; reason?: string }> {
  const key = keyOf(client.connectionId, paneId);
  const current = sessionProfileOf(client.connectionId, paneId);
  if (current.switching) return { ok: false, reason: "A switch is running" };
  update(key, { switching: changeName(change), error: null });
  try {
    const result = (await client.call("agent_profile.switch", {
      pane_id: paneId,
      ...(typeof change === "string" ? { profile: change } : change),
      ...(current.data?.session_id
        ? { session_id: current.data.session_id }
        : {}),
      ...(resetsAt ? { resets_at: resetsAt } : {}),
      ...(pin ? { pin: true } : {}),
    })) as { ok?: boolean; reason?: string };
    const ok = result?.ok === true;
    await refreshSessionProfile(client, paneId);
    update(key, {
      switching: null,
      error: ok ? null : (result?.reason ?? "The switch was refused"),
    });
    return ok ? { ok } : { ok, reason: result?.reason };
  } catch (error) {
    update(key, { switching: null, error: (error as Error).message });
    return { ok: false, reason: (error as Error).message };
  }
}

/** Drops the switch queued for the pane's session (it stays as it is). */
export async function cancelQueuedSwitch(
  client: ConnectionClient,
  paneId: string,
): Promise<{ ok: boolean; reason?: string }> {
  const current = sessionProfileOf(client.connectionId, paneId);
  try {
    await client.call("agent_profile.switch", {
      pane_id: paneId,
      cancel: true,
      ...(current.data?.session_id
        ? { session_id: current.data.session_id }
        : {}),
    });
    await refreshSessionProfile(client, paneId);
    return { ok: true };
  } catch (error) {
    return { ok: false, reason: (error as Error).message };
  }
}

/** Pins the pane's session to its profile (the account chain leaves it
 * there but past an account's hard cap), or unpins it. */
export async function pinSession(
  client: ConnectionClient,
  paneId: string,
  pinned: boolean,
): Promise<{ ok: boolean; reason?: string }> {
  try {
    await client.call("agent_profile.pin", { pane_id: paneId, pinned });
    await refreshSessionProfile(client, paneId);
    return { ok: true };
  } catch (error) {
    return { ok: false, reason: (error as Error).message };
  }
}

/** Runs the pane's chat on one of the chain's model steps (Claude Code
 * stays, pinned there), or, with null, back on its account's Claude. */
export async function pickModelStep(
  client: ConnectionClient,
  paneId: string,
  step: string | null,
): Promise<{ ok: boolean; reason?: string }> {
  const key = keyOf(client.connectionId, paneId);
  const current = sessionProfileOf(client.connectionId, paneId);
  if (current.switching) return { ok: false, reason: "A switch is running" };
  update(key, { switching: step ?? "Claude", error: null });
  try {
    const result = (await client.call("agent_profile.model_step", {
      pane_id: paneId,
      step,
    })) as { ok?: boolean; reason?: string };
    const ok = result?.ok === true;
    await refreshSessionProfile(client, paneId);
    const reason = ok
      ? undefined
      : (result?.reason ?? "The switch was refused");
    update(key, { switching: null, error: reason ?? null });
    return ok ? { ok } : { ok, reason };
  } catch (error) {
    update(key, { switching: null, error: (error as Error).message });
    return { ok: false, reason: (error as Error).message };
  }
}

/**
 * Keeps a pane's session profile known while the pane shows a Claude:
 * asked when it appears, when its status changes (a turn ended on a usage
 * limit), and every minute meanwhile.
 */
export function useSessionProfile(
  client: ConnectionClient,
  paneId: string,
  enabled: boolean,
  agentStatus: string | undefined,
  everyMs = 60_000,
) {
  const entry = useSessionProfileEntry(client.connectionId, paneId);
  useEffect(() => {
    if (!enabled) return;
    void refreshSessionProfile(client, paneId, { join: true });
    const timer = setInterval(
      () => void refreshSessionProfile(client, paneId, { join: true }),
      everyMs,
    );
    return () => clearInterval(timer);
  }, [client, paneId, enabled, agentStatus, everyMs]);
  const switchTo = useCallback(
    (change: SessionChange, resetsAt?: number | null, pin = false) =>
      switchSessionProfile(client, paneId, change, resetsAt, pin),
    [client, paneId],
  );
  const pin = useCallback(
    (pinned: boolean) => pinSession(client, paneId, pinned),
    [client, paneId],
  );
  const cancelQueued = useCallback(
    () => cancelQueuedSwitch(client, paneId),
    [client, paneId],
  );
  const modelStep = useCallback(
    (step: string | null) => pickModelStep(client, paneId, step),
    [client, paneId],
  );
  return { ...entry, switchTo, pin, cancelQueued, modelStep };
}

/** This browser's time zone. */
function localZone(): string | undefined {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone;
  } catch {
    return undefined;
  }
}

/**
 * When a limit resets, in this browser's time ("5:20 PM", "Nov 9, 8:00
 * AM"), with the message's zone only when it is not this one; the
 * message's own words when it gave no time.
 */
export function resetTime(
  limit: UsageLimit,
  now = Date.now(),
  zone = localZone(),
): string {
  if (limit.resets_at) {
    const at = new Date(limit.resets_at);
    const sameDay = at.toDateString() === new Date(now).toDateString();
    const time = at.toLocaleTimeString([], {
      hour: "numeric",
      minute: "2-digit",
    });
    const day = sameDay
      ? ""
      : `${at.toLocaleDateString([], { month: "short", day: "numeric" })}, `;
    const other = limit.zone && zone && limit.zone !== zone ? limit.zone : "";
    return `${day}${time}${other ? ` (${other.split("/").pop()!.replace(/_/g, " ")} time)` : ""}`;
  }
  return limit.resets ?? "";
}

/** The limit still in the way: not retried since, not past its reset. */
export function activeLimit(
  entry: Pick<Entry, "data" | "retriedAt">,
  now = Date.now(),
): UsageLimit | null {
  const limit = entry.data?.limit ?? null;
  if (!limit) return null;
  if (limit.resets_at !== null && limit.resets_at <= now) return null;
  if (
    entry.retriedAt !== null &&
    (limit.at === undefined || limit.at <= entry.retriedAt)
  )
    return null;
  return limit;
}

/**
 * Tries the session again on its profile (a limit may be over, or the
 * account changed): "continue" goes to it. The limit shown is put away
 * until the agent reports a new one.
 */
export async function retrySession(
  client: ConnectionClient,
  paneId: string,
): Promise<{ ok: boolean; reason?: string }> {
  const key = keyOf(client.connectionId, paneId);
  try {
    const result = (await client.call("agent_profile.retry", {
      pane_id: paneId,
    })) as { ok?: boolean; reason?: string };
    if (result?.ok !== true)
      return { ok: false, reason: result?.reason ?? "The retry was refused" };
    update(key, { retriedAt: Date.now(), error: null });
    return { ok: true };
  } catch (error) {
    return { ok: false, reason: (error as Error).message };
  }
}

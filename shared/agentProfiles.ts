/**
 * Agent profiles: how Roamgate starts an agent. A profile is mostly the
 * environment its agent starts with (another API endpoint, its token,
 * which models fill Claude Code's model slots), for one agent driver, with
 * an optional program for drivers that need one. The built-in "Claude"
 * profile is plain `claude`, so nothing changes until the user adds one.
 *
 * An environment value is either text or a reference to a secret file
 * (`{"file": "~/.config/roamgate/secrets/token"}`) that the server reads
 * when it starts the agent. Secret values never reach a browser: they see
 * the reference only.
 *
 * An account profile (`account: {id}`) is one sign-in of its agent: the
 * agent starts with a configuration directory of its own under the data
 * root (`accounts/<agent>/<id>/`), which holds that sign-in.
 */

import { usageLimitStopOf } from "./limitResume";
import { sameModel, shortModelName } from "./agentModels";

export const PROFILE_AGENTS = ["claude", "codex", "agy", "maki"] as const;
export type ProfileAgent = (typeof PROFILE_AGENTS)[number];

export const BUILTIN_PROFILE_NAME = "Claude";

export type ProfileEnvValue = string | { file: string };

/** An account profile's sign-in: the directory `accounts/<agent>/<id>/`. */
export type ProfileAccount = { id: string };

export type AgentProfile = {
  name: string;
  /** The agent driver. */
  agent: ProfileAgent;
  /** The program; absent: the driver's own (`claude`). */
  command?: string;
  /** Set for the agent; `{file}` values are read at start, never shown. */
  env?: Record<string, ProfileEnvValue>;
  /** Removed from the agent's environment (besides the implied ones). */
  unset?: string[];
  /** Set: an account profile, its own sign-in of the agent. */
  account?: ProfileAccount;
  /**
   * maki's model, `provider/model` (its `--model`): maki runs on its
   * providers' keys, so a maki launch profile is the model it starts on.
   */
  model?: string;
};

export type ProfilesSettings = {
  /** The user's profiles; the built-in Claude is added unless redefined. */
  list: AgentProfile[];
  /**
   * The default account: an account profile, or the built-in Claude (the
   * user's own sign-in, which the account chain moves).
   */
  default: string;
  /**
   * The default launch profile (how an agent starts: its command and
   * environment, whatever its account); absent: the built-in Claude, as
   * installed.
   */
  launch?: string;
  /**
   * After a usage limit sent a session to another profile, go back to
   * the default once the limit resets.
   */
  return_after_reset: boolean;
  /** The account chain, when set: where sessions go past a limit. */
  chain?: AccountChain;
  /** Roamgate's Claude proxy, when set (absent: on, a 15-minute hold). */
  proxy?: ProxySettings;
};

/**
 * Roamgate's Claude proxy: Claude panes go through it (it picks the
 * account per request from the chain's pool) unless `enabled` is false;
 * a request waits up to `hold_when_full_minutes` while every account is
 * full (0: refused at once).
 */
export type ProxySettings = {
  enabled: boolean;
  hold_when_full_minutes: number;
};

/** The longest hold of the proxy's pool (minutes): a day. */
export const MAX_PROXY_HOLD_MINUTES = 1440;
/** Its default. */
export const DEFAULT_PROXY_HOLD_MINUTES = 15;

/** The walk orders of a chain. */
export const CHAIN_WALKS = ["chain", "soonest_reset", "most_headroom"] as const;
export type ChainWalk = (typeof CHAIN_WALKS)[number];

/** An account's own lines (percent used). */
export type ChainLines = { five_hour?: number; weekly?: number };

/**
 * The account chain: account profiles in order. The default profile moves
 * along it when it crosses a line (with `auto_switch`), and a session
 * stopped by a usage limit goes on with the next account.
 */
export type AccountChain = {
  /** Account profiles' names, in order. */
  accounts: string[];
  auto_switch: boolean;
  /** The 5-hour line (default 95). */
  five_hour_line: number;
  /** The weekly line, aggregate and per-model (default 98). */
  weekly_line: number;
  /** Lines of their own, by account. */
  lines?: Record<string, ChainLines>;
  /** Taken first on its days. */
  preferred?: string;
  /** 0 (Sunday) to 6; none: every day. */
  preferred_days?: number[];
  /** Taken only when no other account can. */
  last_resort?: string;
  walk: ChainWalk;
};

export const MAX_PROFILES = 16;
export const MAX_PROFILE_ENV = 48;

const NAME_RE = /^[^\x00-\x1f\x7f]{1,40}$/;
const ENV_NAME_RE = /^[A-Za-z_][A-Za-z0-9_]{0,127}$/;
const ACCOUNT_ID_RE = /^[a-z0-9][a-z0-9_-]{0,39}$/;

export const PROGRAM_BY_AGENT: Record<ProfileAgent, string> = {
  claude: "claude",
  codex: "codex",
  agy: "agy",
  maki: "maki",
};

export function builtinProfile(): AgentProfile {
  return { name: BUILTIN_PROFILE_NAME, agent: "claude" };
}

export function defaultProfilesSettings(): ProfilesSettings {
  return {
    list: [],
    default: BUILTIN_PROFILE_NAME,
    return_after_reset: false,
  };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

/** Why a profile is not valid, or null. */
export function profileError(raw: unknown): string | null {
  if (!isRecord(raw)) return "A profile must be an object";
  const name = typeof raw.name === "string" ? raw.name.trim() : "";
  if (!NAME_RE.test(name))
    return "A profile name is 1 to 40 characters on one line";
  if (!PROFILE_AGENTS.includes(raw.agent as ProfileAgent))
    return `${name}: the agent must be one of ${PROFILE_AGENTS.join(", ")}`;
  if (raw.command !== undefined) {
    if (
      typeof raw.command !== "string" ||
      !raw.command.trim() ||
      raw.command.length > 4096 ||
      /[\x00-\x1f\x7f]/.test(raw.command)
    )
      return `${name}: the command must be one line`;
  }
  if (raw.env !== undefined) {
    if (!isRecord(raw.env)) return `${name}: env must be an object`;
    const entries = Object.entries(raw.env);
    if (entries.length > MAX_PROFILE_ENV)
      return `${name}: at most ${MAX_PROFILE_ENV} variables`;
    for (const [key, value] of entries) {
      if (!ENV_NAME_RE.test(key))
        return `${name}: ${key} is not a variable name`;
      if (typeof value === "string") {
        if (value.includes("\0") || value.length > 16_384)
          return `${name}: ${key} is too long or has a NUL byte`;
      } else if (
        !isRecord(value) ||
        typeof value.file !== "string" ||
        !value.file.trim() ||
        /[\x00-\x1f]/.test(value.file) ||
        Object.keys(value).length !== 1
      )
        return `${name}: ${key} must be text or {"file": "<path>"}`;
    }
  }
  if (raw.unset !== undefined) {
    if (
      !Array.isArray(raw.unset) ||
      raw.unset.length > MAX_PROFILE_ENV ||
      raw.unset.some(
        (each) => typeof each !== "string" || !ENV_NAME_RE.test(each),
      )
    )
      return `${name}: unset must be a list of variable names`;
  }
  if (raw.model !== undefined) {
    if (
      typeof raw.model !== "string" ||
      !raw.model.trim() ||
      raw.model.length > 200 ||
      /[\x00-\x1f\x7f\s]/.test(raw.model.trim())
    )
      return `${name}: the model is one word, provider/model`;
    if (raw.agent !== "maki")
      return `${name}: only a maki profile names its model (Claude's go in its model slots)`;
  }
  if (raw.account !== undefined && raw.agent === "maki")
    return `${name}: maki has no accounts (it runs on its providers' keys)`;
  if (raw.account !== undefined) {
    if (
      !isRecord(raw.account) ||
      Object.keys(raw.account).length !== 1 ||
      typeof raw.account.id !== "string" ||
      !ACCOUNT_ID_RE.test(raw.account.id)
    )
      return `${name}: account must be {"id": "<1 to 40 lower-case letters, digits, - or _>"}`;
  }
  return null;
}

/** A valid profile, normalized, or null. */
export function normalizeProfile(raw: unknown): AgentProfile | null {
  if (profileError(raw) !== null) return null;
  const value = raw as Record<string, unknown>;
  const env = isRecord(value.env)
    ? Object.fromEntries(
        Object.entries(value.env).map(([key, each]) => [
          key,
          typeof each === "string"
            ? each
            : { file: (each as { file: string }).file.trim() },
        ]),
      )
    : undefined;
  const unset = Array.isArray(value.unset)
    ? [...new Set(value.unset as string[])]
    : undefined;
  return {
    name: (value.name as string).trim(),
    agent: value.agent as ProfileAgent,
    ...(typeof value.command === "string"
      ? { command: value.command.trim() }
      : {}),
    ...(env && Object.keys(env).length ? { env } : {}),
    ...(unset?.length ? { unset } : {}),
    ...(isRecord(value.account)
      ? { account: { id: value.account.id as string } }
      : {}),
    ...(typeof value.model === "string" ? { model: value.model.trim() } : {}),
  };
}

/** An account profile's agent and id (`claude/work`), or null. */
function accountKey(profile: {
  agent?: unknown;
  account?: unknown;
}): string | null {
  return isRecord(profile.account) && typeof profile.account.id === "string"
    ? `${profile.agent}/${profile.account.id}`
    : null;
}

/** Why a whole settings value is not valid, or null. */
export function profilesSettingsError(raw: unknown): string | null {
  if (!isRecord(raw)) return "profiles must be an object";
  if (!Array.isArray(raw.list)) return "profiles.list must be a list";
  if (raw.list.length > MAX_PROFILES) return `At most ${MAX_PROFILES} profiles`;
  const names = new Set<string>();
  const accounts = new Set<string>();
  for (const each of raw.list) {
    const error = profileError(each);
    if (error) return error;
    const name = (each as { name: string }).name.trim().toLowerCase();
    if (names.has(name))
      return `Two profiles are named ${(each as { name: string }).name.trim()}`;
    names.add(name);
    const account = accountKey(each as AgentProfile);
    if (account !== null) {
      if (accounts.has(account))
        return `Two profiles use the account ${account}`;
      accounts.add(account);
    }
  }
  if (raw.default !== undefined && typeof raw.default !== "string")
    return "profiles.default must be a profile name";
  if (
    typeof raw.default === "string" &&
    !profileNamed(
      raw.list.map((each) => normalizeProfile(each)!),
      raw.default,
    )
  )
    return `No profile is named ${raw.default}`;
  if (raw.launch !== undefined && typeof raw.launch !== "string")
    return "profiles.launch must be a launch profile's name";
  if (
    typeof raw.launch === "string" &&
    !launchProfileNamed(
      raw.list.map((each) => normalizeProfile(each)!),
      raw.launch,
    )
  )
    return `No launch profile is named ${raw.launch}`;
  if (
    raw.return_after_reset !== undefined &&
    typeof raw.return_after_reset !== "boolean"
  )
    return "profiles.return_after_reset must be true or false";
  if (raw.proxy !== undefined) {
    const error = proxyError(raw.proxy);
    if (error) return error;
  }
  if (raw.chain !== undefined)
    return chainError(
      raw.chain,
      raw.list
        .map((each) => normalizeProfile(each))
        .filter((each): each is AgentProfile => each !== null),
    );
  return null;
}

function proxyError(raw: unknown): string | null {
  if (!isRecord(raw)) return "profiles.proxy must be an object";
  if (raw.enabled !== undefined && typeof raw.enabled !== "boolean")
    return "profiles.proxy.enabled must be true or false";
  if (
    raw.hold_when_full_minutes !== undefined &&
    !holdValid(raw.hold_when_full_minutes)
  )
    return `profiles.proxy.hold_when_full_minutes must be a whole number of minutes from 0 to ${MAX_PROXY_HOLD_MINUTES}`;
  return null;
}

function holdValid(value: unknown): value is number {
  return (
    typeof value === "number" &&
    Number.isInteger(value) &&
    value >= 0 &&
    value <= MAX_PROXY_HOLD_MINUTES
  );
}

function normalizeProxy(raw: Record<string, unknown>): ProxySettings {
  return {
    enabled: raw.enabled !== false,
    hold_when_full_minutes: holdValid(raw.hold_when_full_minutes)
      ? raw.hold_when_full_minutes
      : DEFAULT_PROXY_HOLD_MINUTES,
  };
}

function lineValid(value: unknown): value is number {
  return typeof value === "number" && value >= 1 && value <= 100;
}

function emptyOrAgy(value: unknown): boolean {
  if (value === undefined || value === null) return true;
  if (Array.isArray(value)) return value.length === 0;
  if (typeof value === "string") return value === "" || value === "agy";
  return isRecord(value) && Object.keys(value).length === 0;
}

/** The user's own `agy`: a plain agy profile (no account, its own
 * command, no environment), whose usage Roamgate reads as `agy/own`. */
export function isOwnAgy(profile: {
  agent: string;
  account?: unknown;
  command?: unknown;
  env?: unknown;
}): boolean {
  return (
    profile.agent === "agy" &&
    !profile.account &&
    emptyOrAgy(profile.command) &&
    emptyOrAgy(profile.env)
  );
}

/** Whether Roamgate reads a profile's usage: an account profile, or the
 * user's own agy. Only those can be in the chain. */
export function tracksUsage(profile: {
  agent: string;
  account?: unknown;
  command?: unknown;
  env?: unknown;
}): boolean {
  return !!profile.account || isOwnAgy(profile);
}

/** The chain member of `list` so named (case-insensitive): any profile
 * whose usage Roamgate reads, whatever its agent. */
function accountNamed(
  list: readonly AgentProfile[],
  name: unknown,
): string | null {
  if (typeof name !== "string") return null;
  const wanted = name.trim().toLowerCase();
  return (
    list.find(
      (profile) =>
        tracksUsage(profile) && profile.name.toLowerCase() === wanted,
    )?.name ?? null
  );
}

/** What starts a model step of the chain (`model:astra`). */
export const CHAIN_MODEL_STEP_PREFIX = "model:";

/** A model step of the chain, as written (`model:astra`, any case): the
 * step's name, `model:` and its model family in lower case (1 to 40
 * letters, digits or `-`, a letter or digit first). The session goes on
 * with the newest model of that family its own endpoint lists (for
 * `astra`, the highest `gpt-<version>-astra`), the same Claude process
 * and account. */
export function chainModelStep(name: unknown): string | null {
  if (typeof name !== "string") return null;
  const text = name.trim().toLowerCase();
  if (!text.startsWith(CHAIN_MODEL_STEP_PREFIX)) return null;
  const family = text.slice(CHAIN_MODEL_STEP_PREFIX.length);
  return /^[a-z0-9][a-z0-9-]{0,39}$/.test(family)
    ? `${CHAIN_MODEL_STEP_PREFIX}${family}`
    : null;
}

/** A step of the chain: an account profile's name, or a model step. */
function chainStepNamed(
  list: readonly AgentProfile[],
  name: unknown,
): string | null {
  return chainModelStep(name) ?? accountNamed(list, name);
}

/** The account chain, what is not valid dropped or reset. */
export function normalizeChain(
  raw: Record<string, unknown>,
  list: readonly AgentProfile[],
): AccountChain {
  const accounts: string[] = [];
  for (const each of Array.isArray(raw.accounts) ? raw.accounts : []) {
    const name = chainStepNamed(list, each);
    if (name !== null && !accounts.includes(name)) accounts.push(name);
  }
  const line = (value: unknown, fallback: number) =>
    lineValid(value) ? value : fallback;
  const lines: Record<string, ChainLines> = {};
  for (const [key, own] of Object.entries(
    isRecord(raw.lines) ? raw.lines : {},
  )) {
    const name = chainStepNamed(list, key);
    if (name === null || !accounts.includes(name) || !isRecord(own)) continue;
    const kept: ChainLines = {};
    if (lineValid(own.five_hour)) kept.five_hour = own.five_hour;
    if (lineValid(own.weekly)) kept.weekly = own.weekly;
    if (Object.keys(kept).length) lines[name] = kept;
  }
  const member = (value: unknown) => {
    const name = accountNamed(list, value);
    return name !== null && accounts.includes(name) ? name : null;
  };
  const preferred = member(raw.preferred);
  const days = [
    ...new Set(
      (Array.isArray(raw.preferred_days) ? raw.preferred_days : []).filter(
        (day): day is number =>
          Number.isInteger(day) && (day as number) >= 0 && (day as number) <= 6,
      ),
    ),
  ].sort((a, b) => a - b);
  const lastResort = member(raw.last_resort);
  return {
    accounts,
    auto_switch: raw.auto_switch === true,
    five_hour_line: line(raw.five_hour_line, 95),
    weekly_line: line(raw.weekly_line, 98),
    ...(Object.keys(lines).length ? { lines } : {}),
    ...(preferred !== null ? { preferred } : {}),
    ...(days.length ? { preferred_days: days } : {}),
    ...(lastResort !== null ? { last_resort: lastResort } : {}),
    walk: CHAIN_WALKS.includes(raw.walk as ChainWalk)
      ? (raw.walk as ChainWalk)
      : "chain",
  };
}

/** Why a chain is not valid, or null. */
export function chainError(
  raw: unknown,
  list: readonly AgentProfile[],
): string | null {
  if (!isRecord(raw)) return "profiles.chain must be an object";
  if (raw.accounts !== undefined) {
    if (!Array.isArray(raw.accounts))
      return "profiles.chain.accounts must be a list of profiles whose usage Roamgate reads";
    for (const each of raw.accounts)
      if (chainStepNamed(list, each) === null)
        return `${typeof each === "string" ? each : "?"} has no usage Roamgate reads (an account profile, or your own agy), and is no model step (model:<family>)`;
  }
  const lines: unknown[] = ["five_hour_line", "weekly_line"]
    .filter((key) => raw[key] !== undefined)
    .map((key) => raw[key]);
  for (const own of Object.values(isRecord(raw.lines) ? raw.lines : {}))
    if (isRecord(own))
      for (const key of ["five_hour", "weekly"])
        if (own[key] !== undefined) lines.push(own[key]);
  if (lines.some((line) => !lineValid(line)))
    return "profiles.chain lines are percents from 1 to 100";
  if (raw.walk !== undefined && !CHAIN_WALKS.includes(raw.walk as ChainWalk))
    return "profiles.chain.walk must be chain, soonest_reset or most_headroom";
  return null;
}

/** Keeps what is valid: invalid profiles drop, an unknown default resets. */
export function normalizeProfilesSettings(raw: unknown): ProfilesSettings {
  const fallback = defaultProfilesSettings();
  if (!isRecord(raw)) return fallback;
  const seen = new Set<string>();
  const accounts = new Set<string>();
  const list: AgentProfile[] = [];
  for (const each of Array.isArray(raw.list) ? raw.list : []) {
    const profile = normalizeProfile(each);
    if (!profile || seen.has(profile.name.toLowerCase())) continue;
    // Two profiles never share an account's directory: the first keeps it.
    const account = accountKey(profile);
    if (account !== null) {
      if (accounts.has(account)) continue;
      accounts.add(account);
    }
    seen.add(profile.name.toLowerCase());
    list.push(profile);
    if (list.length >= MAX_PROFILES) break;
  }
  const wanted =
    typeof raw.default === "string" ? raw.default.trim() : fallback.default;
  let defaultName = profileNamed(list, wanted)?.name ?? BUILTIN_PROFILE_NAME;
  let launch =
    typeof raw.launch === "string"
      ? (launchProfileNamed(list, raw.launch)?.name ?? null)
      : null;
  // The default account is an account (or the built-in Claude: the user's
  // own sign-in, which the chain moves). A default that is a launch
  // profile (older settings: "Proxy") becomes the default launch profile
  // when none is set.
  if (!isBuiltinName(defaultName) && launchProfileNamed(list, defaultName)) {
    if (typeof raw.launch !== "string") launch = defaultName;
    defaultName = BUILTIN_PROFILE_NAME;
  }
  return {
    list,
    default: defaultName,
    ...(launch !== null && !isBuiltinName(launch) ? { launch } : {}),
    return_after_reset: raw.return_after_reset === true,
    ...(isRecord(raw.chain) ? { chain: normalizeChain(raw.chain, list) } : {}),
    ...(isRecord(raw.proxy) ? { proxy: normalizeProxy(raw.proxy) } : {}),
  };
}

function isBuiltinName(name: string): boolean {
  return name.toLowerCase() === BUILTIN_PROFILE_NAME.toLowerCase();
}

/**
 * A launch profile: how an agent starts (its command and environment),
 * whatever account it runs on. Every profile whose usage Roamgate does not
 * read (no account, not the user's own agy) is one; the built-in Claude,
 * as installed, included.
 */
export function isLaunchProfile(profile: {
  agent: string;
  account?: unknown;
  command?: unknown;
  env?: unknown;
}): boolean {
  return !tracksUsage(profile);
}

/** The launch profile so named (case-insensitive), the built-in included. */
export function launchProfileNamed(
  list: readonly AgentProfile[],
  name: string | null | undefined,
): AgentProfile | null {
  const found = profileNamed(list, name);
  return found && isLaunchProfile(found) ? found : null;
}

/** Every profile offered: the built-in Claude first unless redefined. */
export function allProfiles(list: readonly AgentProfile[]): AgentProfile[] {
  const own = list.some(
    (each) => each.name.toLowerCase() === BUILTIN_PROFILE_NAME.toLowerCase(),
  );
  return own ? [...list] : [builtinProfile(), ...list];
}

/** The profile of that name (case-insensitive), the built-in included. */
export function profileNamed(
  list: readonly AgentProfile[],
  name: string | null | undefined,
): AgentProfile | null {
  if (!name) return null;
  const wanted = name.trim().toLowerCase();
  return (
    allProfiles(list).find((each) => each.name.toLowerCase() === wanted) ?? null
  );
}

/** The program a profile runs. */
export function profileProgram(profile: AgentProfile): string {
  return profile.command || PROGRAM_BY_AGENT[profile.agent];
}

/**
 * A profile that changes nothing: plain `claude`, no environment, no
 * account. Roamgate starts it exactly as it did before profiles; another
 * agent's profile is never plain.
 */
export function isPlainProfile(profile: AgentProfile): boolean {
  return (
    profile.agent === "claude" &&
    !profile.account &&
    profileProgram(profile) === PROGRAM_BY_AGENT[profile.agent] &&
    !Object.keys(profile.env ?? {}).length &&
    !(profile.unset ?? []).length
  );
}

/**
 * What a profile's environment implies is removed: a profile that names
 * its own endpoint or token must not also send the pane's Anthropic key,
 * or go to Bedrock/Vertex because the pane says so.
 */
const IMPLIED_UNSET: Record<string, string[]> = {
  ANTHROPIC_AUTH_TOKEN: [
    "ANTHROPIC_API_KEY",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
  ],
  ANTHROPIC_API_KEY: [
    "ANTHROPIC_AUTH_TOKEN",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
  ],
  ANTHROPIC_BASE_URL: ["CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX"],
};

/** The variables a profile removes: its own list and the implied ones. */
export function profileUnset(profile: AgentProfile): string[] {
  const env = profile.env ?? {};
  const names = new Set(profile.unset ?? []);
  for (const key of Object.keys(env))
    for (const implied of IMPLIED_UNSET[key] ?? []) names.add(implied);
  for (const key of Object.keys(env)) names.delete(key);
  return [...names].sort();
}

/** What a browser is shown of a profile: secret files by path only. */
export type ProfileView = {
  name: string;
  agent: ProfileAgent;
  command?: string;
  builtin: boolean;
  env: { name: string; value?: string; file?: string }[];
  unset: string[];
  /** An account profile's id; the server adds its `dir` and `auth`. */
  account?: ProfileAccountView;
  /** maki's `provider/model`. */
  model?: string;
};

/** Whether an account's sign-in is there, as far as the server can tell. */
export type AccountAuthState =
  "unknown" | "signed_in" | "signed_out" | "needs_relogin";

export type ProfileAccountView = {
  id: string;
  /** The account's directory (`settings.profiles.get` only). */
  dir?: string;
  /** Its sign-in (`settings.profiles.get` only). */
  auth?: AccountAuthState;
  /** The clauth profile whose sign-in it reads, while clauth manages it. */
  clauth?: string;
};

export function profileView(
  profile: AgentProfile,
  builtin = false,
): ProfileView {
  return {
    name: profile.name,
    agent: profile.agent,
    ...(profile.command ? { command: profile.command } : {}),
    builtin,
    env: Object.entries(profile.env ?? {}).map(([name, value]) =>
      typeof value === "string" ? { name, value } : { name, file: value.file },
    ),
    unset: profile.unset ?? [],
    ...(profile.account ? { account: { id: profile.account.id } } : {}),
    ...(profile.model ? { model: profile.model } : {}),
  };
}

/** A usage limit an agent hit, from its message. */
export type UsageLimit = {
  /** "5-hour", "weekly", "session", "Opus"...; "usage" when not said. */
  kind: string;
  /** The message's own reset words ("5:20pm (America/Sao_Paulo)"). */
  resets: string | null;
  /** When it resets, if the message says (epoch ms). */
  resets_at: number | null;
  /** The time zone the message gave its reset in, if any. */
  zone?: string;
  /** When the agent reported it (the transcript record's time, epoch ms). */
  at?: number;
  message: string;
};

const MONTHS = [
  "jan",
  "feb",
  "mar",
  "apr",
  "may",
  "jun",
  "jul",
  "aug",
  "sep",
  "oct",
  "nov",
  "dec",
];

/** The UTC offset (ms) of a time zone at an instant; null when unknown. */
function zoneOffsetMs(timeZone: string, at: number): number | null {
  try {
    const parts = new Intl.DateTimeFormat("en-US", {
      timeZone,
      hourCycle: "h23",
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    }).formatToParts(new Date(at));
    const get = (type: string) =>
      Number(parts.find((part) => part.type === type)?.value);
    const asUtc = Date.UTC(
      get("year"),
      get("month") - 1,
      get("day"),
      get("hour"),
      get("minute"),
      get("second"),
    );
    return asUtc - Math.floor(at / 1000) * 1000;
  } catch {
    return null;
  }
}

/** The wall time in a zone (or the local zone) as an instant. */
function zonedTime(
  fields: { year: number; month: number; day: number; minutes: number },
  timeZone: string | null,
): number | null {
  const wall =
    Date.UTC(fields.year, fields.month, fields.day) + fields.minutes * 60_000;
  if (!timeZone) {
    const local = new Date(fields.year, fields.month, fields.day);
    return local.getTime() + fields.minutes * 60_000;
  }
  // Two passes settle a DST change between the guess and the answer.
  let guess = wall;
  for (let pass = 0; pass < 2; pass++) {
    const offset = zoneOffsetMs(timeZone, guess);
    if (offset === null) return null;
    guess = wall - offset;
  }
  return guess;
}

/** Today's date in a zone (or the local one). */
function zoneDate(at: number, timeZone: string | null) {
  if (!timeZone) {
    const date = new Date(at);
    return {
      year: date.getFullYear(),
      month: date.getMonth(),
      day: date.getDate(),
    };
  }
  const offset = zoneOffsetMs(timeZone, at) ?? 0;
  const date = new Date(at + offset);
  return {
    year: date.getUTCFullYear(),
    month: date.getUTCMonth(),
    day: date.getUTCDate(),
  };
}

/**
 * When "5:20pm (America/Sao_Paulo)" or "Oct 5 at 8am (America/Sao_Paulo)"
 * comes next after `now`; null when the words are not a time.
 */
export function parseResetTime(words: string, now: number): number | null {
  const match =
    /^(?:([A-Za-z]{3})[a-z]*\.?\s+(\d{1,2})(?:,?\s+(\d{4}))?\s+(?:at\s+)?)?(\d{1,2})(?::(\d{2}))?\s*([ap]m)?\s*(?:\(([^)]+)\))?\s*$/i.exec(
      words.trim(),
    );
  if (!match) return null;
  const [, monthWord, dayWord, yearWord, hourWord, minuteWord, ampm, zone] =
    match;
  let hour = Number(hourWord);
  const minute = minuteWord ? Number(minuteWord) : 0;
  if (hour > 23 || minute > 59) return null;
  if (ampm) {
    if (hour < 1 || hour > 12) return null;
    hour = (hour % 12) + (ampm.toLowerCase() === "pm" ? 12 : 0);
  } else if (!minuteWord) return null;
  const timeZone = zone?.trim() || null;
  if (timeZone && zoneOffsetMs(timeZone, now) === null) return null;
  const minutes = hour * 60 + minute;
  const today = zoneDate(now, timeZone);
  if (monthWord) {
    const month = MONTHS.indexOf(monthWord.toLowerCase());
    if (month < 0) return null;
    const day = Number(dayWord);
    let year = yearWord ? Number(yearWord) : today.year;
    let at = zonedTime({ year, month, day, minutes }, timeZone);
    // "Jan 2" read in December is next year's.
    if (at !== null && !yearWord && at < now - 86_400_000) {
      year += 1;
      at = zonedTime({ year, month, day, minutes }, timeZone);
    }
    return at;
  }
  let at = zonedTime({ ...today, minutes }, timeZone);
  if (at !== null && at <= now) {
    const tomorrow = zoneDate(at + 86_400_000 + 3_600_000, timeZone);
    at = zonedTime({ ...tomorrow, minutes }, timeZone);
  }
  return at;
}

/**
 * The usage limit a message reports, or null. Claude Code says "You've
 * hit your 5-hour limit · resets 5:20pm (America/Sao_Paulo)" (older:
 * "Claude AI usage limit reached|<epoch seconds>"); an API 429 says
 * rate_limit_error.
 */
export function parseUsageLimit(
  text: string,
  now: number = Date.now(),
): UsageLimit | null {
  if (!text) return null;
  const message = text.trim().slice(0, 400);
  const hit =
    /(?:you(?:'|’)ve|you have) (?:hit|reached) your (?:(.{1,40}?) )?limit(?:\s*[·•|-]\s*resets\s+([^\n]{1,80}))?/i.exec(
      message,
    );
  if (hit) {
    const resets = hit[2]?.trim().replace(/[.\s]+$/, "") || null;
    const zone = resets
      ? /\(([^)]+)\)\s*$/.exec(resets)?.[1]?.trim()
      : undefined;
    return {
      kind: hit[1]?.trim() || "usage",
      resets,
      resets_at: resets ? parseResetTime(resets, now) : null,
      ...(zone ? { zone } : {}),
      message,
    };
  }
  const legacy = /Claude AI usage limit reached\|(\d{9,11})/i.exec(message);
  if (legacy)
    return {
      kind: "usage",
      resets: null,
      resets_at: Number(legacy[1]) * 1000,
      message: "Claude AI usage limit reached",
    };
  if (
    /\b429\b/.test(message) &&
    /rate[_ ]limit/i.test(message) &&
    /error/i.test(message)
  )
    return { kind: "rate", resets: null, resets_at: null, message };
  return null;
}

/**
 * The model a profile runs, for a chip ("GLM 5p3" from glm-5p3, "Kimi
 * k3p1 pro" from kimi-k3p1-pro: shortModelName); its name when it sets no
 * model.
 */
export function profileModelLabel(profile: AgentProfile): string {
  const model = profile.env?.ANTHROPIC_MODEL;
  if (typeof model !== "string" || !model.trim()) return profile.name;
  return shortModelName(model);
}

/**
 * The usage limit a session stopped on, from the end of its transcript
 * (Claude Code's JSONL): the newest assistant record decides. An API
 * error record reporting a limit means limited; any other assistant
 * record, not (a later turn went through).
 */
export function latestUsageLimit(
  transcriptTail: string,
  now: number = Date.now(),
): UsageLimit | null {
  const lines = transcriptTail.split("\n");
  for (let index = lines.length - 1; index >= 0; index--) {
    const line = lines[index]!.trim();
    if (!line.startsWith("{") || !line.includes('"assistant"')) continue;
    let record: Record<string, unknown>;
    try {
      record = JSON.parse(line) as Record<string, unknown>;
    } catch {
      continue;
    }
    if (record.type !== "assistant") continue;
    if (record.isApiErrorMessage !== true) return null;
    const message = isRecord(record.message) ? record.message : {};
    const content = message.content;
    const text =
      typeof content === "string"
        ? content
        : Array.isArray(content)
          ? content
              .map((part) =>
                isRecord(part) && typeof part.text === "string"
                  ? part.text
                  : "",
              )
              .join(" ")
          : "";
    const at =
      typeof record.timestamp === "string" ? Date.parse(record.timestamp) : NaN;
    const limit =
      parseUsageLimit(text, Number.isFinite(at) ? at : now) ??
      (record.error === "rate_limit"
        ? {
            kind: "usage",
            resets: null,
            resets_at: null,
            message: text.trim().slice(0, 400),
          }
        : null);
    if (!limit) return null;
    // Claude Code's own fields, when it wrote them, say the reset exactly.
    const stop = usageLimitStopOf(record);
    if (stop) limit.resets_at = stop.resets_at;
    // Over once its reset time has passed.
    if (limit.resets_at !== null && limit.resets_at <= now) return null;
    return Number.isFinite(at) ? { ...limit, at } : limit;
  }
  return null;
}

/**
 * The model a session's transcript (Claude Code's JSONL, its end) last
 * answered with, among those `wanted` accepts, and when (epoch ms; null
 * when the record does not say); null when none is there. API errors and
 * Claude Code's own notices (<synthetic>) are not answers.
 */
export function latestSessionAnswer(
  transcriptTail: string,
  wanted: (model: string) => boolean = () => true,
): { model: string; at: number | null } | null {
  const lines = transcriptTail.split("\n");
  for (let index = lines.length - 1; index >= 0; index--) {
    const line = lines[index]!.trim();
    if (!line.startsWith("{") || !line.includes('"assistant"')) continue;
    let record: Record<string, unknown>;
    try {
      record = JSON.parse(line) as Record<string, unknown>;
    } catch {
      continue;
    }
    if (record.type !== "assistant" || record.isApiErrorMessage === true)
      continue;
    const message = isRecord(record.message) ? record.message : {};
    const model = message.model;
    if (typeof model !== "string" || !model || model === "<synthetic>")
      continue;
    if (!wanted(model)) continue;
    const at =
      typeof record.timestamp === "string" ? Date.parse(record.timestamp) : NaN;
    return { model, at: Number.isFinite(at) ? at : null };
  }
  return null;
}

/**
 * The model a session's transcript (its end) last names, whichever agent
 * wrote it: a Claude Code answer's (as latestSessionAnswer reads it), a
 * Pi model_change's or answer's, a Codex turn_context's. Null when none.
 */
export function latestTranscriptModel(transcriptTail: string): string | null {
  const lines = transcriptTail.split("\n");
  for (let index = lines.length - 1; index >= 0; index--) {
    const line = lines[index]!.trim();
    if (!line.startsWith("{") || !/"model(?:Id)?"/.test(line)) continue;
    let record: Record<string, unknown>;
    try {
      record = JSON.parse(line) as Record<string, unknown>;
    } catch {
      continue;
    }
    const message = isRecord(record.message) ? record.message : {};
    const payload = isRecord(record.payload) ? record.payload : {};
    const model =
      record.type === "assistant" && record.isApiErrorMessage !== true
        ? message.model
        : record.type === "message" && message.role === "assistant"
          ? message.model
          : record.type === "model_change"
            ? record.modelId
            : record.type === "turn_context"
              ? payload.model
              : null;
    if (typeof model === "string" && model.trim() && model !== "<synthetic>")
      return model.trim();
  }
  return null;
}

/** The model of latestSessionAnswer, or null. */
export function latestSessionModel(
  transcriptTail: string,
  wanted: (model: string) => boolean = () => true,
): string | null {
  return latestSessionAnswer(transcriptTail, wanted)?.model ?? null;
}

/**
 * Whether a session started with a model of its own (a profile switch's
 * switchModel, or /model) has answered with it since: Claude Code then
 * resumes on it by itself, and the choice is no longer needed. An answer
 * after the choice, with another model the profile serves, counts too:
 * the session moved on (a /model in its terminal).
 */
export function chosenModelAnswered(
  answer: { model: string; at: number | null },
  choice: { model: string; resolved?: string; at: string },
  profile: AgentProfile,
): boolean {
  if (sameModel(answer.model, choice.model)) return true;
  if (choice.resolved && sameModel(answer.model, choice.resolved)) return true;
  const chosenAt = Date.parse(choice.at);
  return (
    answer.at !== null &&
    Number.isFinite(chosenAt) &&
    answer.at > chosenAt &&
    profileServesModel(profile, answer.model)
  );
}

/**
 * Whether a profile's endpoint has a model: behind a gateway
 * (ANTHROPIC_BASE_URL), the models its slots name; else Claude's own.
 */
export function profileServesModel(
  profile: AgentProfile,
  model: string,
): boolean {
  const env = profile.env ?? {};
  if (!env.ANTHROPIC_BASE_URL) return /^claude-/.test(model);
  return MODEL_SLOTS.some((slot) => env[slot.env] === model);
}

/**
 * The model a session must be started with on a profile it moves to, or
 * null. Claude Code resumes a session on the model it last answered with,
 * which the new endpoint may not have (kimi-k3p1-pro on Anthropic's): then
 * the last model the session had there, else the profile's own model,
 * else, on Anthropic's endpoint, Opus.
 */
export function switchModel(
  transcriptTail: string | null,
  profile: AgentProfile,
): string | null {
  if (!transcriptTail) return null;
  const last = latestSessionModel(transcriptTail);
  if (!last || profileServesModel(profile, last)) return null;
  const served = latestSessionModel(transcriptTail, (model) =>
    profileServesModel(profile, model),
  );
  if (served) return served;
  const own = profile.env?.ANTHROPIC_MODEL;
  if (typeof own === "string" && own) return own;
  return profile.env?.ANTHROPIC_BASE_URL ? null : "opus";
}

/** Claude Code's model slots a profile may fill. */
export const MODEL_SLOTS = [
  { env: "ANTHROPIC_MODEL", label: "Main model" },
  { env: "ANTHROPIC_DEFAULT_OPUS_MODEL", label: "Opus slot" },
  { env: "ANTHROPIC_DEFAULT_SONNET_MODEL", label: "Sonnet slot" },
  { env: "ANTHROPIC_DEFAULT_HAIKU_MODEL", label: "Haiku slot" },
  { env: "ANTHROPIC_SMALL_FAST_MODEL", label: "Small, fast model" },
  { env: "CLAUDE_CODE_SUBAGENT_MODEL", label: "Subagent model" },
] as const;

import type { AccountChain } from "../../shared/agentProfiles";
import type {
  AccountUsage,
  AccountUsageBoard,
  UsageWindow,
} from "./accountUsage";

/** From this percent a window shows the warning colour. */
export const WARN_PERCENT = 80;
/** From this percent it shows the alarm colour. */
export const HIGH_PERCENT = 95;

export type WarnLevel = "ok" | "warn" | "high";

export function warnLevel(percent: number): WarnLevel {
  if (percent >= HIGH_PERCENT) return "high";
  if (percent >= WARN_PERCENT) return "warn";
  return "ok";
}

/** Whether a window still counts: its reset is ahead (or unknown). */
function live(window: UsageWindow, now: number) {
  if (!window.resets_at) return true;
  const at = Date.parse(window.resets_at);
  return Number.isNaN(at) || at > now;
}

/** An account's tightest live window: the one most used. */
export function tightestWindow(
  usage: AccountUsage | undefined,
  now = Date.now(),
): UsageWindow | null {
  let tightest: UsageWindow | null = null;
  for (const window of usage?.usage?.windows ?? []) {
    if (!live(window, now)) continue;
    if (!tightest || window.utilization > tightest.utilization)
      tightest = window;
  }
  return tightest;
}

/** A profile row as settings.profiles.get lists it (what the view needs). */
export type UsageProfile = {
  name: string;
  agent: string;
  command?: string;
  env?: unknown;
  account?: { id: string; auth?: string; clauth?: string };
};

/** The board key of the user's own agy (the server reads it as `agy/own`). */
export const OWN_AGY_KEY = "agy/own";

function emptyEnv(env: unknown) {
  if (env === undefined || env === null) return true;
  if (Array.isArray(env)) return env.length === 0;
  return typeof env === "object" && Object.keys(env).length === 0;
}

/** A plain agy profile: the user's own agy, whose usage is read too. */
export function isOwnAgy(profile: UsageProfile) {
  return (
    profile.agent === "agy" &&
    !profile.account &&
    (!profile.command || profile.command === "agy") &&
    emptyEnv(profile.env)
  );
}

/** Whether a profile has a usage reading: an account, or the own agy. */
export function hasUsage(profile: UsageProfile) {
  return !!profile.account || isOwnAgy(profile);
}

/** The board's reading of an account profile, or of the user's own agy. */
export function usageOf(
  board: AccountUsageBoard,
  profile: UsageProfile,
): AccountUsage | undefined {
  if (profile.account)
    return board.get(`${profile.agent}/${profile.account.id}`);
  return isOwnAgy(profile) ? board.get(OWN_AGY_KEY) : undefined;
}

/** The chip's words: the default account and its tightest window
 * ("Work 61% 7d"); null when the default is no account. */
export function chipText(
  profiles: readonly UsageProfile[],
  defaultName: string,
  board: AccountUsageBoard,
  now = Date.now(),
): { name: string; window: UsageWindow | null; level: WarnLevel } | null {
  const profile = profiles.find(
    (each) => each.name === defaultName && each.account,
  );
  if (!profile) return null;
  const window = tightestWindow(usageOf(board, profile), now);
  return {
    name: profile.name,
    window,
    level: window ? warnLevel(window.utilization) : "ok",
  };
}

/** The account the chain would move to next: the first of its order,
 * other than the default, signed in, whose live windows are all below its
 * lines. A sketch of the server's walk, for the summary. */
export function nextInChain(
  chain: AccountChain | undefined,
  profiles: readonly UsageProfile[],
  defaultName: string,
  board: AccountUsageBoard,
  now = Date.now(),
): string | null {
  if (!chain) return null;
  for (const name of chain.accounts) {
    if (name === defaultName || name === chain.last_resort) continue;
    const profile = profiles.find((each) => each.name === name);
    if (!profile?.account || profile.account.auth === "signed_out") continue;
    if (profile.account.auth === "needs_relogin") continue;
    const own = chain.lines?.[name];
    const crossed = (usageOf(board, profile)?.usage?.windows ?? []).some(
      (window) =>
        live(window, now) &&
        window.utilization >=
          (window.label === "5h" || window.label.startsWith("5h ")
            ? (own?.five_hour ?? chain.five_hour_line)
            : (own?.weekly ?? chain.weekly_line)),
    );
    if (!crossed) return name;
  }
  return chain.last_resort && chain.last_resort !== defaultName
    ? chain.last_resort
    : null;
}

/** The reasons of the moves the chain made on its own: what it takes
 * back after a reset (roamgate_accounts::sessions::CHAIN_WHYS). */
const CHAIN_WHYS = ["account_line", "usage_limit", "signed_out", "reset"];

/** Where the chain takes an agent's own sign-in back (with
 * return_after_reset), when the chain itself moved it onto `current`
 * (its newest own move in `switches`, newest first): the first earlier
 * account of that agent in the chain, and when its 5-hour window resets
 * (null: no reset ahead, back at the next check). Null: it stays. */
export function ownReturn(
  chain: AccountChain | undefined,
  profiles: readonly UsageProfile[],
  agent: string,
  current: string | null,
  switches: readonly { kind: string; to: string; why: string; ok: boolean }[],
  board: AccountUsageBoard,
  now = Date.now(),
): { to: string; at: number | null } | null {
  if (!chain || !current) return null;
  const position = chain.accounts.indexOf(current);
  if (position <= 0) return null;
  const mine = (name: string) =>
    profiles.find(
      (profile) =>
        profile.name === name && profile.agent === agent && profile.account,
    );
  const last = switches.find(
    (entry) => entry.kind === "own" && entry.ok && mine(entry.to),
  );
  if (!last || last.to !== current || !CHAIN_WHYS.includes(last.why))
    return null;
  const to = chain.accounts.slice(0, position).find((name) => {
    const auth = mine(name)?.account?.auth;
    return (
      !!mine(name) &&
      name !== chain.last_resort &&
      auth !== "signed_out" &&
      auth !== "needs_relogin"
    );
  });
  const profile = to ? mine(to) : undefined;
  if (!to || !profile) return null;
  const five = usageOf(board, profile)?.usage?.windows.find(
    (window) => window.label === "5h" || window.label.startsWith("5h "),
  );
  const reset = five?.resets_at ? Date.parse(five.resets_at) : Number.NaN;
  return { to, at: reset > now ? reset : null };
}

const STATUS_WORDS: Record<AccountUsage["status"], string> = {
  fresh: "Fresh",
  cached: "Last reading",
  failed: "Reading failed",
  rate_limited: "Rate limited",
  auth_expired: "Not signed in",
  unknown: "No usage to read",
};

/** How a reading is said: its status, and while there is none yet, why. */
export function readingWords(usage: AccountUsage | undefined): string {
  if (!usage) return "";
  const has = !!usage.usage?.windows.length;
  if (!has && usage.source === "clauth") return "Reading from clauth";
  if (!has && usage.status === "rate_limited")
    return "Rate limited, waiting for a first reading";
  const words = STATUS_WORDS[usage.status];
  return usage.error && usage.status === "cached"
    ? `${words} (${usage.error})`
    : words;
}

/** Where a reading comes from, in small words. */
export function sourceWords(usage: AccountUsage | undefined): string {
  if (usage?.source === "clauth") return "from clauth";
  if (usage?.source === "roamgate") return "from Roamgate";
  return "";
}

/** A session's run on an account (agent_profile.account.sessions). */
export type SessionRun = {
  session_id: string;
  profile: string;
  started_at: number;
  ended_at: number | null;
  tokens: { input_tokens?: number; output_tokens?: number } | null;
  title?: string | null;
  cwd?: string | null;
  pane?: { connection_id: string; pane_id: string } | null;
  /** The account chain leaves it on its profile. */
  pinned?: boolean;
};

/** A pane running now, as the session list names it. */
export type LivePane = {
  connectionId: string;
  runtimeGeneration: number;
  pane_id: string;
  workspace_id: string;
  serverLabel: string;
  workspaceLabel: string;
  tabLabel: string;
  terminal_title_stripped?: string;
};

/** A session as the Usage view shows it. */
export type NamedSession = SessionRun & {
  name: string;
  /** Workspace (and connection) it runs in, or its directory. */
  place: string;
  live: LivePane | null;
  tokensIn: number;
  tokensOut: number;
};

function basename(path: string) {
  return (
    path
      .replace(/[/\\]+$/, "")
      .split(/[/\\]/)
      .pop() ?? path
  );
}

/** Names a session as the session list does: its pane's title in its
 * workspace when it runs now, else its transcript's title, else its
 * directory; never its id unless nothing else is known. */
export function nameSession(
  run: SessionRun,
  panes: readonly LivePane[],
): NamedSession {
  const live =
    (run.pane &&
      panes.find(
        (pane) =>
          pane.connectionId === run.pane!.connection_id &&
          pane.pane_id === run.pane!.pane_id,
      )) ||
    null;
  const name =
    live?.terminal_title_stripped?.trim() ||
    run.title?.trim() ||
    live?.tabLabel ||
    (run.cwd ? basename(run.cwd) : "") ||
    `Session ${run.session_id.slice(0, 8)}`;
  const place = live
    ? [live.workspaceLabel, live.serverLabel].filter(Boolean).join(" · ")
    : run.cwd
      ? basename(run.cwd)
      : "";
  return {
    ...run,
    name,
    place,
    live,
    tokensIn: run.tokens?.input_tokens ?? 0,
    tokensOut: run.tokens?.output_tokens ?? 0,
  };
}

/** Sessions most spent first; the same session's runs stay apart. */
export function sortSessions(sessions: readonly NamedSession[]) {
  return [...sessions].sort(
    (a, b) =>
      b.tokensIn + b.tokensOut - (a.tokensIn + a.tokensOut) ||
      b.started_at - a.started_at,
  );
}

/** "12.3k", "1.2M": a token count in a few characters. */
export function shortCount(count: number): string {
  if (count >= 1_000_000) return `${(count / 1_000_000).toFixed(1)}M`;
  if (count >= 1_000) return `${(count / 1_000).toFixed(1)}k`;
  return String(count);
}

/** The window's start for a period: today or this week (from Monday). */
export function periodStart(period: "today" | "week", now = new Date()) {
  const start = new Date(now);
  start.setHours(0, 0, 0, 0);
  if (period === "week")
    start.setDate(start.getDate() - ((start.getDay() + 6) % 7));
  return start.getTime();
}

/** When a window resets, in a few words ("resets 5:20 PM", "resets Tue 9:00"). */
export function resetWords(at: string | undefined, now = new Date()) {
  if (!at) return "";
  const when = new Date(at);
  if (Number.isNaN(when.getTime())) return "";
  const sameDay = when.toDateString() === now.toDateString();
  return `resets ${when.toLocaleString(
    undefined,
    sameDay
      ? { hour: "numeric", minute: "2-digit" }
      : { weekday: "short", hour: "numeric", minute: "2-digit" },
  )}`;
}

/** What a menu row says of an account's usage: its 5-hour and weekly use
 * ("5h 34% · 7d 61%", each the tightest of its windows: Claude's per-model
 * weeks and agy's model groups fold in), the soonest reset of those, the
 * warning level of the higher, and every window in `title`. */
export type MenuMeter = {
  text: string;
  level: WarnLevel;
  title: string;
  /** The windows shown as bars: the tightest 5h and 7d, so labelled. */
  bars: UsageWindow[];
};

const PERIODS = ["5h", "7d"] as const;

export function menuMeter(
  usage: AccountUsage | undefined,
  now = new Date(),
): MenuMeter | null {
  const windows = (usage?.usage?.windows ?? []).filter((window) =>
    live(window, now.getTime()),
  );
  const shown: UsageWindow[] = [];
  for (const period of PERIODS) {
    let tightest: UsageWindow | null = null;
    for (const window of windows) {
      if (window.label !== period && !window.label.startsWith(`${period} `))
        continue;
      if (!tightest || window.utilization > tightest.utilization)
        tightest = window;
    }
    if (tightest) shown.push(tightest);
  }
  if (!shown.length) {
    const words = readingWords(usage);
    return words && usage?.status !== "fresh"
      ? { text: words, level: "ok", title: words, bars: [] }
      : null;
  }
  const percents = shown.map(
    (window, index) => `${PERIODS[index]} ${Math.round(window.utilization)}%`,
  );
  const soonest = shown
    .map((window) => window.resets_at)
    .filter((at): at is string => !!at && !Number.isNaN(Date.parse(at)))
    .sort((a, b) => Date.parse(a) - Date.parse(b))[0];
  const reset = resetWords(soonest, now);
  const top = Math.max(...shown.map((window) => window.utilization));
  const lines = windows.map((window) => {
    const at = resetWords(window.resets_at, now);
    return `${window.label}: ${Math.round(window.utilization)}%${at ? `, ${at}` : ""}`;
  });
  const state = readingWords(usage);
  const source = sourceWords(usage);
  return {
    text: [...percents, reset].filter(Boolean).join(" · "),
    level: warnLevel(top),
    bars: shown.map((window, index) => ({
      label: PERIODS[index]!,
      utilization: window.utilization,
      resets_at: window.resets_at,
    })),
    title: [...lines, [state, source].filter(Boolean).join(", ")]
      .filter(Boolean)
      .join("\n"),
  };
}

/** An account whose sign-in is gone: signed out, to sign in again, or
 * its usage reading refused for an expired sign-in. Everywhere that says
 * so offers its sign-in. */
export function isSignedOut(
  auth: string | undefined,
  usage: AccountUsage | undefined,
): boolean {
  return (
    auth === "signed_out" ||
    auth === "needs_relogin" ||
    usage?.status === "auth_expired"
  );
}

/** How an account's sign-in reads in a menu ("signed in", "not ready"). */
export function authWords(auth: string | undefined): string {
  switch (auth) {
    case "signed_in":
      return "signed in";
    case "signed_out":
      return "not signed in";
    case "needs_relogin":
      return "sign in again";
    case undefined:
    case "":
    case "unknown":
      return "";
    default:
      return auth.replace(/_/g, " ");
  }
}

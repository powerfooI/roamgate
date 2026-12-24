import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  ArrowLeftRight,
  Cpu,
  Gauge,
  Hourglass,
  Pin,
  TriangleAlert,
} from "lucide-react";
import { shortModelName } from "../../../shared/agentModels";
import { ModelLabel } from "./ModelChip";
import { ModelStepChip, providerName } from "./ModelStepChip";
import type { ConnectionClient } from "../api";
import {
  activeLimit,
  BUILTIN_LAUNCH,
  isLaunchOffered,
  modelTitle,
  type OfferedProfile,
  resetTime,
  refreshSessionProfile,
  retrySession,
  queuedSwitchWords,
  type ModelStepOffer,
  type SessionProfile,
  usageSummary,
  useSessionProfile,
} from "../sessionProfiles";
import {
  ActionsMenu,
  type ActionsMenuGroup,
  type ActionsMenuItem,
} from "./ActionsMenu";
import { UsageMeter } from "./UsageMeter";
import {
  type AccountUsage,
  type AccountUsageBoard,
  type UsageWindow,
  useAccountUsage,
} from "../accountUsage";
import {
  isOwnAgy,
  isSignedOut,
  menuMeter,
  OWN_AGY_KEY,
  readingWords,
  resetWords,
  type WarnLevel,
  warnLevel,
} from "../usageView";
import { openUsageView } from "../usageViewOpen";
import { useLimitPause } from "../limitPauses";
import { AccountSignInDialog, type SignInTarget } from "./AccountSignIn";
import { shortcutLabel } from "../shortcutPreferences";
import {
  accountTitle,
  agentName,
  runningWords,
  type SessionAccount,
  sessionAccountOf,
  useSessionAccounts,
} from "../sessionAccounts";
import "./ProfileChip.css";

/**
 * The pane session's agent, model, account and launch profile in one
 * compact chip, for a chat's header row or a terminal's toolbar: its
 * model and account ("Fable 5 | work"), the agent's name only when it is
 * not Claude, and a small mark when the launch profile is not "as
 * installed" (Proxy). With `showModel` it says the model (over a chat,
 * the header's chip is the only one saying it); a lone profile's chip
 * then only says it. Everything else (the whole model, who chose the
 * account, usage, switching, Running now) is in its title and its menu.
 * When the session stopped on a usage limit, "Limit | 5:20 PM" (the whole
 * message in its title; its menu offers Retry and switching accounts) and
 * a short "Use <profile>" for the likeliest one. `compact` (a phone's chat
 * header): the gauge and the running account's 5h %, coloured as in the
 * menu, whose "Running now" header names the account. In a chat's header
 * its words give way first (ProfileChip.css): the session's name keeps
 * its room, and the chip shrinks to its icon before the name is cut.
 */
export function ProfileChip({
  client,
  paneId,
  enabled,
  agentStatus,
  showModel = false,
  compact = false,
  chatMode,
  onError,
}: {
  client: ConnectionClient;
  paneId: string;
  /** The pane runs a Claude (terminal or conversation mode). */
  enabled: boolean;
  agentStatus: string | undefined;
  /** Say the model the session runs (the pane shows its terminal). */
  showModel?: boolean;
  /** A phone's chat header: the gauge and the 5h % only. */
  compact?: boolean;
  /** Whether the pane is currently in chat (conversation) mode. */
  chatMode?: boolean;
  onError?: (message: string) => void;
}) {
  const profile = useSessionProfile(client, paneId, enabled, agentStatus);
  const account = sessionAccountOf(
    useSessionAccounts(),
    client.connectionId,
    paneId,
  );
  // Paused by the limit: its own chip says so; the menu keeps its choices.
  const paused = !!useLimitPause(client.connectionId, paneId);
  const board = useAccountUsage();
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const [signingIn, setSigningIn] = useState<SignInTarget | null>(null);
  const chipRef = useRef<HTMLButtonElement | null>(null);
  const room = usePaneRoom(chipRef);
  const data = profile.data;
  if (!enabled || !data) return null;
  const model = showModel && data.model ? shortModelName(data.model) : null;
  if (!data.session_id || data.profiles.length < 2)
    return model ? (
      <span
        className="terminal-pane-action profile-chip is-labelled is-model"
        title={modelTitle(data)}
        aria-label={`Model: ${model}`}
      >
        <Cpu size={14} aria-hidden="true" />
        <ModelLabel label={model} />
      </span>
    ) : null;
  const current = data.profile ?? data.default;
  // A server that splits launch profiles from accounts says both.
  const split = data.launch !== undefined;
  const notDefault = split
    ? (!!data.account && data.account !== data.default) ||
      data.launch !== data.default_launch
    : current !== data.default;
  // Past a limit, the way on is another account (the launch profile stays).
  const others = split
    ? data.profiles.filter(
        (each) =>
          !isLaunchOffered(each) &&
          each.name !== data.account &&
          each.agent === (account?.agent ?? "claude"),
      )
    : data.profiles.filter((each) => each.name !== current);
  const limit = activeLimit(profile);
  // How it starts, when not as installed: "Proxy".
  const launchTag =
    split && data.launch !== BUILTIN_LAUNCH ? (data.launch ?? "") : "";
  // The likeliest way on: back to the default, else the first other.
  const next =
    others.find((each) => each.default && notDefault) ?? others[0] ?? null;
  const report = (result: { ok: boolean; reason?: string }) => {
    if (!result.ok && result.reason) onError?.(result.reason);
  };
  const run = (name: string, afterLimit: boolean) => {
    void profile
      .switchTo(name, afterLimit ? limit?.resets_at : null)
      .then(report);
  };
  const retry = () => void retrySession(client, paneId).then(report);
  const open = (event: React.MouseEvent<HTMLElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    setMenu({ x: rect.left, y: rect.bottom + 4 });
  };
  // Exact figures when the session runs Roamgate's Claude mod.
  const usage = usageSummary(data.usage);
  const resets = limit ? resetTime(limit) : "";
  const limitTitle = limit
    ? `${limit.message.replace(/ · (?=resets )/i, " | ")}${resets ? `\nResets ${resets} here.` : ""}`
    : "";
  // The account it runs on ("work"), and the agent's name when it is
  // not Claude ("Codex | codex-work", the user's own agy: "Agy").
  const running = runningWords(account);
  const agentWord = running && account?.agent !== "claude" ? running.agent : "";
  // A Claude session's account: the server's word for the pane, else its
  // profile's.
  const who =
    running && (running.account || account?.agent !== "claude")
      ? running.account
      : split
        ? (data.account ?? "")
        : notDefault
          ? (data.label ?? current)
          : "";
  const shown = profileParts(
    compact ? 0 : room,
    !!limit && !paused,
    !!next,
    !!profile.switching || !!model || !!agentWord || !!who,
  );
  // Its words: a switch under way, else agent, model and account.
  const words =
    compact || !shown.chipLabel
      ? null
      : profile.switching
        ? { switching: `${profile.switching}...` }
        : { agent: agentWord, model, who };
  const launchTitle = launchTag
    ? `Launched with the ${launchTag} launch profile`
    : "";
  const fiveHour = compact
    ? fiveHourPercent(data, current, account, board)
    : null;
  const menuInput: Omit<ProfileMenuInput, "board"> = {
    data,
    current,
    usage: usage ?? "",
    account,
    chatMode,
    limitResets: limit ? resets : null,
    switching: !!profile.switching,
    close: () => setMenu(null),
    actions: {
      retry,
      run: (name, afterLimit) => run(name, afterLimit),
      launch: (name) => void profile.switchTo({ launch: name }).then(report),
      ownSignIn: () =>
        void profile.switchTo({ account: null }, null, false).then(report),
      pin: (pinned) => void profile.pin(pinned).then(report),
      move: (name) => void profile.switchTo(name, null, true).then(report),
      modelStep: (step) => void profile.modelStep(step).then(report),
      openUsage: openUsageView,
      signIn: (each) =>
        setSigningIn({
          profile: each.name,
          usageKey: each.account
            ? `${each.agent}/${each.account.id}`
            : undefined,
        }),
    },
  };
  const queued = data.queued ?? null;
  return (
    <>
      {queued ? (
        <span
          className="terminal-pane-action is-labelled profile-queued"
          role="status"
          title={`${queuedSwitchWords(queued)}: a restart now would stop them. It switches once they end.`}
        >
          <Hourglass size={13} aria-hidden="true" />
          {compact ? null : <span>{queuedSwitchWords(queued)}</span>}
          <button
            type="button"
            className="profile-queued-cancel"
            aria-label={`Cancel the switch to ${queued.account ?? queued.profile}`}
            title="Cancel the queued switch"
            onClick={() => void profile.cancelQueued().then(report)}
          >
            Cancel
          </button>
        </span>
      ) : null}
      {limit && !paused ? (
        <>
          <button
            type="button"
            className="terminal-pane-action is-labelled profile-limit"
            title={limitTitle}
            aria-label={`Usage limit hit${resets ? `, resets ${resets}` : ""}: options`}
            aria-haspopup="menu"
            onClick={open}
          >
            <TriangleAlert size={13} aria-hidden="true" />
            {shown.limitLabel ? (
              <span>{resets ? `Limit | ${resets}` : "Limit"}</span>
            ) : null}
          </button>
          {next && shown.next ? (
            <button
              type="button"
              className="terminal-pane-action is-labelled profile-next"
              title={`Continue with ${next.name}${next.label !== next.name ? ` (${next.label})` : ""}`}
              aria-label={`Continue with ${next.name}`}
              disabled={!!profile.switching}
              onClick={() => run(next.name, !next.default)}
            >
              <span>Use {next.name}</span>
            </button>
          ) : null}
        </>
      ) : null}
      <button
        ref={chipRef}
        type="button"
        data-gives-way=""
        className={`terminal-pane-action profile-chip${words || fiveHour !== null ? " is-labelled" : ""}${notDefault && !split ? " is-other" : ""}${compact ? " is-compact" : ""}`}
        title={`${data.model ? `Model: ${data.model}\n` : ""}${
          account ? `Agent: ${agentName(account.agent)}\n` : ""
        }${
          split
            ? `Runs on ${data.account ?? "your own sign-in"}, launched with ${data.launch === BUILTIN_LAUNCH ? "Claude, as installed" : `the ${data.launch} launch profile`}${data.returns_at ? `. Back to ${data.returns_to} at ${new Date(data.returns_at).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}` : ""}`
            : notDefault
              ? `Runs with the ${current} profile (${data.label ?? current}); default: ${data.default}${data.returns_at ? `. Back to ${data.returns_to} at ${new Date(data.returns_at).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}` : ""}`
              : `Runs with the ${current} profile`
        }${
          // Who chose the account, when the line above does not say it all.
          account?.account && (account.via || !split)
            ? `\n${accountTitle(account)}`
            : ""
        }${usage ? `\n${usage}` : ""}`}
        aria-label={`${
          notDefault ? `Profile: ${current}` : "Run with another profile"
        }${launchTitle ? ` (${launchTitle})` : ""}${fiveHour !== null ? ` (5h usage ${fiveHour}%)` : ""}`}
        aria-haspopup="menu"
        onClick={open}
      >
        <Gauge size={14} aria-hidden="true" />
        {fiveHour !== null ? (
          <span
            className="profile-chip-usage profile-menu-usage-pct"
            data-level={warnLevel(fiveHour)}
          >
            {fiveHour}%
          </span>
        ) : null}
        {words ? (
          <span className="profile-chip-account">
            {"switching" in words ? (
              words.switching
            ) : (
              <>
                {words.agent ? (
                  <span className="profile-chip-agent">
                    {words.agent}
                    {words.model || words.who ? " | " : ""}
                  </span>
                ) : null}
                {words.model ? (
                  <ModelLabel
                    className="profile-chip-model"
                    label={words.model}
                  />
                ) : null}
                {words.model && words.who ? (
                  <span className="profile-chip-sep"> | </span>
                ) : null}
                {words.who ? (
                  <span className="profile-chip-who">{words.who}</span>
                ) : null}
              </>
            )}
          </span>
        ) : null}
        {launchTag ? (
          <span className="profile-chip-launch" title={launchTitle}>
            <ArrowLeftRight size={11} aria-hidden="true" />
          </span>
        ) : null}
      </button>
      {menu
        ? createPortal(
            <ProfileMenu
              x={menu.x}
              y={menu.y}
              input={menuInput}
              onClose={() => setMenu(null)}
            />,
            document.body,
          )
        : null}
      {signingIn ? (
        <AccountSignInDialog
          client={client}
          target={signingIn}
          onClose={() => setSigningIn(null)}
          onSignedIn={() => void refreshSessionProfile(client, paneId)}
        />
      ) : null}
    </>
  );
}

/** The open menu: reads the accounts' usage from the shared board (the
 * server's pushes keep it; nothing is fetched on open). */
function ProfileMenu({
  x,
  y,
  input,
  onClose,
}: {
  x: number;
  y: number;
  input: Omit<ProfileMenuInput, "board">;
  onClose: () => void;
}) {
  const board = useAccountUsage();
  const { header, groups } = profileMenu({ ...input, board });
  return (
    <ActionsMenu
      x={x}
      y={y}
      header={header}
      className="profile-menu"
      onClose={onClose}
      groups={groups}
    />
  );
}

/** What the profile menu needs to build itself. */
export type ProfileMenuInput = {
  data: SessionProfile;
  current: string;
  /** What the session's Claude mod says of its usage, if anything. */
  usage: string;
  /** The account the session runs on, as the server says it. */
  account?: SessionAccount;
  /** Fallback chat-mode indicator when `data.owner` is absent. */
  chatMode?: boolean;
  /** The usage limit's reset time when the session stopped on one ("" for
   * none known), null when it did not. */
  limitResets: string | null;
  switching: boolean;
  board: AccountUsageBoard;
  close: () => void;
  actions: {
    retry: () => void;
    run: (name: string, afterLimit: boolean) => void;
    /** Runs the session with another launch profile, same account. */
    launch?: (name: string) => void;
    /** Leaves the session's own account: the user's own sign-in, which
     * the chain moves. */
    ownSignIn?: () => void;
    pin: (pinned: boolean) => void;
    move: (name: string) => void;
    /** Runs the chat on a model step (Claude Code stays), or back on its
     * account's Claude with null. */
    modelStep?: (step: string | null) => void;
    openUsage: () => void;
    /** Starts an account profile's sign-in. */
    signIn: (profile: OfferedProfile) => void;
  };
  now?: Date;
};

type PeriodWindow = { period: "5h" | "7d"; window: UsageWindow };

const PERIODS = ["5h", "7d"] as const;

function isLiveWindow(window: UsageWindow, nowMs: number) {
  if (!window.resets_at) return true;
  const at = Date.parse(window.resets_at);
  return Number.isNaN(at) || at > nowMs;
}

/** The board reading for a profile: an account's, or the user's own agy. */
function usageForProfile(
  board: AccountUsageBoard,
  profile: OfferedProfile,
): AccountUsage | undefined {
  if (profile.account)
    return board.get(`${profile.agent}/${profile.account.id}`);
  return isOwnAgy(profile) ? board.get(OWN_AGY_KEY) : undefined;
}

/** Tightest live 5h and 7d windows from a reading, preserving each period label. */
function periodWindows(
  usage: AccountUsage | undefined,
  nowMs: number,
): { live: UsageWindow[]; periods: PeriodWindow[] } {
  const live = (usage?.usage?.windows ?? []).filter((window) =>
    isLiveWindow(window, nowMs),
  );
  const periods: PeriodWindow[] = [];
  for (const period of PERIODS) {
    let tightest: UsageWindow | null = null;
    for (const window of live) {
      if (window.label !== period && !window.label.startsWith(`${period} `))
        continue;
      if (!tightest || window.utilization > tightest.utilization)
        tightest = window;
    }
    if (tightest) periods.push({ period, window: tightest });
  }
  return { live, periods };
}

function isNotReadyAuth(auth: string | undefined): boolean {
  return !!auth && auth !== "signed_in" && auth !== "unknown";
}

type CompactPart = { label: string; text: string; utilization: number };
type CompactUsage = { parts: CompactPart[]; level: WarnLevel };
type RowState = {
  text: string;
  tone: "current" | "warn" | "high" | "muted";
  alert?: boolean;
};

type AccountRowInfo = {
  unusable: boolean;
  /** Signed out: the row signs it in. */
  signIn?: boolean;
  /** Why it cannot be used, said under the row. */
  reason?: string;
  state?: RowState;
  compact?: CompactUsage;
  title?: string;
};

function buildCompact(periods: PeriodWindow[]): CompactUsage | undefined {
  if (!periods.length) return undefined;
  const both = periods.length === 2;
  const parts = periods.map(({ period, window }) => ({
    label: period,
    text: both
      ? `${Math.round(window.utilization)}%`
      : `${period} ${Math.round(window.utilization)}%`,
    utilization: window.utilization,
  }));
  const top = Math.max(...periods.map(({ window }) => window.utilization));
  return { parts, level: warnLevel(top) };
}

/** The usage reading of the account a session runs on now (the menu
 * header's bars, the phone chip's 5h %), its sign-in state and its name. */
function runningUsage(
  data: SessionProfile,
  current: string,
  account: SessionAccount | undefined,
  board: AccountUsageBoard,
): {
  usage?: AccountUsage;
  auth?: string;
  name: string;
  profile?: OfferedProfile;
} {
  const onProfile = account
    ? ((account.account
        ? data.profiles.find(
            (each) =>
              each.name === account.account && each.agent === account.agent,
          )
        : undefined) ??
      (account.agent === "agy"
        ? data.profiles.find((each) => isOwnAgy(each))
        : undefined))
    : data.profiles.find((each) => each.name === current);
  const usage = onProfile
    ? usageForProfile(board, onProfile)
    : account?.agent === "agy"
      ? board.get(OWN_AGY_KEY)
      : undefined;
  return {
    usage,
    auth: onProfile?.account?.auth,
    profile: onProfile,
    name:
      onProfile?.name ??
      account?.account ??
      (account ? agentName(account.agent) : current),
  };
}

/** The running account's 5h use (a whole %), when there is a live reading
 * and the account can be used; null otherwise. */
export function fiveHourPercent(
  data: SessionProfile,
  current: string,
  account: SessionAccount | undefined,
  board: AccountUsageBoard,
  now: Date = new Date(),
): number | null {
  const { usage, auth } = runningUsage(data, current, account, board);
  if (isSignedOut(auth, usage) || isNotReadyAuth(auth)) return null;
  const five = periodWindows(usage, now.getTime()).periods.find(
    (each) => each.period === "5h",
  );
  return five ? Math.round(five.window.utilization) : null;
}

/** Plain-word status and compact 5h/7d usage for an account menu row. */
function accountRowInfo(
  profile: OfferedProfile,
  usage: AccountUsage | undefined,
  now: Date,
  isCurrent: boolean,
): AccountRowInfo {
  const auth = profile.account?.auth;
  if (isSignedOut(auth, usage)) {
    return {
      unusable: true,
      signIn: !!profile.account,
      state: {
        text: isCurrent
          ? "current | signed out: sign in again"
          : "signed out: sign in again",
        tone: "warn",
        alert: true,
      },
      title: profile.account
        ? `Signed out: sign ${profile.name} in again`
        : "Signed out: sign in again",
    };
  }
  if (isNotReadyAuth(auth)) {
    return {
      unusable: true,
      state: {
        text: isCurrent ? "current | not ready" : "not ready",
        tone: "muted",
      },
      reason: `Its sign-in is not ready (${auth?.replace(/_/g, " ")})`,
      title: "Not ready",
    };
  }
  const { live, periods } = periodWindows(usage, now.getTime());
  const compact = buildCompact(periods);
  const title = menuMeter(usage, now)?.title;
  const atLimitWindows = live.filter((window) => window.utilization >= 100);
  const atLimit = atLimitWindows.length > 0 || !!usage?.usage?.limit_reached;
  if (atLimit) {
    const resetSource = atLimitWindows.length > 0 ? atLimitWindows : live;
    const soonest = resetSource
      .map((window) => window.resets_at)
      .filter((at): at is string => !!at && !Number.isNaN(Date.parse(at)))
      .sort((a, b) => Date.parse(a) - Date.parse(b))[0];
    const reset = resetWords(soonest, now);
    const limitText = reset ? `at its limit (${reset})` : "at its limit";
    return {
      unusable: true,
      state: {
        text: isCurrent ? `current | ${limitText}` : limitText,
        tone: "high",
      },
      reason: reset
        ? `At its usage limit until ${reset}: nothing left to run on`
        : "At its usage limit: nothing left to run on",
      compact,
      title,
    };
  }
  if (isCurrent) {
    return {
      unusable: false,
      state: { text: "current", tone: "current" },
      compact,
      title,
    };
  }
  if (compact?.level === "high") {
    return {
      unusable: false,
      state: { text: "near its limit", tone: "high" },
      compact,
      title,
    };
  }
  return {
    unusable: false,
    compact,
    title,
  };
}

/** The header's full 5h and 7d usage bars (the only bars in the menu). */
function HeaderUsage({
  name,
  auth,
  usage,
  now,
  onSignIn,
}: {
  name: string;
  auth: string | undefined;
  usage: AccountUsage | undefined;
  now: Date;
  /** Signs the running account in (when it is an account profile). */
  onSignIn?: () => void;
}) {
  if (isSignedOut(auth, usage)) {
    return (
      <span className="profile-menu-signed-out">
        <span className="profile-menu-state is-warn">
          <TriangleAlert size={12} aria-hidden="true" />
          <span>signed out: sign in again</span>
        </span>
        {onSignIn ? (
          <button
            type="button"
            className="profile-menu-sign-in"
            aria-label={`Sign ${name} in`}
            onClick={onSignIn}
          >
            Sign in
          </button>
        ) : null}
      </span>
    );
  }
  if (isNotReadyAuth(auth)) {
    return <span className="profile-menu-state is-muted">not ready</span>;
  }
  if (!usage) return null;
  const { periods } = periodWindows(usage, now.getTime());
  if (!periods.length) {
    const words = readingWords(usage);
    if (!words || usage.status === "fresh") return null;
    return <span className="profile-menu-usage-note">{words}</span>;
  }
  return (
    <>
      {periods.map(({ period, window }) => (
        <UsageMeter
          key={period}
          profile={name}
          label={period}
          utilization={window.utilization}
          resetsAt={window.resets_at}
          compact
          now={now}
        />
      ))}
    </>
  );
}

/** Right-side status badge and compact "5h% | 7d%" readout for a menu row. */
function AccountRowMeta({ info }: { info: AccountRowInfo }) {
  if (!info.state && !info.compact) return null;
  return (
    <span className="profile-menu-row-meta">
      {info.state ? (
        <span className={`profile-menu-state is-${info.state.tone}`}>
          {info.state.alert ? (
            <TriangleAlert size={12} aria-hidden="true" />
          ) : null}
          <span>{info.state.text}</span>
        </span>
      ) : null}
      {info.compact ? (
        <span
          className="profile-menu-compact-usage"
          data-level={info.compact.level}
        >
          {info.compact.parts.map((part, index) => (
            <span key={part.label}>
              {index > 0 ? (
                <span className="profile-menu-usage-sep"> | </span>
              ) : null}
              <span
                className="profile-menu-usage-pct"
                data-level={warnLevel(part.utilization)}
              >
                {part.text}
              </span>
            </span>
          ))}
        </span>
      ) : null}
    </span>
  );
}

/**
 * Whether an account row can be clicked, and what it says of it: a
 * signed-out one signs it in, and one that cannot be used says why under
 * it (a disabled row's tooltip does not show on a phone, nor on every
 * desktop browser), so no click is swallowed without a word.
 */
function rowUse(
  info: AccountRowInfo,
  active: boolean,
  switching: boolean,
): Pick<ActionsMenuItem, "disabled" | "extra" | "title"> {
  if (info.signIn)
    return {
      disabled: switching,
      title: info.title,
      extra: <span className="profile-menu-item-sub">Opens its sign-in</span>,
    };
  const reason = !active && info.unusable ? info.reason : undefined;
  return {
    disabled: switching || active || info.unusable,
    title: reason
      ? `${reason}${info.title ? `\n${info.title}` : ""}`
      : info.title,
    ...(reason
      ? { extra: <span className="profile-menu-item-sub">{reason}</span> }
      : {}),
  };
}

/** How another agent's profile reads in "Hand it to another agent…". */
function otherAgentLabel(profile: OfferedProfile): string {
  const agent = agentName(profile.agent);
  if (!profile.account && profile.name.toLowerCase() === agent.toLowerCase())
    return agent;
  if (profile.name === agent) return agent;
  return `${agent} (${profile.name})`;
}

/** The model step the session is on, as it can take it now. */
function onStep(data: SessionProfile): ModelStepOffer | null {
  const steps = data.model_steps;
  if (!steps?.on) return null;
  return (
    steps.steps.find((each) => each.step === steps.on) ?? {
      step: steps.on,
      family: steps.on.slice("model:".length),
      model: data.model ?? steps.on,
      provider: "codex",
    }
  );
}

/** Subtitle for the "Running now" header: agent, model, account, and who
 * chose it ("Claude Code | Opus 5.5 on perso", "Claude Code | GPT 6.3
 * astra via Codex"). */
function headerSubtitle(
  data: SessionProfile,
  current: string,
  currentProfile: OfferedProfile | undefined,
  account: SessionAccount | undefined,
  usage: string,
): string {
  let base: string;
  const claude = (account?.agent ?? currentProfile?.agent) === "claude";
  const step = onStep(data);
  if (claude && step) {
    // A model step: the model first, and who answers it.
    base = `Claude Code | ${shortModelName(step.model)} via ${providerName(step.provider)}`;
  } else if (claude) {
    // The model first, then the account it runs on.
    const who = account
      ? account.account
      : currentProfile?.account
        ? currentProfile.name
        : null;
    const model = data.model ? shortModelName(data.model) : "";
    base = `Claude Code${model ? ` | ${model}` : ""}${who ? ` on ${who}` : ""}`;
  } else if (account) {
    const agent = agentName(account.agent);
    const repeats =
      !!account.account &&
      account.account.toLowerCase() === agent.toLowerCase() &&
      account.via !== "clauth";
    base =
      account.account && !repeats ? `${agent} on ${account.account}` : agent;
  } else if (currentProfile?.account) {
    const agent = agentName(currentProfile.agent);
    const repeats = currentProfile.name.toLowerCase() === agent.toLowerCase();
    base = repeats ? agent : `${agent} on ${currentProfile.name}`;
  } else {
    base = current;
  }
  // The launch profile it runs through, said beside the account; never a
  // launch profile of another agent (a conversation moved to AGY keeps its
  // Claude session's launch profile).
  const launchAgent = data.profiles.find(
    (each) => each.name === data.launch,
  )?.agent;
  const runningAgent = account?.agent ?? currentProfile?.agent;
  if (
    data.launch !== undefined &&
    (!launchAgent || !runningAgent || launchAgent === runningAgent)
  )
    base += ` (${data.launch === BUILTIN_LAUNCH ? "as installed" : `through ${data.launch}`})`;
  const isDefault =
    data.launch !== undefined
      ? !data.account && data.launch === data.default_launch
      : current === data.default &&
        (!account || currentProfile?.agent === account.agent);
  let why = "";
  if (account?.via === "clauth") {
    why = data.pinned ? "chosen by clauth, pinned" : "chosen by clauth";
  } else if (data.pinned) {
    why = "pinned";
  } else if (isDefault) {
    why = "the default";
  }
  const suffix = why ? ` (${why})` : "";
  return `${base}${suffix}${usage ? ` | ${usage}` : ""}`;
}

/**
 * The profile menu:
 * - Header ("Running now"): current agent/account, who chose it, and the ONLY
 *   full 5h/7d usage bars in the menu.
 * - "Usage limit" (when stopped on a limit): Retry action without duplicating bars.
 * - "Anthropic accounts" ("Continue this conversation on…" for another
 *   agent): same-agent accounts with compact 5h | 7d percentages,
 *   plain-word states, and the pin toggle below.
 * - "Other models (Claude Code stays)": the chain's model steps
 *   (otherModels).
 * - "Hand it to another agent…": other agents' profiles in chat mode, or a
 *   muted note in terminal mode.
 * - "Start a new session with…": collapsible submenu of every profile, no bars.
 * - Bottom link: "Usage of all accounts" with shortcut.
 */
export function profileMenu({
  data,
  current,
  usage,
  account,
  chatMode,
  limitResets,
  switching,
  board,
  close,
  actions,
  now = new Date(),
}: ProfileMenuInput): {
  header: { title: string; subtitle: string; extra?: React.ReactNode };
  groups: ActionsMenuGroup[];
} {
  const limit = limitResets !== null;
  const resets = limitResets ?? "";
  const currentProfile = data.profiles.find((each) => each.name === current);
  const runningAgent = account?.agent ?? currentProfile?.agent ?? "claude";
  const runningAccountName = account
    ? account.account
    : currentProfile?.account || (currentProfile && isOwnAgy(currentProfile))
      ? currentProfile.name
      : null;
  const isChatMode =
    data.owner !== undefined
      ? data.owner === "conversation"
      : (chatMode ?? false);

  // Header account & usage (the ONLY full bars in the menu).
  const {
    usage: headerUsage,
    auth: headerAuth,
    name: headerBarName,
    profile: headerProfile,
  } = runningUsage(data, current, account, board);
  const headerHasExtra =
    isSignedOut(headerAuth, headerUsage) ||
    isNotReadyAuth(headerAuth) ||
    (!!headerUsage &&
      (periodWindows(headerUsage, now.getTime()).periods.length > 0 ||
        (!!readingWords(headerUsage) && headerUsage.status !== "fresh")));

  // Same-agent accounts for "Continue this conversation on…".
  const hasExplicitSameAgentAccount = data.profiles.some(
    (each) => each.agent === runningAgent && !!each.account,
  );
  const rawSameAgentAccounts = data.profiles.filter(
    (each) =>
      each.agent === runningAgent &&
      (!!each.account || (hasExplicitSameAgentAccount && isOwnAgy(each))),
  );
  const isCurrentAccount = (each: OfferedProfile) =>
    runningAccountName !== null
      ? each.name === runningAccountName
      : each.name === current;
  // On a model step, the session's account is not what answers: its row
  // takes it back to the account's Claude.
  const step = runningAgent === "claude" ? onStep(data) : null;
  // Place the current account first so the user sees it at the top of the list.
  const sameAgentAccounts = [
    ...rawSameAgentAccounts.filter(isCurrentAccount),
    ...rawSameAgentAccounts.filter((each) => !isCurrentAccount(each)),
  ];

  // Other agents' profiles for "Hand it to another agent…".
  const otherAgentProfiles = data.profiles.filter(
    (each) => each.agent !== runningAgent,
  );

  // The running agent's launch profiles, when the server tells them from
  // accounts: how the agent starts, whatever account it runs on.
  const split = data.launch !== undefined;
  const launchProfiles = split
    ? data.profiles.filter(
        (each) => isLaunchOffered(each) && each.agent === runningAgent,
      )
    : [];
  // A session on an account of its own can go back to the user's own
  // sign-in (the one the chain moves).
  const ownSignInItem: ActionsMenuItem[] =
    split && data.account && actions.ownSignIn
      ? [
          {
            key: "own-sign-in",
            leading: <span className="profile-menu-dot" aria-hidden="true" />,
            label: "Your own sign-in",
            extra: (
              <span className="profile-menu-item-sub">
                The account the chain picks.
              </span>
            ),
            disabled: switching,
            action: () => {
              close();
              actions.ownSignIn?.();
            },
          },
        ]
      : [];

  const anyUsageProfile = data.profiles.some(
    (each) => !!each.account || isOwnAgy(each),
  );
  const pinTarget = runningAccountName ?? current;

  const pinItem: ActionsMenuItem = {
    key: "pin",
    leading: (
      <Pin size={13} className="profile-menu-pin-icon" aria-hidden="true" />
    ),
    label: data.pinned
      ? `Unpin from ${pinTarget}`
      : `Keep this conversation on ${pinTarget}`,
    extra: (
      <span className="profile-menu-item-sub">
        {data.pinned
          ? "Let automatic switching move it."
          : "Automatic switching won't move it."}
      </span>
    ),
    className: "profile-menu-pin",
    disabled: switching,
    action: () => {
      close();
      actions.pin(!data.pinned);
    },
  };

  const groups: ActionsMenuGroup[] = [
    ...(limit
      ? [
          {
            key: "usage-limit",
            label: resets ? `Usage limit | resets ${resets}` : "Usage limit",
            items: [
              {
                key: "retry",
                label: `Retry with ${runningAccountName ?? current}`,
                extra: (
                  <span className="profile-menu-item-sub">
                    Sends continue (the limit may be over)
                  </span>
                ),
                disabled: switching,
                action: () => {
                  close();
                  actions.retry();
                },
              },
            ],
          },
        ]
      : []),
    ...(sameAgentAccounts.length > 0
      ? [
          {
            key: "continue-on",
            label:
              runningAgent === "claude"
                ? "Anthropic accounts"
                : "Continue this conversation on…",
            description: `Same conversation, another ${agentName(runningAgent)} account.`,
            items: [
              ...sameAgentAccounts.map((each): ActionsMenuItem => {
                const home = isCurrentAccount(each);
                const active = home && !step;
                const info = accountRowInfo(
                  each,
                  usageForProfile(board, each),
                  now,
                  active,
                );
                return {
                  key: `move-${each.name}`,
                  leading: (
                    <span
                      className={`profile-menu-dot${active ? " is-current" : ""}`}
                      aria-hidden="true"
                    >
                      {active ? "●" : ""}
                    </span>
                  ),
                  label: each.name,
                  meta:
                    info.state || info.compact ? (
                      <AccountRowMeta info={info} />
                    ) : undefined,
                  ...rowUse(info, active, switching),
                  className: active ? "is-current" : undefined,
                  action: info.signIn
                    ? () => {
                        close();
                        actions.signIn(each);
                      }
                    : home && step
                      ? () => {
                          close();
                          actions.modelStep?.(null);
                        }
                      : () => {
                          close();
                          actions.move(each.name);
                        },
                };
              }),
              ...ownSignInItem,
              pinItem,
            ],
          },
        ]
      : data.pinned
        ? [
            {
              key: "continue-on",
              label: "Account pin",
              items: [pinItem],
            },
          ]
        : []),
    ...otherModels({
      data,
      runningAgent,
      step,
      board,
      now,
      switching,
      close,
      actions,
    }),
    ...(launchProfiles.length > 1 && actions.launch
      ? [
          {
            key: "launch-with",
            label: "Launch it with…",
            description:
              "Same conversation and account; how the agent starts changes.",
            items: launchProfiles.map((each): ActionsMenuItem => {
              const active = each.name === data.launch;
              return {
                key: `launch-${each.name}`,
                leading: (
                  <span
                    className={`profile-menu-dot${active ? " is-current" : ""}`}
                    aria-hidden="true"
                  >
                    {active ? "●" : ""}
                  </span>
                ),
                label:
                  each.name === BUILTIN_LAUNCH
                    ? "Claude, as installed"
                    : each.name,
                detail:
                  [
                    each.label !== each.name ? each.label : "",
                    each.default_launch ? "default" : "",
                  ]
                    .filter(Boolean)
                    .join(", ") || undefined,
                className: active ? "is-current" : undefined,
                disabled: switching || active,
                action: () => {
                  close();
                  actions.launch?.(each.name);
                },
              };
            }),
          },
        ]
      : []),
    ...(otherAgentProfiles.length > 0
      ? [
          {
            key: "handoff-agent",
            label: "Hand it to another agent…",
            description: isChatMode
              ? "The conversation carries over; the agent changes."
              : "Only chat sessions can change agent.",
            className: isChatMode ? undefined : "profile-menu-terminal-note",
            items: isChatMode
              ? otherAgentProfiles.map((each): ActionsMenuItem => {
                  const info = accountRowInfo(
                    each,
                    usageForProfile(board, each),
                    now,
                    false,
                  );
                  return {
                    key: `handoff-${each.name}`,
                    label: otherAgentLabel(each),
                    meta:
                      info.state || info.compact ? (
                        <AccountRowMeta info={info} />
                      ) : undefined,
                    ...rowUse(info, false, switching),
                    action: info.signIn
                      ? () => {
                          close();
                          actions.signIn(each);
                        }
                      : () => {
                          close();
                          actions.run(each.name, limit && !each.default);
                        },
                  };
                })
              : [],
          },
        ]
      : []),
    {
      key: "start-new",
      label: "Start a new session with…",
      description: "Restarts the agent; the conversation starts fresh.",
      collapsible: true,
      defaultCollapsed:
        sameAgentAccounts.length > 0 || otherAgentProfiles.length > 0,
      // Launch profiles have their own group.
      items: data.profiles
        .filter((each) => !launchProfiles.includes(each))
        .map(
          (each): ActionsMenuItem => ({
            key: `start-${each.name}`,
            label: each.name,
            detail:
              each.label !== each.name
                ? `${each.label}${each.default ? ", default" : ""}`
                : each.default
                  ? "default"
                  : undefined,
            disabled: each.name === current || switching,
            action: () => {
              close();
              actions.run(each.name, false);
            },
          }),
        ),
    },
    ...(anyUsageProfile
      ? [
          {
            key: "usage-footer",
            label: "Usage",
            hideTitle: true,
            items: [
              {
                key: "usage-view",
                label: "Usage of all accounts",
                detail: shortcutLabel("usage.open"),
                action: () => {
                  close();
                  actions.openUsage();
                },
              },
            ],
          },
        ]
      : []),
  ];

  return {
    header: {
      title: "Running now",
      subtitle: headerSubtitle(data, current, currentProfile, account, usage),
      ...(headerHasExtra
        ? {
            extra: (
              <HeaderUsage
                name={headerBarName}
                auth={headerAuth}
                usage={headerUsage}
                now={now}
                onSignIn={
                  headerProfile?.account
                    ? () => {
                        close();
                        actions.signIn(headerProfile);
                      }
                    : undefined
                }
              />
            ),
          }
        : {}),
    },
    groups,
  };
}

const OTHER_MODELS = "Other models (Claude Code stays)";

/**
 * "Other models (Claude Code stays)": the chain's model steps a Claude
 * chat can run on, each a model (its name, its provider as a badge), not
 * an account: the usage of the sign-in it bills, and picking one pins the
 * chat to it through the proxy. Without the proxy, or in a terminal, a
 * one-line note instead; nothing when the chain has no model step.
 */
function otherModels({
  data,
  runningAgent,
  step,
  board,
  now,
  switching,
  close,
  actions,
}: {
  data: SessionProfile;
  runningAgent: string;
  step: ModelStepOffer | null;
  board: AccountUsageBoard;
  now: Date;
  switching: boolean;
  close: () => void;
  actions: ProfileMenuInput["actions"];
}): ActionsMenuGroup[] {
  const offer = data.model_steps;
  if (runningAgent !== "claude" || !offer?.chained.length || !actions.modelStep)
    return [];
  const note = (description: string): ActionsMenuGroup[] => [
    {
      key: "other-models",
      label: OTHER_MODELS,
      hideTitle: true,
      description,
      className: "profile-menu-terminal-note",
      items: [],
    },
  ];
  if (!offer.proxy) return note("Other models need the proxy.");
  if (!offer.conversation)
    return note("Only chat sessions can run another model.");
  const bills = offer.bills;
  const billed = bills
    ? data.profiles.find((each) => each.name === bills.profile)
    : undefined;
  const usage = bills?.usage_key ? board.get(bills.usage_key) : undefined;
  return [
    {
      key: "other-models",
      label: OTHER_MODELS,
      description: offer.steps.length
        ? "Same conversation and agent; another provider's model answers."
        : "The proxy lists none of the chain's models now.",
      items: offer.steps.map((each): ActionsMenuItem => {
        const active = step?.step === each.step;
        const name = shortModelName(each.model);
        const info = billed
          ? accountRowInfo(billed, usage, now, active)
          : undefined;
        const use = info
          ? rowUse(info, active, switching)
          : { disabled: switching || active };
        return {
          key: `model-${each.step}`,
          leading: (
            <span
              className={`profile-menu-dot${active ? " is-current" : ""}`}
              aria-hidden="true"
            >
              {active ? "●" : ""}
            </span>
          ),
          label: `${name} via ${providerName(each.provider)}`,
          labelNode: <ModelStepChip label={name} provider={each.provider} />,
          meta:
            info && (info.state || info.compact) ? (
              <AccountRowMeta info={info} />
            ) : undefined,
          ...use,
          title: `${each.model}${bills ? `, billed to ${bills.profile}` : ""}${use.title ? `\n${use.title}` : ""}`,
          extra: use.extra ?? (
            <span className="profile-menu-item-sub">
              Claude Code, answered by {name}
            </span>
          ),
          className: active ? "is-current" : undefined,
          action:
            info?.signIn && billed
              ? () => {
                  close();
                  actions.signIn(billed);
                }
              : () => {
                  close();
                  actions.modelStep?.(each.step);
                },
        };
      }),
    },
  ];
}

/** Rough widths (px) of what the profile adds to the pane's toolbar. */
const WIDTH = { limitLabel: 115, next: 95, chipLabel: 85 };

/**
 * What fits beside the chat header's own content, most useful first: the
 * limit's reset time, the "Use <profile>" shortcut, the profile's model.
 * Everything stays in the menu and the titles. In Zen the header's middle
 * is under Zen's tab, so only the pane's right half (less what the header
 * keeps there) is room.
 */
export function profileParts(
  room: number,
  limit: boolean,
  next: boolean,
  chipLabel: boolean,
) {
  let left = room;
  const take = (wanted: boolean, width: number) => {
    if (!wanted || left < width) return false;
    left -= width;
    return true;
  };
  const limitLabel = take(limit, WIDTH.limitLabel);
  return {
    limitLabel,
    next: take(limit && next, WIDTH.next),
    chipLabel: take(chipLabel, WIDTH.chipLabel),
  };
}

/** The room (px) the pane gives the profile's words, kept up to date. */
function usePaneRoom(ref: React.RefObject<HTMLElement | null>): number {
  const [room, setRoom] = useState(Number.POSITIVE_INFINITY);
  useEffect(() => {
    const toolbar = ref.current?.closest(".terminal-pane-toolbar");
    const pane = toolbar?.parentElement;
    if (!pane) return;
    const measure = () => {
      const width = pane.getBoundingClientRect().width;
      const zen = !!pane.closest(".app.zen");
      // Zen: its tab hangs over the middle; the header's actions (about
      // 160px) and the toolbar's icons (about 120px) need the right half.
      setRoom(Math.max(0, zen ? width / 2 - 300 : width - 620));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(pane);
    return () => observer.disconnect();
  });
  return room;
}

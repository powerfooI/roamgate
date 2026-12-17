import {
  ChevronDown,
  ChevronRight,
  Gauge,
  Users,
  RefreshCw,
  Settings2,
} from "lucide-react";
import { PanelHeading } from "./PanelHeading";
import { PanelEmptyState } from "./PanelEmptyState";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { AccountChain } from "../../../shared/agentProfiles";
import {
  type AccountUsage,
  type AccountUsageBoard,
  type CachedProfilesSnapshot,
  type OwnAccounts,
  getCachedProfiles,
  setCachedProfiles,
  useAccountUsage,
} from "../accountUsage";
import { bridge } from "../api";
import { openConfiguration } from "../configurationOpen";
import { shortcutMatches } from "../shortcutPreferences";
import {
  hasUsage,
  isSignedOut,
  type LivePane,
  type NamedSession,
  nameSession,
  nextInChain,
  ownReturn,
  periodStart,
  readingWords,
  type SessionRun,
  shortCount,
  sortSessions,
  sourceWords,
  tightestWindow,
  type UsageProfile,
  usageOf,
} from "../usageView";
import {
  openServerSession,
  useAllServerAgentSessions,
} from "../useAllServerAgentSessions";
import { AUTH_WORDS, AccountLogin, type SignInClient } from "./AccountSignIn";
import { CloseButton } from "./CloseButton";
import { focusDialogElement } from "./dialogFocus";
import { UsageMeter } from "./UsageMeter";
import "./PanelDialog.css";
import "./UsageView.css";

/** One move of the chain (agent_profile.account.switches). */
export type SwitchEntry = {
  at: number;
  kind: "default" | "session" | "own";
  from: string;
  to: string;
  why: string;
  reading?: string;
  ok: boolean;
  error?: string;
};

export type Period = "today" | "week";

/** Per-account lazy session breakdown state. */
export type AccountSessionsState = {
  expanded: boolean;
  status: "idle" | "loading" | "loaded" | "error";
  sessions: NamedSession[];
  error?: string;
};

const AGENT_WORDS: Record<string, string> = {
  claude: "Claude Code",
  codex: "Codex",
  agy: "Antigravity",
};

const WHY_WORDS: Record<string, string> = {
  account_line: "past a line",
  usage_limit: "usage limit",
  preferred_day: "preferred day",
  user: "by you",
  signed_out: "needs a new sign-in",
  reset: "back after a reset",
};

/** Switches the view shows (more are read, to find the own sign-in's
 * last move). */
const SWITCHES_SHOWN = 10;

const SWITCH_KIND_WORDS: Record<SwitchEntry["kind"], string> = {
  default: "Default",
  session: "A session",
  own: "Your own sign-in",
};

const OWN_AGENTS = [
  { agent: "claude", words: "Claude Code", file: "~/.claude" },
  { agent: "codex", words: "Codex", file: "~/.codex" },
] as const;

/** What the view shows; everything it reads, given (tests, a harness). */
export type UsageViewData = {
  profiles: UsageProfile[];
  defaultName: string;
  chain?: AccountChain;
  board: AccountUsageBoard;
  /** Sessions by account profile name (used directly when `sessionStates` is omitted). */
  sessions: Record<string, NamedSession[]>;
  /** Per-account lazy session state (expanded, loading, loaded, error). */
  sessionStates?: Record<string, AccountSessionsState>;
  switches: SwitchEntry[];
  period: Period;
  now?: number;
  /** The account each agent's own sign-in follows. */
  own?: OwnAccounts;
  /** What the chain moved goes back once an earlier account reset. */
  returnAfterReset?: boolean;
};

export type UsageViewActions = {
  onPeriod: (period: Period) => void;
  onMakeDefault: (name: string) => void;
  onOpenSession: (session: NamedSession) => void;
  onOpenSettings: () => void;
  onToggleSessions?: (name: string) => void;
  onRefreshSessions?: (name: string) => void;
  /** Makes an agent's own sign-in follow another account (null: none). */
  onSetOwn?: (agent: "claude" | "codex", profile: string | null) => void;
  /** Signs a signed-out account in from its card (the server's). */
  signIn?: { client: SignInClient; onSignedIn: (name: string) => void };
};

function SessionList({
  sessions,
  onOpen,
}: {
  sessions: NamedSession[];
  onOpen: (session: NamedSession) => void;
}) {
  return (
    <ul>
      {sessions.map((session) => (
        <li key={`${session.session_id}-${session.started_at}`}>
          <span className="usage-session-name">
            {session.live ? (
              <button
                type="button"
                className="usage-link"
                title="Open it"
                onClick={() => onOpen(session)}
              >
                {session.name}
              </button>
            ) : (
              session.name
            )}
          </span>
          <span className="usage-session-place">{session.place}</span>
          <span className="usage-session-tokens">
            {shortCount(session.tokensIn)} in, {shortCount(session.tokensOut)}{" "}
            out
          </span>
          <span className="usage-session-when">
            {new Date(session.started_at).toLocaleString(undefined, {
              weekday: "short",
              hour: "numeric",
              minute: "2-digit",
            })}
            {session.pinned ? " · pinned" : ""}
          </span>
        </li>
      ))}
    </ul>
  );
}

function AccountCard({
  profile,
  usage,
  position,
  isDefault,
  sessions,
  sessionState,
  actions,
}: {
  profile: UsageProfile;
  usage: AccountUsage | undefined;
  position: number | null;
  isDefault: boolean;
  sessions: NamedSession[];
  sessionState?: AccountSessionsState;
  actions: UsageViewActions;
}) {
  const account = profile.account;
  const lazySessions = !!actions.onToggleSessions;
  const displayedSessions = lazySessions
    ? (sessionState?.sessions ?? [])
    : sessions;
  const tokensIn = displayedSessions.reduce(
    (sum, each) => sum + each.tokensIn,
    0,
  );
  const tokensOut = displayedSessions.reduce(
    (sum, each) => sum + each.tokensOut,
    0,
  );
  const [signingIn, setSigningIn] = useState(false);
  // A signed-out account (its sign-in file, or its reading refused) says
  // so as a button that signs it in, unless clauth manages it.
  const signedOut =
    !!account && !account.clauth && isSignedOut(account.auth, usage);
  const signInWords = account?.clauth
    ? "clauth manages this sign-in"
    : account
      ? signedOut && account.auth !== "signed_out"
        ? AUTH_WORDS.needs_relogin
        : AUTH_WORDS[account.auth ?? "unknown"]
      : "your own sign-in";
  const signIn =
    signedOut && actions.signIn ? (
      <button
        type="button"
        className="usage-link usage-sign-in"
        aria-label={`Sign ${profile.name} in`}
        aria-expanded={signingIn}
        onClick={() => setSigningIn(true)}
      >
        {signInWords}
      </button>
    ) : (
      signInWords
    );
  return (
    <article className="usage-card" aria-label={profile.name}>
      <header className="usage-card-head">
        <div>
          <h3>
            {profile.name}
            {isDefault ? <span className="usage-badge">Default</span> : null}
            {position !== null ? (
              <span className="usage-badge is-quiet">#{position} in chain</span>
            ) : null}
            {usage?.usage?.limit_reached ? (
              <span className="usage-badge is-limit">Limit reached</span>
            ) : null}
          </h3>
          <p>
            {[
              AGENT_WORDS[profile.agent] ?? profile.agent,
              usage?.usage?.plan,
              usage?.usage?.email,
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
          <p>
            {signIn}
            {usage ? ` · ${readingWords(usage)}` : ""}
            {usage?.error && usage.status === "failed"
              ? ` (${usage.error})`
              : ""}
            {sourceWords(usage) ? (
              <small className="usage-source"> · {sourceWords(usage)}</small>
            ) : null}
          </p>
        </div>
        {isDefault ? null : (
          <button
            type="button"
            className="usage-button"
            onClick={() => actions.onMakeDefault(profile.name)}
          >
            Make default
          </button>
        )}
      </header>
      {signingIn && account && actions.signIn ? (
        <AccountLogin
          client={actions.signIn.client}
          target={{
            profile: profile.name,
            usageKey: `${profile.agent}/${account.id}`,
          }}
          onDone={() => setSigningIn(false)}
          onSignedIn={() => actions.signIn?.onSignedIn(profile.name)}
        />
      ) : null}
      <div className="usage-meters">
        {usage?.usage?.windows.length ? (
          usage.usage.windows.map((window) => (
            <UsageMeter
              key={window.label}
              profile={profile.name}
              label={window.label}
              utilization={window.utilization}
              resetsAt={window.resets_at}
            />
          ))
        ) : (
          <p className="usage-note">No reading yet.</p>
        )}
      </div>
      {lazySessions ? (
        account ? (
          <div className="usage-sessions">
            <div className="usage-sessions-head">
              <button
                type="button"
                className="usage-sessions-toggle"
                aria-expanded={sessionState?.expanded ?? false}
                onClick={() => actions.onToggleSessions?.(profile.name)}
              >
                {sessionState?.expanded ? (
                  <ChevronDown size={14} aria-hidden="true" />
                ) : (
                  <ChevronRight size={14} aria-hidden="true" />
                )}
                <span>
                  {sessionState?.expanded ? "Hide sessions" : "Show sessions"}
                </span>
              </button>
              {sessionState?.expanded && sessionState.status === "loaded" ? (
                <div className="usage-sessions-meta">
                  <small className="usage-sessions-summary">
                    {displayedSessions.length
                      ? `${displayedSessions.length}, ${shortCount(tokensIn)} in, ${shortCount(tokensOut)} out`
                      : "none"}
                  </small>
                  {actions.onRefreshSessions ? (
                    <button
                      type="button"
                      className="usage-sessions-refresh"
                      aria-label={`Refresh ${profile.name} sessions`}
                      title="Refresh sessions"
                      onClick={() => actions.onRefreshSessions?.(profile.name)}
                    >
                      <RefreshCw size={12} aria-hidden="true" />
                      <span>Refresh</span>
                    </button>
                  ) : null}
                </div>
              ) : null}
            </div>
            {sessionState?.expanded ? (
              sessionState.status === "loading" ? (
                <p className="usage-note usage-sessions-status" role="status">
                  Loading sessions…
                </p>
              ) : sessionState.status === "error" ? (
                <div className="usage-sessions-error" role="alert">
                  <p className="usage-note">
                    {sessionState.error ?? "Could not load sessions."}
                  </p>
                  {actions.onRefreshSessions ? (
                    <button
                      type="button"
                      className="usage-button"
                      onClick={() => actions.onRefreshSessions?.(profile.name)}
                    >
                      Retry
                    </button>
                  ) : null}
                </div>
              ) : displayedSessions.length ? (
                <SessionList
                  sessions={displayedSessions}
                  onOpen={actions.onOpenSession}
                />
              ) : (
                <p className="usage-note">No sessions in this period.</p>
              )
            ) : null}
          </div>
        ) : null
      ) : (
        <div className="usage-sessions">
          <h4>
            Sessions{" "}
            <small>
              {displayedSessions.length
                ? `${displayedSessions.length}, ${shortCount(tokensIn)} in, ${shortCount(tokensOut)} out`
                : "none"}
            </small>
          </h4>
          {displayedSessions.length ? (
            <SessionList
              sessions={displayedSessions}
              onOpen={actions.onOpenSession}
            />
          ) : null}
        </div>
      )}
    </article>
  );
}

/** The Usage view's content, from what it is given. */
export function UsageViewBody({
  data,
  actions,
}: {
  data: UsageViewData;
  actions: UsageViewActions;
}) {
  const accounts = data.profiles.filter(hasUsage);
  const chain = data.chain;
  if (
    !accounts.length &&
    !chain?.accounts.length &&
    !data.switches.length &&
    !data.own?.claude &&
    !data.own?.codex
  ) {
    return (
      <div className="panel-dialog-body usage-body">
        <PanelEmptyState
          icon={Users}
          title="No accounts to track yet"
          description="Add an account to see its usage limits, reset times and sessions here."
        >
          <button type="button" onClick={actions.onOpenSettings}>
            Open profiles &amp; accounts
          </button>
        </PanelEmptyState>
      </div>
    );
  }
  const next = nextInChain(
    chain,
    data.profiles,
    data.defaultName,
    data.board,
    data.now,
  );
  const defaultProfile = accounts.find(
    (profile) => profile.name === data.defaultName,
  );
  const defaultWindow = defaultProfile
    ? tightestWindow(usageOf(data.board, defaultProfile), data.now)
    : null;
  const ordered = [
    ...(chain?.accounts ?? [])
      .map((name) => accounts.find((profile) => profile.name === name))
      .filter((profile): profile is UsageProfile => !!profile),
    ...accounts.filter((profile) => !chain?.accounts.includes(profile.name)),
  ];
  return (
    <div className="panel-dialog-body usage-body">
      <section className="usage-summary" aria-label="Account chain">
        {chain?.accounts.length ? (
          <>
            <p className="usage-chain-order">
              {chain.accounts.map((name, index) => (
                <span
                  key={name}
                  className={name === data.defaultName ? "is-default" : ""}
                >
                  {index ? " → " : ""}
                  {index + 1}. {name}
                </span>
              ))}
            </p>
            <p>
              Auto-switch {chain.auto_switch ? "on" : "off"} · lines 5h{" "}
              {chain.five_hour_line}%, week {chain.weekly_line}%
              {next ? ` · next: ${next}` : " · no account has headroom"}
            </p>
            {chain.auto_switch && data.returnAfterReset ? (
              <p className="usage-note">
                In this order: past a line or a usage limit the chain moves on,
                and it comes back to an earlier account as soon as its 5-hour
                window resets.
              </p>
            ) : null}
          </>
        ) : (
          <p>Sessions stay on the account they start on.</p>
        )}
        <p>
          Default: <strong>{data.defaultName}</strong>
          {defaultWindow
            ? ` (${Math.round(defaultWindow.utilization)}% ${defaultWindow.label})`
            : ""}
        </p>
        {OWN_AGENTS.map(({ agent, words, file }) => {
          const choices = accounts.filter(
            (profile) =>
              profile.agent === agent &&
              profile.account &&
              !profile.account.clauth,
          );
          const current = data.own?.[agent] ?? null;
          if (!choices.length && !current) return null;
          const back =
            chain?.auto_switch && data.returnAfterReset
              ? ownReturn(
                  chain,
                  data.profiles,
                  agent,
                  current,
                  data.switches,
                  data.board,
                  data.now,
                )
              : null;
          return (
            <p key={agent} className="usage-own">
              <label>
                Your own {words} ({file}) runs on{" "}
                <select
                  aria-label={`The account your own ${words} runs on`}
                  value={current ?? ""}
                  disabled={!actions.onSetOwn}
                  onChange={(event) =>
                    actions.onSetOwn?.(agent, event.target.value || null)
                  }
                >
                  <option value="">its own sign-in (not followed)</option>
                  {choices.map((profile) => (
                    <option key={profile.name} value={profile.name}>
                      {profile.name}
                    </option>
                  ))}
                </select>
              </label>
              {back ? (
                <span className="usage-own-return">
                  {" "}
                  · moved here by the chain; back on {back.to}{" "}
                  {back.at
                    ? `when its 5-hour window resets (${new Date(
                        back.at,
                      ).toLocaleTimeString(undefined, {
                        hour: "numeric",
                        minute: "2-digit",
                      })})`
                    : "at the next check"}
                </span>
              ) : null}
            </p>
          );
        })}
        <button
          type="button"
          className="usage-button"
          onClick={actions.onOpenSettings}
        >
          <Settings2 size={14} aria-hidden="true" /> Edit the chain
        </button>
      </section>
      <fieldset
        className="panel-segments usage-period"
        aria-label="Sessions of"
      >
        <span className="usage-period-label">Sessions</span>
        {(["today", "week"] as const).map((period) => (
          <label key={period}>
            <input
              type="radio"
              name="usage-period"
              checked={data.period === period}
              onChange={() => actions.onPeriod(period)}
            />
            <span>{period === "today" ? "Today" : "This week"}</span>
          </label>
        ))}
      </fieldset>
      {ordered.length ? (
        <div className="usage-cards">
          {ordered.map((profile) => {
            const at = chain?.accounts.indexOf(profile.name) ?? -1;
            return (
              <AccountCard
                key={profile.name}
                profile={profile}
                usage={usageOf(data.board, profile)}
                position={at >= 0 ? at + 1 : null}
                isDefault={profile.name === data.defaultName}
                sessions={data.sessions[profile.name] ?? []}
                sessionState={data.sessionStates?.[profile.name]}
                actions={actions}
              />
            );
          })}
        </div>
      ) : (
        <p className="usage-note">
          Add an account in Profiles &amp; accounts to see its usage.
        </p>
      )}
      <section className="usage-switches" aria-label="Recent switches">
        <h3>Recent switches</h3>
        {data.switches.length ? (
          <ul>
            {data.switches.slice(0, SWITCHES_SHOWN).map((entry) => (
              <li key={`${entry.at}-${entry.from}-${entry.to}`}>
                <span className="usage-switch-when">
                  {new Date(entry.at).toLocaleString(undefined, {
                    weekday: "short",
                    hour: "numeric",
                    minute: "2-digit",
                  })}
                </span>
                <span>
                  {SWITCH_KIND_WORDS[entry.kind] ?? entry.kind}: {entry.from} →{" "}
                  {entry.to}
                </span>
                <span className="usage-switch-why">
                  {WHY_WORDS[entry.why] ?? entry.why}
                  {entry.reading ? `, ${entry.reading}` : ""}
                  {entry.ok ? "" : ` (not moved: ${entry.error ?? "refused"})`}
                </span>
              </li>
            ))}
          </ul>
        ) : (
          <p className="usage-note">No switch yet.</p>
        )}
      </section>
    </div>
  );
}

const SESSION_CACHE_MAX = 64;

/** Module-level caches so reopening the Usage dialog renders immediately on
 * frame 1 and collapsing/re-expanding sessions avoids rescanning transcripts. */
let cachedSwitches: SwitchEntry[] | null = null;
const sessionRunsCache = new Map<string, SessionRun[]>();
const inFlightSessions = new Map<string, Promise<SessionRun[]>>();

function sessionCacheKey(profile: string, period: Period, since: number) {
  return `${profile}\0${period}\0${since}`;
}

function storeSessionRuns(key: string, runs: SessionRun[]) {
  if (sessionRunsCache.size >= SESSION_CACHE_MAX && !sessionRunsCache.has(key))
    sessionRunsCache.clear();
  sessionRunsCache.set(key, runs);
}

/** Test helper: reset UsageView's in-memory caches between isolated runs. */
export function clearUsageViewCache() {
  cachedSwitches = null;
  sessionRunsCache.clear();
  inFlightSessions.clear();
  setCachedProfiles(null);
}

type ProfilesReply = {
  profiles: UsageProfile[];
  default: string;
  chain?: AccountChain;
  own?: OwnAccounts;
  return_after_reset?: boolean;
};

/** The Usage view: shows accounts, usage meters, and the chain immediately
 * from the shared usage store + fast profile metadata (no transcript scans on
 * open), and loads per-account session breakdowns lazily on demand. */
export function UsageView({ onClose }: { onClose: () => void }) {
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const mountedRef = useRef(true);
  const board = useAccountUsage();
  const [period, setPeriod] = useState<Period>("week");
  const [snapshot, setSnapshot] = useState<CachedProfilesSnapshot | null>(() =>
    getCachedProfiles(),
  );
  const [switches, setSwitches] = useState<SwitchEntry[]>(
    () => cachedSwitches ?? [],
  );
  const [error, setError] = useState<string | null>(null);
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const [loadingKeys, setLoadingKeys] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const [errorByKey, setErrorByKey] = useState<ReadonlyMap<string, string>>(
    () => new Map(),
  );
  const [cacheVersion, setCacheVersion] = useState(0);

  // Only poll live panes across connections once at least one account's
  // sessions panel is expanded.
  const livePanes = useAllServerAgentSessions(expanded.size > 0).panes;
  const since = useMemo(() => periodStart(period), [period]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const refreshMetadata = useCallback(() => {
    const profilesCall = bridge
      .call("settings.profiles.get")
      .then((reply) => {
        const settings = reply as ProfilesReply;
        const next: CachedProfilesSnapshot = {
          profiles: settings.profiles,
          defaultName: settings.default,
          chain: settings.chain,
          own: settings.own,
          returnAfterReset: settings.return_after_reset === true,
        };
        setCachedProfiles(next);
        if (!mountedRef.current) return;
        setSnapshot(next);
        setError(null);
      })
      .catch((e: Error) => {
        if (!mountedRef.current) return;
        setError(e.message);
      });
    const switchesCall = bridge
      .call("agent_profile.account.switches", { limit: 100 })
      .then((reply) => {
        const entries = (reply as { switches: SwitchEntry[] }).switches ?? [];
        cachedSwitches = entries;
        if (!mountedRef.current) return;
        setSwitches(entries);
      })
      .catch(() => {
        // Non-fatal: accounts and chain stay visible even if switch log fails.
      });
    return Promise.all([profilesCall, switchesCall]);
  }, []);

  useEffect(() => {
    void refreshMetadata();
  }, [refreshMetadata]);

  // The sign-in calls the server the view reads its accounts from.
  const signInClient = useMemo<SignInClient>(
    () => ({
      call: (method, params) => bridge.call(method, params),
      isCurrent: () => mountedRef.current,
    }),
    [],
  );

  useEffect(() => focusDialogElement(dialogRef.current), []);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (
        shortcutMatches(event, "usage.open") ||
        (event.key === "Escape" && !event.isComposing)
      ) {
        event.preventDefault();
        event.stopImmediatePropagation();
        if (!event.repeat) onClose();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onClose]);

  const requestSessions = useCallback(
    (profile: string, targetPeriod: Period, { force = false } = {}) => {
      const targetSince = periodStart(targetPeriod);
      const key = sessionCacheKey(profile, targetPeriod, targetSince);
      if (!force && sessionRunsCache.has(key)) return;
      setLoadingKeys((prev) => {
        if (prev.has(key)) return prev;
        const next = new Set(prev);
        next.add(key);
        return next;
      });
      setErrorByKey((prev) => {
        if (!prev.has(key)) return prev;
        const next = new Map(prev);
        next.delete(key);
        return next;
      });
      let pending = !force ? inFlightSessions.get(key) : undefined;
      if (!pending) {
        pending = (
          bridge.call("agent_profile.account.sessions", {
            profile,
            since: targetSince,
          }) as Promise<{ sessions: SessionRun[] }>
        ).then((reply) => reply.sessions ?? []);
        inFlightSessions.set(key, pending);
      }
      const current = pending;
      void current
        .then((runs) => {
          storeSessionRuns(key, runs);
          if (inFlightSessions.get(key) === current)
            inFlightSessions.delete(key);
          if (!mountedRef.current) return;
          setLoadingKeys((prev) => {
            if (!prev.has(key)) return prev;
            const next = new Set(prev);
            next.delete(key);
            return next;
          });
          setCacheVersion((v) => v + 1);
        })
        .catch((e: Error) => {
          if (inFlightSessions.get(key) === current)
            inFlightSessions.delete(key);
          if (!mountedRef.current) return;
          setLoadingKeys((prev) => {
            if (!prev.has(key)) return prev;
            const next = new Set(prev);
            next.delete(key);
            return next;
          });
          setErrorByKey((prev) => {
            const next = new Map(prev);
            next.set(key, e.message);
            return next;
          });
        });
    },
    [],
  );

  const panes: LivePane[] = livePanes;
  const sessionStates = useMemo(() => {
    void cacheVersion;
    const states: Record<string, AccountSessionsState> = {};
    for (const profile of snapshot?.profiles ?? []) {
      if (!profile.account) continue;
      const key = sessionCacheKey(profile.name, period, since);
      const isExpanded = expanded.has(profile.name);
      const cached = sessionRunsCache.get(key);
      const isLoading = loadingKeys.has(key);
      const err = errorByKey.get(key);
      if (isLoading) {
        states[profile.name] = {
          expanded: isExpanded,
          status: "loading",
          sessions: cached
            ? sortSessions(cached.map((run) => nameSession(run, panes)))
            : [],
        };
      } else if (err) {
        states[profile.name] = {
          expanded: isExpanded,
          status: "error",
          sessions: [],
          error: err,
        };
      } else if (cached) {
        states[profile.name] = {
          expanded: isExpanded,
          status: "loaded",
          sessions: sortSessions(cached.map((run) => nameSession(run, panes))),
        };
      } else {
        states[profile.name] = {
          expanded: isExpanded,
          status: "idle",
          sessions: [],
        };
      }
    }
    return states;
  }, [
    snapshot,
    period,
    since,
    expanded,
    loadingKeys,
    errorByKey,
    panes,
    cacheVersion,
  ]);

  const actions: UsageViewActions = {
    signIn: {
      client: signInClient,
      onSignedIn: () => void refreshMetadata(),
    },
    onPeriod: (nextPeriod) => {
      setPeriod(nextPeriod);
      for (const name of expanded) {
        requestSessions(name, nextPeriod);
      }
    },
    onToggleSessions: (name) => {
      const opening = !expanded.has(name);
      setExpanded((prev) => {
        const next = new Set(prev);
        if (next.has(name)) next.delete(name);
        else next.add(name);
        return next;
      });
      if (opening) requestSessions(name, period);
    },
    onRefreshSessions: (name) => {
      setExpanded((prev) => {
        if (prev.has(name)) return prev;
        const next = new Set(prev);
        next.add(name);
        return next;
      });
      requestSessions(name, period, { force: true });
    },
    onMakeDefault: (name) => {
      void bridge
        .call("settings.profiles.get")
        .then((current) => {
          const state = current as {
            profiles: (UsageProfile & { builtin?: boolean })[];
            default: string;
            return_after_reset: boolean;
            chain?: AccountChain;
          };
          return bridge.call("settings.profiles.update", {
            list: state.profiles.filter((profile) => !profile.builtin),
            default: name,
            return_after_reset: state.return_after_reset,
            ...(state.chain ? { chain: state.chain } : {}),
          });
        })
        .then((updated) => {
          const reply = updated as Partial<ProfilesReply> | null;
          if (Array.isArray(reply?.profiles)) {
            const next: CachedProfilesSnapshot = {
              profiles: reply.profiles,
              defaultName: reply.default ?? name,
              chain: reply.chain,
              own: reply.own,
              returnAfterReset: reply.return_after_reset === true,
            };
            setCachedProfiles(next);
            if (mountedRef.current) {
              setSnapshot(next);
              setError(null);
            }
          } else {
            return refreshMetadata();
          }
          return undefined;
        })
        .catch((e: Error) => {
          if (mountedRef.current) setError(e.message);
        });
    },
    onSetOwn: (agent, profile) => {
      void bridge
        .call("agent_profile.account.own", { agent, profile })
        .then(() => refreshMetadata())
        .catch((e: Error) => {
          if (mountedRef.current) setError(e.message);
        });
    },
    onOpenSession: (session) => {
      if (!session.live) return;
      onClose();
      void openServerSession(
        {
          connectionId: session.live.connectionId,
          runtimeGeneration: session.live.runtimeGeneration,
          serverLabel: session.live.serverLabel,
        },
        session.live.workspace_id,
        session.live.pane_id,
      );
    },
    onOpenSettings: () => {
      onClose();
      openConfiguration("Profiles & accounts");
    },
  };

  return (
    <div
      className="modal-backdrop usage-view-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        ref={dialogRef}
        className="modal panel-dialog usage-view"
        tabIndex={-1}
        role="dialog"
        aria-modal="true"
        aria-label="Usage"
      >
        <div className="modal-head">
          <PanelHeading
            icon={Gauge}
            title="Usage"
            subtitle="Account limits, reset times and session usage"
          />
          <CloseButton onClick={onClose} />
        </div>
        {error ? (
          <p role="alert" className="usage-note">
            {error}
          </p>
        ) : null}
        {snapshot ? (
          <UsageViewBody
            data={{
              profiles: snapshot.profiles,
              defaultName: snapshot.defaultName,
              chain: snapshot.chain,
              own: snapshot.own,
              returnAfterReset: snapshot.returnAfterReset,
              board,
              sessions: {},
              sessionStates,
              switches,
              period,
            }}
            actions={actions}
          />
        ) : error ? null : (
          <p className="usage-note">Loading...</p>
        )}
      </div>
    </div>
  );
}

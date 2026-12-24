import { ModelStepChip, stepFamilyLabel } from "./ModelStepChip";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  Gauge,
  LogIn,
  LogOut,
  Pencil,
  Plus,
  RefreshCw,
  Trash2,
} from "lucide-react";
import {
  type AccountChain,
  BUILTIN_PROFILE_NAME,
  chainModelStep,
  DEFAULT_PROXY_HOLD_MINUTES,
  MAX_PROXY_HOLD_MINUTES,
  MODEL_SLOTS,
  type ProfileAccountView,
  type ProxySettings,
  tracksUsage,
} from "../../../shared/agentProfiles";
import {
  useConnectionClient,
  useConnectionReady,
} from "../useConnectionClient";
import { type AccountUsage, useAccountUsage } from "../accountUsage";
import {
  OWN_AGY_KEY,
  isOwnAgy,
  isSignedOut,
  readingWords,
  sourceWords,
} from "../usageView";
import { AUTH_WORDS, AccountLogin } from "./AccountSignIn";
import { ThemedSelect } from "./ThemedSelect";
import "./AgentProfilesSettings.css";

/** A profile as settings.profiles.get shows it: secret files by path. */
export type ProfileEnvRow = {
  name: string;
  value?: string;
  file?: string;
  problem?: string;
};
export type ProfileRow = {
  name: string;
  agent: string;
  command?: string;
  builtin: boolean;
  env: ProfileEnvRow[];
  unset: string[];
  label?: string;
  /** An account profile's sign-in: its id, directory and state. */
  account?: ProfileAccountView;
  /** maki's `provider/model`. */
  model?: string;
};
type ProfilesState = {
  profiles: ProfileRow[];
  /** The default account ("Claude": the user's own sign-in). */
  default: string;
  /** The default launch profile ("Claude": as installed). */
  launch: string;
  return_after_reset: boolean;
  chain?: AccountChain;
  /** Roamgate's Claude proxy (absent: on, a 15-minute hold). */
  proxy?: ProxySettings;
};
type Models = {
  models: string[];
  source: "server" | "aliases" | "maki";
  missing: { slot: string; model: string }[];
  error?: string;
};

const SLOT_NAMES = new Set<string>(MODEL_SLOTS.map((slot) => slot.env));
const SECRET_NAME = /TOKEN|KEY|SECRET|PASSWORD/i;

/** What settings.profiles.update takes: the user's own profiles. */
export function profilesUpdate(state: ProfilesState) {
  return {
    list: state.profiles
      .filter((each) => !each.builtin)
      .map(({ name, agent, command, env, unset, account, model }) => ({
        name,
        agent,
        ...(command ? { command } : {}),
        ...(model ? { model } : {}),
        env: env.map(({ name: key, value, file }) =>
          file !== undefined ? { name: key, file } : { name: key, value },
        ),
        unset,
        // The account's id only: its directory and state are the server's.
        ...(account ? { account: { id: account.id } } : {}),
      })),
    default: state.default,
    launch: state.launch,
    return_after_reset: state.return_after_reset,
    ...(state.chain ? { chain: state.chain } : {}),
    ...(state.proxy ? { proxy: state.proxy } : {}),
  };
}

/** The proxy settings, with their defaults when none are saved. */
export function proxyOf(state: ProfilesState): ProxySettings {
  return (
    state.proxy ?? {
      enabled: true,
      hold_when_full_minutes: DEFAULT_PROXY_HOLD_MINUTES,
    }
  );
}

function parseState(value: unknown): ProfilesState {
  const raw = (value ?? {}) as Partial<ProfilesState>;
  if (!Array.isArray(raw.profiles) || typeof raw.default !== "string")
    throw new Error("Invalid profiles");
  return {
    profiles: raw.profiles,
    default: raw.default,
    launch: typeof raw.launch === "string" ? raw.launch : BUILTIN_PROFILE_NAME,
    return_after_reset: raw.return_after_reset === true,
    ...(raw.chain ? { chain: raw.chain } : {}),
    ...(raw.proxy ? { proxy: raw.proxy } : {}),
  };
}

/** What agent_profile.import.take_over answers. */
export type TakenOver = {
  profile: string;
  auth: string;
  needs_sign_in?: boolean;
  own?: boolean;
  warning?: string;
};
export type TakeOverRefusal = { profile: string; reason: string };

/** What the user is told after a take-over, when there is something to do
 * or to know; null when every sign-in was taken and works. */
export function takenOverWords(
  taken: TakenOver[],
  refused: TakeOverRefusal[],
): string | null {
  const lines: string[] = [];
  for (const each of taken) {
    if (each.needs_sign_in)
      lines.push(
        `${each.profile}: taken over, but its sign-in is dead: sign it in again.`,
      );
    if (each.own)
      lines.push(`${each.profile}: your own sign-in follows it now.`);
    if (each.warning) lines.push(`${each.profile}: ${each.warning}`);
  }
  for (const each of refused) lines.push(`${each.profile}: ${each.reason}`);
  return lines.length ? lines.join(" ") : null;
}

function blankProfile(): ProfileRow {
  return { name: "", agent: "claude", builtin: false, env: [], unset: [] };
}

/** Preferences > Profiles & accounts. */
export function AgentProfilesSettings() {
  const client = useConnectionClient();
  const ready = useConnectionReady(client);
  const [state, setState] = useState<ProfilesState | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [editing, setEditing] = useState<{
    index: number | null;
    newAccount?: boolean;
    draft: ProfileRow;
  } | null>(null);
  const [signingIn, setSigningIn] = useState<string | null>(null);
  const usage = useAccountUsage();

  const load = useCallback(async () => {
    try {
      const result = parseState(await client.call("settings.profiles.get"));
      if (!client.isCurrent()) return;
      setState(result);
      setError(null);
    } catch (e) {
      if (client.isCurrent()) setError((e as Error).message);
    }
  }, [client]);

  useEffect(() => {
    if (ready) void load();
  }, [load, ready]);

  const save = async (next: ProfilesState) => {
    setSaving(true);
    setError(null);
    try {
      const result = parseState(
        await client.call("settings.profiles.update", profilesUpdate(next)),
      );
      if (client.isCurrent()) setState(result);
      return true;
    } catch (e) {
      if (client.isCurrent()) setError((e as Error).message);
      return false;
    } finally {
      setSaving(false);
    }
  };

  if (!state)
    return (
      <div className="config-preference-row">
        <span className="config-item-icon">
          <Gauge size={15} />
        </span>
        <div className="config-item-copy">
          <strong>Agent profiles</strong>
          <span role="status">{error ? "Unavailable" : "Loading..."}</span>
        </div>
      </div>
    );

  return (
    <section className="agent-profiles" aria-label="Agent profiles">
      <ClauthImport onImported={() => void load()} />
      {state.profiles.some((each) => each.account?.clauth) ? (
        <div className="config-preference-row agent-profiles-take-over">
          <div className="config-item-copy">
            <strong>clauth still manages some sign-ins</strong>
            <span>
              Take them over: Roamgate disables each profile in clauth, copies
              its newest sign-in into the account and refreshes it itself from
              then on. Your own sign-in follows the account clauth ran it on.
              clauth refuses to let go of its active account while it runs: stop
              clauth, then take that one over.
            </span>
          </div>
          <button
            type="button"
            className="ghost"
            disabled={saving}
            onClick={async () => {
              if (
                !window.confirm(
                  "Take every sign-in clauth manages over? clauth stops refreshing each one Roamgate takes.",
                )
              )
                return;
              try {
                const done = (await client.call(
                  "agent_profile.import.take_over_all",
                )) as { taken: TakenOver[]; refused: TakeOverRefusal[] };
                await load();
                const said = takenOverWords(done.taken, done.refused);
                if (said && client.isCurrent()) setError(said);
              } catch (e) {
                if (client.isCurrent()) setError((e as Error).message);
              }
            }}
          >
            Take all over
          </button>
        </div>
      ) : null}
      {[
        {
          key: "launch",
          title: "Launch profiles",
          words: "The command and environment used to start the agent.",
          rows: state.profiles
            .map((profile, index) => ({ profile, index }))
            .filter(({ profile }) => !tracksUsage(profile)),
        },
        {
          key: "accounts",
          title: "Accounts",
          words: "Choose the sign-in to use for new sessions.",
          rows: state.profiles
            .map((profile, index) => ({ profile, index }))
            .filter(({ profile }) => tracksUsage(profile)),
        },
      ].map((group) => (
        <div key={group.key} className="agent-profiles-group">
          <div className="agent-profiles-group-header">
            <h2 className="agent-profiles-group-title">
              {group.title} <small>{group.words}</small>
            </h2>
            <button
              type="button"
              disabled={saving || !!editing}
              onClick={() =>
                setEditing({
                  index: null,
                  draft: blankProfile(),
                  newAccount: group.key === "accounts",
                })
              }
            >
              <Plus size={14} aria-hidden="true" />
              {group.key === "accounts" ? "Add account" : "Add profile"}
            </button>
          </div>
          <ul className="agent-profiles-list" aria-label={group.title}>
            {group.key === "accounts" ? (
              <li key="own-sign-in">
                <label className="agent-profiles-default">
                  <input
                    type="radio"
                    name="default-account"
                    checked={
                      !state.profiles.some(
                        (each) =>
                          tracksUsage(each) && each.name === state.default,
                      )
                    }
                    disabled={saving}
                    onChange={() =>
                      void save({ ...state, default: BUILTIN_PROFILE_NAME })
                    }
                  />
                  <span>
                    <strong>Your own sign-in</strong>
                    <small>Follows the account chain</small>
                  </span>
                </label>
              </li>
            ) : null}
            {group.rows.map(({ profile, index }) => (
              <li key={profile.name}>
                <label className="agent-profiles-default">
                  {group.key === "launch" ? (
                    <input
                      type="radio"
                      name="default-launch"
                      checked={state.launch === profile.name}
                      disabled={saving}
                      onChange={() =>
                        void save({ ...state, launch: profile.name })
                      }
                    />
                  ) : (
                    <input
                      type="radio"
                      name="default-account"
                      checked={state.default === profile.name}
                      disabled={saving}
                      onChange={() =>
                        void save({ ...state, default: profile.name })
                      }
                    />
                  )}
                  <span>
                    <strong>{profile.name}</strong>
                    {profile.label && profile.label !== profile.name ? (
                      <small>{profile.label}</small>
                    ) : null}
                    {(group.key === "launch" ? state.launch : state.default) ===
                    profile.name ? (
                      <small>Default</small>
                    ) : null}
                  </span>
                </label>
                <span className="agent-profiles-env">
                  {profile.command ? `${profile.command} ` : ""}
                  {profile.model ? `${profile.model} ` : ""}
                  {profile.env.length
                    ? profile.env.map((each) => each.name).join(", ")
                    : profile.builtin
                      ? "claude, as installed"
                      : ""}
                  {profile.env.some((each) => each.problem) ? (
                    <em role="alert">
                      {profile.env.find((each) => each.problem)?.problem}
                    </em>
                  ) : null}
                </span>
                <button
                  type="button"
                  className="ghost"
                  aria-label={`Edit ${profile.name}`}
                  disabled={saving || !!editing}
                  onClick={() =>
                    setEditing({
                      index,
                      draft: { ...profile, builtin: false },
                    })
                  }
                >
                  <Pencil size={14} aria-hidden="true" />
                </button>
                {profile.account?.clauth ? (
                  <span className="agent-profiles-account">
                    <small
                      title={`Its sign-in is clauth's profile ${profile.account.clauth}: clauth refreshes it, Roamgate only reads it`}
                    >
                      clauth manages this sign-in
                    </small>
                    <button
                      type="button"
                      className="ghost"
                      disabled={saving}
                      onClick={async () => {
                        if (
                          !window.confirm(
                            `Take ${profile.name}'s sign-in over from clauth? Roamgate disables the profile ${profile.account?.clauth} in clauth, copies its newest sign-in into the account and refreshes it itself from then on.`,
                          )
                        )
                          return;
                        try {
                          const taken = (await client.call(
                            "agent_profile.import.take_over",
                            { profile: profile.name },
                          )) as TakenOver;
                          await load();
                          const said = takenOverWords([taken], []);
                          if (said && client.isCurrent()) setError(said);
                        } catch (e) {
                          if (client.isCurrent())
                            setError((e as Error).message);
                        }
                      }}
                    >
                      Take over from clauth
                    </button>
                  </span>
                ) : profile.account ? (
                  <span className="agent-profiles-account">
                    {isSignedOut(profile.account.auth, undefined) ? (
                      <button
                        type="button"
                        className="agent-profiles-auth-action"
                        data-auth={profile.account.auth}
                        title={`Sign ${profile.name} in`}
                        disabled={saving}
                        onClick={() => setSigningIn(profile.name)}
                      >
                        {AUTH_WORDS[profile.account.auth ?? "unknown"]}
                      </button>
                    ) : (
                      <small data-auth={profile.account.auth ?? "unknown"}>
                        {AUTH_WORDS[profile.account.auth ?? "unknown"]}
                      </small>
                    )}
                    <button
                      type="button"
                      className="ghost"
                      aria-label={`Sign ${profile.name} in`}
                      title={
                        profile.account.auth === "signed_in"
                          ? "Sign in again"
                          : "Sign in"
                      }
                      disabled={saving}
                      onClick={() => setSigningIn(profile.name)}
                    >
                      <LogIn size={14} aria-hidden="true" />
                    </button>
                    {profile.account.auth === "signed_in" &&
                    profile.agent !== "agy" ? (
                      <button
                        type="button"
                        className="ghost"
                        aria-label={`Sign ${profile.name} out`}
                        title="Sign out"
                        disabled={saving || signingIn === profile.name}
                        onClick={async () => {
                          try {
                            await client.call("agent_profile.account.logout", {
                              profile: profile.name,
                            });
                            await load();
                          } catch (e) {
                            if (client.isCurrent())
                              setError((e as Error).message);
                          }
                        }}
                      >
                        <LogOut size={14} aria-hidden="true" />
                      </button>
                    ) : null}
                  </span>
                ) : null}
                {profile.builtin ? null : (
                  <button
                    type="button"
                    className="ghost"
                    aria-label={`Remove ${profile.name}`}
                    disabled={saving || !!editing}
                    onClick={() =>
                      void save({
                        ...state,
                        profiles: state.profiles.filter(
                          (_, at) => at !== index,
                        ),
                        default:
                          state.default === profile.name
                            ? "Claude"
                            : state.default,
                        launch:
                          state.launch === profile.name
                            ? "Claude"
                            : state.launch,
                      })
                    }
                  >
                    <Trash2 size={14} aria-hidden="true" />
                  </button>
                )}
                {profile.account ? (
                  <AccountUsageRow
                    profile={profile.name}
                    usage={usage.get(`${profile.agent}/${profile.account.id}`)}
                  />
                ) : isOwnAgy(profile) ? (
                  <AccountUsageRow
                    profile={profile.name}
                    usage={usage.get(OWN_AGY_KEY)}
                    sessions={false}
                  />
                ) : null}
                {signingIn === profile.name ? (
                  <AccountLogin
                    key={profile.name}
                    client={client}
                    target={{
                      profile: profile.name,
                      usageKey: profile.account
                        ? `${profile.agent}/${profile.account.id}`
                        : undefined,
                    }}
                    onDone={() => {
                      setSigningIn(null);
                      void load();
                    }}
                  />
                ) : null}
              </li>
            ))}
          </ul>
        </div>
      ))}
      {state.profiles.some((profile) => profile.account) ? (
        <ChainEditor
          state={state}
          saving={saving}
          onSave={(chain) => void save({ ...state, chain })}
        />
      ) : null}
      <ProxyEditor
        proxy={proxyOf(state)}
        saving={saving}
        onSave={(proxy) => void save({ ...state, proxy })}
      />
      <label className="agent-profiles-return">
        <input
          type="checkbox"
          checked={state.return_after_reset}
          disabled={saving}
          onChange={(event) =>
            void save({ ...state, return_after_reset: event.target.checked })
          }
        />
        <span>
          <strong>Go back once a limit resets</strong>
          <small>
            Return to the default profile or an earlier account in the chain
            when its five-hour limit resets.
          </small>
        </span>
      </label>
      {editing ? (
        <ProfileEditor
          draft={editing.draft}
          newAccount={editing.newAccount}
          saving={saving}
          onCancel={() => setEditing(null)}
          onSave={async (draft) => {
            const profiles = [...state.profiles];
            if (editing.index === null) profiles.push(draft);
            else profiles[editing.index] = draft;
            const was =
              editing.index !== null
                ? state.profiles[editing.index]!.name
                : null;
            const renamed = was === state.default ? draft.name : state.default;
            const launch = was === state.launch ? draft.name : state.launch;
            if (await save({ ...state, profiles, default: renamed, launch }))
              setEditing(null);
          }}
        />
      ) : null}
      {error ? (
        <div className="configuration-error" role="alert">
          <span>{error}</span>
        </div>
      ) : null}
    </section>
  );
}

const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/** What agent_profile.import.scan answers. */
export type ImportScan = {
  found: boolean;
  daemon_running?: boolean;
  accounts: {
    name: string;
    agent: string;
    signed_in: boolean;
    importable: boolean;
    imported: boolean;
    in_chain: boolean;
  }[];
  agy_default: { found: boolean; imported: boolean };
};

/** The accounts an import offers: importable, not there yet. */
export function importOffer(scan: ImportScan | null) {
  const accounts = (scan?.accounts ?? []).filter(
    (each) => each.importable && !each.imported,
  );
  const agy = !!scan?.agy_default.found && !scan.agy_default.imported;
  return { accounts, agy };
}

/** "clauth accounts found: import?": a checklist of clauth's profiles
 * (and the user's own agy), imported with their chain. */
function ClauthImport({ onImported }: { onImported: () => void }) {
  const client = useConnectionClient();
  const ready = useConnectionReady(client);
  const [scan, setScan] = useState<ImportScan | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [agy, setAgy] = useState(true);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const [dismissed, setDismissed] = useState(false);

  useEffect(() => {
    if (!ready) return;
    let live = true;
    client
      .call("agent_profile.import.scan")
      .then((result) => {
        if (!live || !client.isCurrent()) return;
        const found = result as ImportScan;
        setScan(found);
        setChosen(
          new Set(importOffer(found).accounts.map((each) => each.name)),
        );
      })
      .catch(() => {
        // An older server: nothing to offer.
      });
    return () => {
      live = false;
    };
  }, [client, ready]);

  const offer = importOffer(scan);
  if (dismissed || (!offer.accounts.length && !offer.agy && !note)) return null;
  const toggle = (name: string) =>
    setChosen((current) => {
      const next = new Set(current);
      if (next.has(name)) next.delete(name);
      else next.add(name);
      return next;
    });
  const apply = async () => {
    setBusy(true);
    try {
      const result = (await client.call("agent_profile.import.apply", {
        accounts: [...chosen],
        agy_default: offer.agy && agy,
      })) as {
        imported: string[];
        skipped: { name: string; reason: string }[];
        not_ready?: { name: string; reason: string }[];
      };
      if (!client.isCurrent()) return;
      setNote(
        [
          result.imported.length
            ? `Imported ${result.imported.join(", ")}.`
            : "Nothing imported.",
          ...result.skipped.map((each) => `${each.name}: ${each.reason}.`),
          ...(result.not_ready ?? []).map(
            (each) => `${each.name}: ${each.reason}.`,
          ),
          result.imported.length
            ? "Sessions keep their own configuration: choose an account for a session from its menu, or make it the default for the sessions you start from Roamgate."
            : "",
        ]
          .filter(Boolean)
          .join(" "),
      );
      setScan(null);
      onImported();
    } catch (e) {
      if (client.isCurrent()) setNote((e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  if (note)
    return (
      <div className="agent-profiles-import" role="status">
        <span>{note}</span>
        <button
          type="button"
          className="ghost"
          onClick={() => setDismissed(true)}
        >
          Close
        </button>
      </div>
    );
  return (
    <form
      className="agent-profiles-import"
      aria-label="Import clauth accounts"
      onSubmit={(event) => {
        event.preventDefault();
        void apply();
      }}
    >
      <strong>
        {offer.accounts.length
          ? "clauth accounts found: import them?"
          : "Your own agy found: add it?"}
      </strong>
      {offer.accounts.length ? (
        <span>
          Each becomes an account profile of the same name, in clauth's chain
          order. {scan?.daemon_running ? "clauth runs: its" : "Their"} sign-ins
          stay clauth's (Roamgate only reads them) until you take each over.
        </span>
      ) : null}
      {offer.accounts.map((each) => (
        <label key={each.name}>
          <input
            type="checkbox"
            checked={chosen.has(each.name)}
            onChange={() => toggle(each.name)}
          />
          {each.name}{" "}
          <small>
            {each.agent === "codex" ? "Codex" : "Claude"}
            {each.signed_in ? "" : ", not signed in"}
            {each.in_chain ? ", in its chain" : ""}
          </small>
        </label>
      ))}
      {offer.agy ? (
        <label>
          <input
            type="checkbox"
            checked={agy}
            onChange={(event) => setAgy(event.target.checked)}
          />
          Your own agy <small>(as it runs now, its sign-in untouched)</small>
        </label>
      ) : null}
      <div className="agent-profiles-editor-actions">
        <button
          type="button"
          className="ghost"
          onClick={() => setDismissed(true)}
        >
          Not now
        </button>
        <button
          type="submit"
          disabled={busy || (!chosen.size && !(offer.agy && agy))}
        >
          Import
        </button>
      </div>
    </form>
  );
}

function blankChain(): AccountChain {
  return {
    accounts: [],
    auto_switch: false,
    five_hour_line: 95,
    weekly_line: 98,
    walk: "chain",
  };
}

/** The model steps the chain editor offers (shared/agentProfiles.ts
 * chainModelStep): Codex's GPT families, newest first. */
const MODEL_STEPS = ["astra", "sol", "terra", "luna"].map((family) => ({
  name: `model:${family}`,
  label: `${stepFamilyLabel(family)} via Codex: the newest gpt-*-${family}, same session`,
  title: `A Claude conversation whose endpoint (a proxy) lists Codex's ${family} models goes on with the newest one: Claude Code stays, its model switched, no restart, the same session. Skipped for other sessions and when Codex's own limit is spent.`,
}));

/** What a model step of the chain does, for its row; null: an account. */
function stepTitle(name: string): string | null {
  if (chainModelStep(name) === null) return null;
  return (
    MODEL_STEPS.find((step) => step.name === name)?.title ??
    `A Claude conversation whose endpoint lists the newest ${name.slice("model:".length)} model goes on with it, without a restart`
  );
}

/** A chain step's row label: an account's name, or a model step's chip
 * (a model, not an account). */
function ChainStepName({ name }: { name: string }) {
  if (chainModelStep(name) === null) return <span title={name}>{name}</span>;
  return (
    <span title={stepTitle(name) ?? name}>
      <ModelStepChip
        label={stepFamilyLabel(name.slice("model:".length))}
        provider="codex"
      />
    </span>
  );
}

/** The account chain: its accounts in order, its lines, the preferred
 * account and its days, the last resort, the walk order, auto-switch. */
function ChainEditor({
  state,
  saving,
  onSave,
}: {
  state: ProfilesState;
  saving: boolean;
  onSave: (chain: AccountChain) => void;
}) {
  const chain = state.chain ?? blankChain();
  // Any profile whose usage Roamgate reads, whatever its agent: an
  // account, or your own agy.
  const accounts = state.profiles.filter((profile) => tracksUsage(profile));
  const outside = accounts.filter(
    (profile) => !chain.accounts.includes(profile.name),
  );
  // The model steps offered: a session through an endpoint that lists
  // the family's models goes on with its newest, without a restart.
  const steps = MODEL_STEPS.filter(
    (step) => !chain.accounts.includes(step.name),
  );
  const accountsOnly = chain.accounts.filter(
    (name) => chainModelStep(name) === null,
  );
  const set = (change: Partial<AccountChain>) =>
    onSave({ ...chain, ...change });
  const move = (index: number, by: number) => {
    const next = [...chain.accounts];
    const [item] = next.splice(index, 1);
    next.splice(index + by, 0, item!);
    set({ accounts: next });
  };
  /** An account's own line; empty: the chain's. */
  const ownLine = (name: string, key: "five_hour" | "weekly", raw: string) => {
    const lines = { ...(chain.lines ?? {}) };
    const own = { ...(lines[name] ?? {}) };
    const value = Number(raw);
    if (raw.trim() && value >= 1 && value <= 100) own[key] = value;
    else delete own[key];
    if (Object.keys(own).length) lines[name] = own;
    else delete lines[name];
    const next: AccountChain = { ...chain, lines };
    if (!Object.keys(lines).length) next.lines = undefined;
    onSave(next);
  };
  const choice = (key: "preferred" | "last_resort", value: string) => {
    const next = { ...chain };
    if (value) next[key] = value;
    else delete next[key];
    onSave(next);
  };
  return (
    <fieldset className="agent-profiles-chain" disabled={saving}>
      <legend>Account chain</legend>
      <label className="agent-profiles-return">
        <input
          type="checkbox"
          checked={chain.auto_switch}
          onChange={(event) => set({ auto_switch: event.target.checked })}
        />
        Switch on its own: the default account moves to the next one past a
        line, with the sessions on it; a session stopped by a usage limit goes
        on with the next account
      </label>
      <p className="agent-profiles-hint">
        Tried in this order, first to last: put the account to keep for last at
        the bottom. With "Go back once a limit resets" on, the chain returns to
        an earlier account as soon as its 5-hour window resets.
      </p>
      {chain.accounts.length ? (
        <div className="agent-profiles-chain-head" aria-hidden="true">
          <span />
          <span title="Its own 5-hour line (empty: the chain's)">5h</span>
          <span title="Its own weekly line (empty: the chain's)">week</span>
        </div>
      ) : null}
      <ol>
        {chain.accounts.map((name, index) => (
          <li key={name}>
            <ChainStepName name={name} />
            <input
              type="number"
              min={1}
              max={100}
              className="agent-profiles-chain-line"
              aria-label={`${name}: 5-hour line %`}
              title="Its own 5-hour line (empty: the chain's)"
              placeholder={String(chain.five_hour_line)}
              defaultValue={chain.lines?.[name]?.five_hour ?? ""}
              onBlur={(event) => ownLine(name, "five_hour", event.target.value)}
            />
            <input
              type="number"
              min={1}
              max={100}
              className="agent-profiles-chain-line"
              aria-label={`${name}: weekly line %`}
              title="Its own weekly line (empty: the chain's)"
              placeholder={String(chain.weekly_line)}
              defaultValue={chain.lines?.[name]?.weekly ?? ""}
              onBlur={(event) => ownLine(name, "weekly", event.target.value)}
            />
            <button
              type="button"
              className="ghost"
              aria-label={`Move ${name} up`}
              disabled={index === 0}
              onClick={() => move(index, -1)}
            >
              <ArrowUp size={14} aria-hidden="true" />
            </button>
            <button
              type="button"
              className="ghost"
              aria-label={`Move ${name} down`}
              disabled={index === chain.accounts.length - 1}
              onClick={() => move(index, 1)}
            >
              <ArrowDown size={14} aria-hidden="true" />
            </button>
            <button
              type="button"
              className="ghost"
              aria-label={`Take ${name} out of the chain`}
              onClick={() =>
                set({
                  accounts: chain.accounts.filter((each) => each !== name),
                })
              }
            >
              <Trash2 size={14} aria-hidden="true" />
            </button>
          </li>
        ))}
      </ol>
      {outside.length || steps.length ? (
        <label>
          Add
          <select
            value=""
            onChange={(event) =>
              event.target.value &&
              set({ accounts: [...chain.accounts, event.target.value] })
            }
          >
            <option value="">an account...</option>
            {outside.map((profile) => (
              <option key={profile.name} value={profile.name}>
                {profile.name}
              </option>
            ))}
            {steps.map((step) => (
              <option key={step.name} value={step.name}>
                {step.label}
              </option>
            ))}
          </select>
        </label>
      ) : null}
      <div className="agent-profiles-chain-row">
        <label>
          5-hour line %
          <input
            type="number"
            min={1}
            max={100}
            defaultValue={chain.five_hour_line}
            onBlur={(event) =>
              set({ five_hour_line: Number(event.target.value) || 95 })
            }
          />
        </label>
        <label>
          Weekly line %
          <input
            type="number"
            min={1}
            max={100}
            defaultValue={chain.weekly_line}
            onBlur={(event) =>
              set({ weekly_line: Number(event.target.value) || 98 })
            }
          />
        </label>
        <label>
          Order
          <select
            value={chain.walk}
            onChange={(event) =>
              set({ walk: event.target.value as AccountChain["walk"] })
            }
          >
            <option value="chain">The chain's</option>
            <option value="soonest_reset">Soonest weekly reset</option>
            <option value="most_headroom">Most headroom</option>
          </select>
        </label>
      </div>
      <div className="agent-profiles-chain-row">
        <label>
          Preferred
          <select
            value={chain.preferred ?? ""}
            onChange={(event) => choice("preferred", event.target.value)}
          >
            <option value="">None</option>
            {accountsOnly.map((name) => (
              <option key={name}>{name}</option>
            ))}
          </select>
        </label>
        <span className="agent-profiles-chain-days">
          {DAYS.map((day, index) => (
            <label key={day}>
              <input
                type="checkbox"
                checked={(chain.preferred_days ?? []).includes(index)}
                onChange={(event) => {
                  const days = new Set(chain.preferred_days ?? []);
                  if (event.target.checked) days.add(index);
                  else days.delete(index);
                  set({ preferred_days: [...days].sort((a, b) => a - b) });
                }}
              />
              {day}
            </label>
          ))}
        </span>
        <label>
          Last resort
          <select
            value={chain.last_resort ?? ""}
            onChange={(event) => choice("last_resort", event.target.value)}
          >
            <option value="">None</option>
            {accountsOnly.map((name) => (
              <option key={name}>{name}</option>
            ))}
          </select>
        </label>
      </div>
    </fieldset>
  );
}

function resetWords(at: string | undefined) {
  if (!at) return "";
  const when = new Date(at);
  if (Number.isNaN(when.getTime())) return "";
  const sameDay = when.toDateString() === new Date().toDateString();
  return `resets ${when.toLocaleString(undefined, sameDay ? { hour: "numeric", minute: "2-digit" } : { weekday: "short", hour: "numeric", minute: "2-digit" })}`;
}

type SessionRun = {
  session_id: string;
  profile: string;
  started_at: number;
  ended_at: number | null;
  tokens: { input_tokens?: number; output_tokens?: number } | null;
};

/** An account's usage bars (5h, 7d, per-model weeks) and the sessions
 * that spent it this week. */
function AccountUsageRow({
  profile,
  usage,
  sessions = true,
}: {
  profile: string;
  usage: AccountUsage | undefined;
  /** Offer the sessions it ran (an account's; not the own agy's). */
  sessions?: boolean;
}) {
  const client = useConnectionClient();
  const [runs, setRuns] = useState<SessionRun[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const status = [readingWords(usage), sourceWords(usage)]
    .filter(Boolean)
    .join(", ");
  const loadRuns = async () => {
    if (runs) {
      setRuns(null);
      return;
    }
    try {
      const result = (await client.call("agent_profile.account.sessions", {
        profile,
      })) as { sessions: SessionRun[] };
      if (client.isCurrent()) setRuns(result.sessions);
    } catch (e) {
      if (client.isCurrent()) setProblem((e as Error).message);
    }
  };
  return (
    <div className="agent-profiles-usage">
      {usage?.usage?.windows.map((window) => (
        <span key={window.label} className="agent-profiles-usage-window">
          <small>{window.label}</small>
          <span
            className="agent-profiles-usage-bar"
            role="meter"
            aria-label={`${profile} ${window.label}`}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(window.utilization)}
          >
            <span
              style={{
                width: `${Math.min(100, Math.max(0, window.utilization))}%`,
              }}
              data-high={window.utilization >= 80 ? "" : undefined}
            />
          </span>
          <small>
            {Math.round(window.utilization)}% {resetWords(window.resets_at)}
          </small>
        </span>
      ))}
      {usage?.usage?.plan || usage?.usage?.email ? (
        <small>
          {[usage.usage.plan, usage.usage.email].filter(Boolean).join(", ")}
        </small>
      ) : null}
      {status ? <small>{status}</small> : null}
      {sessions ? (
        <button type="button" className="ghost" onClick={() => void loadRuns()}>
          {runs ? "Hide sessions" : "Sessions this week"}
        </button>
      ) : null}
      {runs ? (
        runs.length ? (
          <ul className="agent-profiles-usage-sessions">
            {runs.map((run) => (
              <li key={`${run.session_id}-${run.started_at}`}>
                <code>{run.session_id.slice(0, 8)}</code>{" "}
                <small>
                  {new Date(run.started_at).toLocaleString()}
                  {run.tokens
                    ? `, ${run.tokens.input_tokens ?? 0} in, ${run.tokens.output_tokens ?? 0} out`
                    : ""}
                </small>
              </li>
            ))}
          </ul>
        ) : (
          <small>No session ran on it this week.</small>
        )
      ) : null}
      {problem ? <em role="alert">{problem}</em> : null}
    </div>
  );
}

function ProfileEditor({
  draft: initial,
  newAccount = false,
  saving,
  onCancel,
  onSave,
}: {
  draft: ProfileRow;
  newAccount?: boolean;
  saving: boolean;
  onCancel: () => void;
  onSave: (draft: ProfileRow) => void;
}) {
  const client = useConnectionClient();
  const [draft, setDraft] = useState(initial);
  const [unsetText, setUnsetText] = useState(initial.unset.join(", "));
  const [models, setModels] = useState<Models | null>(null);
  const [modelsBusy, setModelsBusy] = useState(false);
  const saved = initial.name;
  const title = saved
    ? "Edit " + saved
    : newAccount
      ? "New account"
      : "New profile";
  const nameRef = useRef<HTMLInputElement>(null);
  useEffect(() => {
    nameRef.current?.focus({ preventScroll: true });
    nameRef.current?.form?.scrollIntoView({ block: "start" });
  }, []);

  const loadModels = useCallback(
    async (refresh: boolean) => {
      if (!saved) return;
      setModelsBusy(true);
      try {
        const result = (await client.call("settings.profiles.models", {
          name: saved,
          refresh,
        })) as Models;
        if (client.isCurrent()) setModels(result);
      } catch (e) {
        if (client.isCurrent())
          setModels({
            models: [],
            source: "server",
            missing: [],
            error: (e as Error).message,
          });
      } finally {
        setModelsBusy(false);
      }
    },
    [client, saved],
  );
  useEffect(() => {
    void loadModels(false);
  }, [loadModels]);

  const envValue = (name: string) =>
    draft.env.find((each) => each.name === name);
  const setEnv = (name: string, row: ProfileEnvRow | null) =>
    setDraft((current) => {
      const env = current.env.filter((each) => each.name !== name);
      return { ...current, env: row ? [...env, row] : env };
    });
  const maki = draft.agent === "maki";
  const program = maki
    ? "maki"
    : draft.agent === "codex"
      ? "codex"
      : draft.agent === "agy"
        ? "agy"
        : "claude";
  const others = draft.env.filter((each) => maki || !SLOT_NAMES.has(each.name));
  const listId = `profile-models-${saved || "new"}`;

  return (
    <form
      className="agent-profiles-editor"
      aria-label={title}
      onSubmit={(event) => {
        event.preventDefault();
        onSave({
          ...draft,
          name: draft.name.trim(),
          env: draft.env.filter((each) => each.name.trim()),
        });
      }}
    >
      <h2 className="agent-profiles-group-title">{title}</h2>
      <label>
        Name
        <input
          ref={nameRef}
          value={draft.name}
          required
          maxLength={40}
          onChange={(event) => setDraft({ ...draft, name: event.target.value })}
        />
      </label>
      <div className="agent-profiles-agent">
        Agent
        <ThemedSelect
          aria-label="Agent"
          value={draft.agent}
          options={[
            { value: "claude", label: "Claude Code" },
            { value: "codex", label: "Codex" },
            { value: "agy", label: "Antigravity" },
            // maki has no accounts: only a launch profile starts it.
            ...(newAccount ? [] : [{ value: "maki", label: "maki" }]),
          ]}
          onChange={(agent) => {
            // maki names its model and has no accounts; the others neither.
            const { model, account, ...rest } = draft;
            setDraft({
              ...rest,
              agent,
              ...(agent === "maki" ? (model ? { model } : {}) : {}),
              ...(agent !== "maki" && account ? { account } : {}),
            });
          }}
        />
      </div>
      {maki ? null : (
        <label>
          Account ID{newAccount ? "" : " (optional)"}
          <small>
            {newAccount
              ? "Use up to 40 lowercase letters, digits, hyphens or underscores. Start with a letter or digit."
              : "Enter an ID to use a separate sign-in."}
          </small>
          <input
            required={newAccount}
            value={draft.account?.id ?? ""}
            placeholder="work"
            pattern="[a-z0-9][a-z0-9_\-]{0,39}"
            maxLength={40}
            spellCheck={false}
            onChange={(event) =>
              setDraft({
                ...draft,
                account: event.target.value
                  ? { id: event.target.value }
                  : undefined,
              })
            }
          />
        </label>
      )}
      <details className="configuration-advanced" open={!!saved || maki}>
        <summary>Program, models and environment</summary>
        <label>
          Program <small>(empty: {program})</small>
          <input
            value={draft.command ?? ""}
            placeholder={program}
            spellCheck={false}
            onChange={(event) =>
              setDraft({ ...draft, command: event.target.value || undefined })
            }
          />
        </label>
        <fieldset>
          <legend>
            Models{" "}
            {saved ? (
              <button
                type="button"
                className="ghost"
                aria-label="Refresh the model list"
                title={
                  models?.source === "aliases"
                    ? "Claude's own aliases"
                    : models?.source === "maki"
                      ? "Ask maki for its models again"
                      : "Ask the profile's server for its models again"
                }
                disabled={modelsBusy}
                onClick={() => void loadModels(true)}
              >
                <RefreshCw size={12} aria-hidden="true" />
              </button>
            ) : (
              <small>(save once to list the server's models)</small>
            )}
          </legend>
          <datalist id={listId}>
            {(models?.models ?? []).map((model) => (
              <option key={model} value={model} />
            ))}
          </datalist>
          {models?.error ? <em role="alert">{models.error}</em> : null}
          {models?.missing.length ? (
            <em role="alert">
              Not offered by the server any more:{" "}
              {models.missing.map((each) => each.model).join(", ")}
            </em>
          ) : null}
          {maki ? (
            <label>
              Model{" "}
              <small>(provider/model, maki's --model; empty: its last)</small>
              <input
                list={listId}
                spellCheck={false}
                value={draft.model ?? ""}
                placeholder="anthropic/claude-sonnet-4-6"
                onChange={(event) =>
                  setDraft({
                    ...draft,
                    model: event.target.value.trim() || undefined,
                  })
                }
              />
            </label>
          ) : null}
          {(maki ? [] : MODEL_SLOTS).map((slot) => (
            <label key={slot.env}>
              {slot.label} <small>{slot.env}</small>
              <input
                list={listId}
                spellCheck={false}
                value={envValue(slot.env)?.value ?? ""}
                onChange={(event) =>
                  setEnv(
                    slot.env,
                    event.target.value
                      ? { name: slot.env, value: event.target.value }
                      : null,
                  )
                }
              />
            </label>
          ))}
        </fieldset>
        <fieldset>
          <legend>Environment</legend>
          <small>
            A secret (a token) belongs in a file only you can read (chmod 600):
            choose File and give its path; Roamgate reads it when it starts the
            agent and never shows it.
          </small>
          {others.map((row, at) => (
            <div className="agent-profiles-env-row" key={at}>
              <input
                aria-label="Variable"
                value={row.name}
                spellCheck={false}
                onChange={(event) => {
                  const name = event.target.value;
                  setDraft((current) => ({
                    ...current,
                    env: current.env.map((each) =>
                      each === row ? { ...each, name } : each,
                    ),
                  }));
                }}
              />
              <select
                aria-label={`${row.name} kind`}
                value={row.file !== undefined ? "file" : "text"}
                onChange={(event) =>
                  setEnv(
                    row.name,
                    event.target.value === "file"
                      ? { name: row.name, file: "" }
                      : { name: row.name, value: "" },
                  )
                }
              >
                <option value="text">Text</option>
                <option value="file">File</option>
              </select>
              <input
                aria-label={`${row.name} value`}
                type={
                  row.file === undefined && SECRET_NAME.test(row.name)
                    ? "password"
                    : "text"
                }
                spellCheck={false}
                placeholder={
                  row.file !== undefined
                    ? "~/.config/roamgate/secrets/token"
                    : ""
                }
                value={row.file ?? row.value ?? ""}
                onChange={(event) =>
                  setEnv(
                    row.name,
                    row.file !== undefined
                      ? { name: row.name, file: event.target.value }
                      : { name: row.name, value: event.target.value },
                  )
                }
              />
              {row.problem ? <em role="alert">{row.problem}</em> : null}
              <button
                type="button"
                className="ghost"
                aria-label={`Remove ${row.name}`}
                onClick={() => setEnv(row.name, null)}
              >
                <Trash2 size={12} aria-hidden="true" />
              </button>
            </div>
          ))}
          <button
            type="button"
            className="ghost"
            onClick={() =>
              setDraft((current) => ({
                ...current,
                env: [
                  ...current.env,
                  { name: `VAR_${current.env.length + 1}`, value: "" },
                ],
              }))
            }
          >
            <Plus size={12} aria-hidden="true" /> Variable
          </button>
          <label>
            Also remove <small>(variable names, comma separated)</small>
            <input
              spellCheck={false}
              value={unsetText}
              onChange={(event) => {
                setUnsetText(event.target.value);
                setDraft({
                  ...draft,
                  unset: event.target.value.split(/[,\s]+/).filter(Boolean),
                });
              }}
            />
          </label>
        </fieldset>
      </details>
      <div className="agent-profiles-editor-actions">
        <button type="button" onClick={onCancel}>
          Cancel
        </button>
        <button type="submit" disabled={saving || !draft.name.trim()}>
          Save
        </button>
      </div>
    </form>
  );
}

/**
 * Roamgate's Claude proxy: whether Claude panes go through it (it picks
 * the account per request from the chain), and how long a request waits
 * while every account is full.
 */
function ProxyEditor({
  proxy,
  saving,
  onSave,
}: {
  proxy: ProxySettings;
  saving: boolean;
  onSave: (proxy: ProxySettings) => void;
}) {
  const [hold, setHold] = useState(String(proxy.hold_when_full_minutes));
  useEffect(() => setHold(String(proxy.hold_when_full_minutes)), [proxy]);
  const minutes = Number(hold);
  const valid =
    hold.trim() !== "" &&
    Number.isInteger(minutes) &&
    minutes >= 0 &&
    minutes <= MAX_PROXY_HOLD_MINUTES;
  return (
    <div className="agent-profiles-proxy">
      <label className="agent-profiles-return">
        <input
          type="checkbox"
          checked={proxy.enabled}
          disabled={saving}
          onChange={(event) =>
            onSave({ ...proxy, enabled: event.target.checked })
          }
        />
        <span>
          <strong>Claude through Roamgate's proxy</strong>
          <small>
            Each request goes to the chain's account with room, and a
            conversation stays on its account while it has room. Off: Claude
            panes start on the direct path again.
          </small>
        </span>
      </label>
      <label className="agent-profiles-hold">
        <span>Wait when every account is full (minutes, 0: fail at once)</span>
        <input
          type="number"
          min={0}
          max={MAX_PROXY_HOLD_MINUTES}
          step={1}
          value={hold}
          disabled={saving || !proxy.enabled}
          aria-invalid={!valid}
          onChange={(event) => setHold(event.target.value)}
          onBlur={() => {
            if (valid && minutes !== proxy.hold_when_full_minutes)
              onSave({ ...proxy, hold_when_full_minutes: minutes });
          }}
        />
      </label>
    </div>
  );
}

import { useCallback, useEffect, useRef, useState } from "react";
import type { AssistantRemoteControl } from "../../../shared/assistant";
import { bridge } from "../api";
import { ThemedSelect } from "./ThemedSelect";

/** Ranger's section of settings.json (`settings.ranger.get`). */
export type RangerSettings = {
  account: string | null;
  remote_control: boolean;
  accounts: string[];
};

const OWN_SIGN_IN = "";

export function parseRangerSettings(value: unknown): RangerSettings {
  const reply = value as Partial<RangerSettings> | null;
  if (
    !reply ||
    (reply.account !== null && typeof reply.account !== "string") ||
    typeof reply.remote_control !== "boolean" ||
    !Array.isArray(reply.accounts) ||
    reply.accounts.some((name) => typeof name !== "string")
  )
    throw new Error("Invalid Ranger settings");
  return {
    account: reply.account,
    remote_control: reply.remote_control,
    accounts: reply.accounts,
  };
}

/** The account options: your own sign-in, then each Claude account. */
export function rangerAccountOptions(settings: RangerSettings) {
  const names = [...settings.accounts];
  if (settings.account && !names.includes(settings.account))
    names.push(settings.account);
  return [
    {
      value: OWN_SIGN_IN,
      label: "Your own sign-in",
      detail: "The account chain moves it",
    },
    ...names.map((name) => ({
      value: name,
      label: name,
      detail: "Never moved by the account chain",
    })),
  ];
}

/** What the Claude app switch says of Ranger's session now. */
export function remoteControlStatus(
  enabled: boolean,
  remote: AssistantRemoteControl | undefined,
): string {
  if (!enabled) return "Off: Ranger answers in Roamgate only";
  const on = remote?.account ? ` on ${remote.account}` : "";
  switch (remote?.state) {
    case "connected":
      return `Connected as ${remote.name}${on}`;
    case "failed":
      return `Not connected${remote.detail ? `: ${remote.detail}` : ""}`;
    case "starting":
    case "connecting":
      return `Connecting as ${remote.name}${on}...`;
    default:
      return "Starts with Ranger's next message or once a Claude Code model is chosen";
  }
}

/** Ranger's Claude Code account and the Claude app, in Ranger's settings. */
export function RangerClaudeSettings({
  mobile,
  remote,
}: {
  mobile: boolean;
  remote?: AssistantRemoteControl;
}) {
  const [settings, setSettings] = useState<RangerSettings | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const mounted = useRef(true);
  const sequence = useRef(0);

  const load = useCallback(async () => {
    const request = ++sequence.current;
    try {
      const value = parseRangerSettings(
        await bridge.call("settings.ranger.get", {}),
      );
      if (!mounted.current || request !== sequence.current) return;
      setSettings(value);
      setError(null);
    } catch (e) {
      if (!mounted.current || request !== sequence.current) return;
      setError((e as Error).message);
    }
  }, []);

  useEffect(() => {
    mounted.current = true;
    void load();
    return () => {
      mounted.current = false;
      sequence.current += 1;
    };
  }, [load]);

  const save = async (change: Partial<Omit<RangerSettings, "accounts">>) => {
    if (saving) return;
    setSaving(true);
    setError(null);
    const request = ++sequence.current;
    try {
      const value = parseRangerSettings(
        await bridge.call("settings.ranger.update", change),
      );
      if (!mounted.current || request !== sequence.current) return;
      setSettings(value);
    } catch (e) {
      if (!mounted.current || request !== sequence.current) return;
      setError((e as Error).message);
    } finally {
      if (mounted.current) setSaving(false);
    }
  };

  return (
    <section
      className="assistant-settings-section"
      aria-label="Claude Code account and the Claude app"
    >
      <h4>Claude Code account and the Claude app</h4>
      <div className="form-field">
        <span>Account</span>
        <ThemedSelect
          value={settings?.account ?? OWN_SIGN_IN}
          options={settings ? rangerAccountOptions(settings) : []}
          aria-label="Ranger's Claude Code account"
          placeholder={settings ? "Your own sign-in" : "Loading..."}
          searchPlaceholder="Search accounts"
          emptyText="No accounts found"
          contentClassName={`assistant-settings-select${mobile ? " is-mobile" : ""}`}
          disabled={!settings || saving}
          onChange={(value) => {
            if (!settings || value === (settings.account ?? OWN_SIGN_IN))
              return;
            void save({ account: value === OWN_SIGN_IN ? null : value });
          }}
        />
        <p className="assistant-hint">
          {settings?.account
            ? `Ranger always runs on ${settings.account}. At its usage limit Ranger says so; it never moves to another account.`
            : "Ranger runs on your own sign-in, which the account chain moves."}
        </p>
      </div>
      <div className="assistant-remote-control">
        <div className="assistant-remote-control-copy">
          <strong id="ranger-remote-control-label">
            Reachable from the Claude app
          </strong>
          <span role="status">
            {remoteControlStatus(settings?.remote_control === true, remote)}
            {settings?.remote_control &&
            remote?.state === "connected" &&
            remote.session_url ? (
              <>
                {" "}
                <a href={remote.session_url} target="_blank" rel="noreferrer">
                  Open in Claude
                </a>
              </>
            ) : null}
          </span>
        </div>
        <button
          type="button"
          role="switch"
          aria-labelledby="ranger-remote-control-label"
          aria-checked={settings?.remote_control === true}
          disabled={!settings || saving}
          className={`settings-switch${settings?.remote_control ? " is-on" : ""}`}
          onClick={() => {
            if (settings)
              void save({ remote_control: !settings.remote_control });
          }}
        >
          <span />
        </button>
      </div>
      <p className="assistant-hint">
        Ranger keeps one Claude Code session open, named Ranger in
        claude.ai/code and the Claude app: a message sent there reaches the same
        conversation, answered with Ranger&apos;s tools. It runs on the account
        above, with Claude as installed (Remote Control only reaches
        api.anthropic.com).
      </p>
      {error ? (
        <p className="assistant-hint" role="alert">
          {error}
        </p>
      ) : null}
    </section>
  );
}

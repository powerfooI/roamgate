import { useCallback, useEffect, useRef, useState } from "react";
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

/** Ranger's Claude Code account, in Ranger's settings. */
export function RangerClaudeSettings({ mobile }: { mobile: boolean }) {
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
      aria-label="Claude Code account"
    >
      <h4>Claude Code account</h4>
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
      {error ? (
        <p className="assistant-hint" role="alert">
          {error}
        </p>
      ) : null}
    </section>
  );
}

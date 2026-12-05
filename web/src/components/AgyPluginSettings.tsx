import { useCallback, useEffect, useRef, useState } from "react";
import { Info, Puzzle } from "lucide-react";
import {
  useConnectionClient,
  useConnectionReady,
} from "../useConnectionClient";
import { Popover, PopoverContent, PopoverTrigger } from "./ui/popover";
import "./ClaudeModSettings.css";

const DESCRIPTION =
  "Roamgate's AGY plugin gives Antigravity CLI sessions on this host what " +
  "the Claude Code mod gives Claude: the tools to answer review and chat " +
  "comments, keep the Work board and message other sessions (an MCP " +
  "server), Roamgate's rules for the prompts it delivers, its skill, and a " +
  "Stop hook that reminds the agent of the threads it left unanswered. " +
  "Install runs AGY's own `agy plugin install` and adds mcp(roamgate/*) to " +
  "the allowed permissions in AGY's settings.json, keeping everything else. " +
  "Sessions started after it load it.";

export type AgyPluginState = {
  available: boolean;
  reason?: string;
  agy_version?: string;
  installed: boolean;
  enabled: boolean;
  current: boolean;
  permission: boolean;
};

export function parseAgyPluginState(value: unknown): AgyPluginState {
  const raw = (value ?? {}) as Record<string, unknown>;
  for (const key of [
    "available",
    "installed",
    "enabled",
    "current",
    "permission",
  ])
    if (typeof raw[key] !== "boolean")
      throw new Error("Invalid AGY plugin state");
  return raw as unknown as AgyPluginState;
}

export function describeAgyPlugin(state: AgyPluginState): string {
  if (state.installed && !state.enabled) return "Installed, turned off in AGY";
  if (state.installed && !state.current)
    return "Installed, an older version: update it";
  if (state.installed)
    return state.permission
      ? "Installed"
      : "Installed, its tools ask before they run";
  if (!state.available) return state.reason ?? "Unavailable on this host";
  return `Not installed (AGY ${state.agy_version ?? "?"})`;
}

/** Configuration > Integrations: Roamgate's AGY plugin on this host. */
export function AgyPluginSettings() {
  const client = useConnectionClient();
  const ready = useConnectionReady(client);
  const [state, setState] = useState<AgyPluginState | null>(null);
  const [busy, setBusy] = useState<"install" | "uninstall" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const sequence = useRef(0);
  const mounted = useRef(false);

  const call = useCallback(
    async (method: string) => {
      const request = ++sequence.current;
      const current = () =>
        mounted.current && client.isCurrent() && request === sequence.current;
      try {
        const result = parseAgyPluginState(await client.call(method));
        if (!current()) return;
        setState(result);
        setError(
          method === "agy_plugin.status" ? null : (result.reason ?? null),
        );
      } catch (e) {
        if (!current()) return;
        setError((e as Error).message);
      }
    },
    [client],
  );

  useEffect(() => {
    mounted.current = true;
    setState(null);
    setError(null);
    setBusy(null);
    if (ready) void call("agy_plugin.status");
    return () => {
      mounted.current = false;
      sequence.current += 1;
    };
  }, [call, ready]);

  const act = async (action: "install" | "uninstall") => {
    if (busy || !client.isCurrent()) return;
    setBusy(action);
    try {
      await call(`agy_plugin.${action}`);
    } finally {
      if (mounted.current) setBusy(null);
    }
  };

  const upToDate = !!state?.installed && state.current && state.permission;
  const label = !state?.installed ? "Install" : upToDate ? "Remove" : "Update";
  return (
    <>
      <div className="config-preference-row">
        <span className="config-item-icon">
          <Puzzle size={15} />
        </span>
        <div className="config-item-copy">
          <div className="configuration-setting-label">
            <strong id="agy-plugin-label">AGY plugin</strong>
            <Popover>
              <PopoverTrigger asChild>
                <button
                  type="button"
                  className="configuration-help"
                  aria-label="About Roamgate's AGY plugin"
                  title={DESCRIPTION}
                >
                  <Info size={14} aria-hidden="true" />
                </button>
              </PopoverTrigger>
              <PopoverContent
                className="configuration-help-content"
                aria-label="About Roamgate's AGY plugin"
                collisionPadding={12}
              >
                {DESCRIPTION}
              </PopoverContent>
            </Popover>
          </div>
          <span role="status">
            {busy === "install"
              ? "Installing..."
              : busy === "uninstall"
                ? "Removing..."
                : state
                  ? describeAgyPlugin(state)
                  : error
                    ? "Unavailable"
                    : "Loading..."}
          </span>
        </div>
        {state && (state.available || state.installed) ? (
          <button
            type="button"
            className="claude-mod-action"
            aria-labelledby="agy-plugin-label agy-plugin-action"
            id="agy-plugin-action"
            disabled={!!busy || !client.isCurrent()}
            onClick={() => void act(upToDate ? "uninstall" : "install")}
          >
            {label}
          </button>
        ) : null}
      </div>
      {error ? (
        <div className="configuration-error" role="alert">
          <span>{error}</span>
        </div>
      ) : null}
    </>
  );
}

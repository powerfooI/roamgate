import { HostIntegrationRow } from "./HostIntegrationRow";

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
  return (
    <HostIntegrationRow
      id="agy-plugin"
      title="AGY plugin"
      about="About Roamgate's AGY plugin"
      description={DESCRIPTION}
      prefix="agy_plugin"
      parse={parseAgyPluginState}
      describe={describeAgyPlugin}
    />
  );
}

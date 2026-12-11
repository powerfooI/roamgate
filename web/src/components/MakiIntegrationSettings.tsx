import { HostIntegrationRow } from "./HostIntegrationRow";

const DESCRIPTION =
  "Roamgate's maki integration gives maki sessions on this host what the " +
  "Claude Code mod gives Claude: the tools to answer review and chat " +
  "comments, keep the Work board and message other sessions (an MCP " +
  "server), Roamgate's rules for the prompts it delivers, and its skill. " +
  "Install adds the roamgate server to maki's mcp.toml, lets its tools run " +
  "without asking in permissions.toml, puts the skill in skills/ and the " +
  "rules in a marked block of AGENTS.md, all in maki's configuration " +
  "directory, keeping everything else; Remove takes out only those. " +
  "Sessions started after it load it.";

export type MakiIntegrationState = {
  available: boolean;
  reason?: string;
  maki_version?: string;
  installed: boolean;
  current: boolean;
  permission: boolean;
};

export function parseMakiIntegrationState(
  value: unknown,
): MakiIntegrationState {
  const raw = (value ?? {}) as Record<string, unknown>;
  for (const key of ["available", "installed", "current", "permission"])
    if (typeof raw[key] !== "boolean")
      throw new Error("Invalid maki integration state");
  return raw as unknown as MakiIntegrationState;
}

export function describeMakiIntegration(state: MakiIntegrationState): string {
  if (state.installed && !state.current)
    return "Installed, an older version: update it";
  if (state.installed)
    return state.permission
      ? "Installed"
      : "Installed, its tools ask before they run";
  if (!state.available) return state.reason ?? "Unavailable on this host";
  return `Not installed (maki ${state.maki_version ?? "?"})`;
}

/** Configuration > Integrations: Roamgate's maki integration on this host. */
export function MakiIntegrationSettings() {
  return (
    <HostIntegrationRow
      id="maki-integration"
      title="maki integration"
      about="About Roamgate's maki integration"
      description={DESCRIPTION}
      prefix="maki_integration"
      parse={parseMakiIntegrationState}
      describe={describeMakiIntegration}
    />
  );
}

export const WORKSPACE_AGENT_LAYOUT_STORAGE_KEY = "workspaceAgentLayout";
export const AGENT_LIST_SCOPE_STORAGE_KEY = "agentListScope";

export type WorkspaceAgentLayout = "nested" | "separate" | "compact";

export function parseWorkspaceAgentLayout(
  value: string | null | undefined,
): WorkspaceAgentLayout {
  return value === "separate" || value === "compact" ? value : "nested";
}

export const SHOW_ALL_TABS_STORAGE_KEY = "workspaceShowAllTabs";

export function parseShowAllTabs(value: string | null | undefined): boolean {
  return value === "true";
}

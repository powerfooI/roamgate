import { paneHasAgentHistory } from "./components/agentSession";
import type { Pane, Tab } from "./types";
import { basename } from "./utils";

export type WorkspaceTabRow = {
  tabId: string;
  workspaceId: string;
  number: number;
  /** Display title: meaningful label or `Tab N`, plus ` · folder` when known. */
  title: string;
  focused: boolean;
  /** Pane to open: the tab's focused pane, else its first pane. */
  paneId?: string;
  paneIds: string[];
};

type TabRowPane = Pick<
  Pane,
  "pane_id" | "tab_id" | "focused" | "agent" | "cwd" | "foreground_cwd"
>;

export function agentLocationName(
  pane: Pick<Pane, "cwd" | "foreground_cwd">,
): string {
  const location = pane.foreground_cwd ?? pane.cwd;
  return location ? basename(location.replace(/\\/g, "/")) : "";
}

export function meaningfulTabLabel(label: string): string {
  const trimmed = label.trim();
  return /^(?:Tab )?\d+$/.test(trimmed) ? "" : trimmed;
}

/** Tabs that hold no agent pane, grouped by workspace and sorted by number. */
export function workspaceTabRows(
  tabs: readonly Tab[],
  panes: readonly TabRowPane[],
): Map<string, WorkspaceTabRow[]> {
  const panesByTab = new Map<string, TabRowPane[]>();
  for (const pane of panes) {
    const group = panesByTab.get(pane.tab_id);
    if (group) group.push(pane);
    else panesByTab.set(pane.tab_id, [pane]);
  }
  const rows = new Map<string, WorkspaceTabRow[]>();
  for (const tab of tabs) {
    const tabPanes = panesByTab.get(tab.tab_id) ?? [];
    if (tabPanes.some((pane) => paneHasAgentHistory(pane))) continue;
    const primary = tabPanes.find((pane) => pane.focused) ?? tabPanes[0];
    const label = meaningfulTabLabel(tab.label) || `Tab ${tab.number}`;
    const folder = primary ? agentLocationName(primary) : "";
    const row: WorkspaceTabRow = {
      tabId: tab.tab_id,
      workspaceId: tab.workspace_id,
      number: tab.number,
      title: folder && folder !== label ? `${label} · ${folder}` : label,
      focused: tab.focused,
      paneId: primary?.pane_id,
      paneIds: tabPanes.map((pane) => pane.pane_id),
    };
    const group = rows.get(tab.workspace_id);
    if (group) group.push(row);
    else rows.set(tab.workspace_id, [row]);
  }
  for (const group of rows.values()) group.sort((a, b) => a.number - b.number);
  return rows;
}

export const EMPTY_TAB_ROWS_BY_WORKSPACE: ReadonlyMap<
  string,
  WorkspaceTabRow[]
> = new Map();

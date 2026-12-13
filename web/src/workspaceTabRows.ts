import { paneHasAgentHistory } from "./components/agentSession";
import type { Pane, Tab } from "./types";
import { basename } from "./utils";

export type WorkspaceTabRow = {
  tabId: string;
  number: number;
  /** Display title: meaningful label or `Tab N`, plus ` · folder` when known. */
  title: string;
  focused: boolean;
};

type TabRowPane = Pick<
  Pane,
  "tab_id" | "focused" | "agent" | "cwd" | "foreground_cwd"
>;

export function paneFolderName(
  pane: Pick<Pane, "cwd" | "foreground_cwd">,
): string {
  const location = pane.foreground_cwd ?? pane.cwd;
  return location ? basename(location.replace(/\\/g, "/")) : "";
}

const NUMERIC_TAB_LABEL = /^(?:Tab )?(\d+)$/;

export function meaningfulTabLabel(label: string): string {
  const trimmed = label.trim();
  return NUMERIC_TAB_LABEL.test(trimmed) ? "" : trimmed;
}

/** Tabs that hold no agent pane, grouped by workspace in tab order. */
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
  const positions = new Map<string, number>();
  for (const tab of tabs) {
    const position = (positions.get(tab.workspace_id) ?? 0) + 1;
    positions.set(tab.workspace_id, position);
    const tabPanes = panesByTab.get(tab.tab_id) ?? [];
    if (tabPanes.some((pane) => paneHasAgentHistory(pane))) continue;
    const primary = tabPanes.find((pane) => pane.focused) ?? tabPanes[0];
    const name = tab.label.trim();
    const label = !name || name === String(position) ? `Tab ${position}` : name;
    const folder = primary ? paneFolderName(primary) : "";
    const row: WorkspaceTabRow = {
      tabId: tab.tab_id,
      number: position,
      title: folder && folder !== label ? `${label} · ${folder}` : label,
      focused: tab.focused,
    };
    const group = rows.get(tab.workspace_id);
    if (group) group.push(row);
    else rows.set(tab.workspace_id, [row]);
  }
  return rows;
}

export const EMPTY_TAB_ROWS_BY_WORKSPACE: ReadonlyMap<
  string,
  WorkspaceTabRow[]
> = new Map();

import { paneHasAgentHistory } from "./components/agentSession";
import type { Pane, Tab } from "./types";
import { basename } from "./utils";

export type WorkspaceTabRow = {
  tabId: string;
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

/**
 * The number the tab bar shows. Herdr's `number` counts tabs across all
 * workspaces; a tab's default label counts within its workspace.
 */
export function tabDisplayNumber(label: string, position: number): number {
  const match = NUMERIC_TAB_LABEL.exec(label.trim());
  return match ? Number(match[1]) : position;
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
    const number = tabDisplayNumber(tab.label, position);
    const primary = tabPanes.find((pane) => pane.focused) ?? tabPanes[0];
    const label = meaningfulTabLabel(tab.label) || `Tab ${number}`;
    const folder = primary ? paneFolderName(primary) : "";
    const row: WorkspaceTabRow = {
      tabId: tab.tab_id,
      number,
      title: folder && folder !== label ? `${label} · ${folder}` : label,
      focused: tab.focused,
      paneId: primary?.pane_id,
      paneIds: tabPanes.map((pane) => pane.pane_id),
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

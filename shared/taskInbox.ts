export interface TaskInboxTarget {
  connectionId: string;
  runtimeGeneration: number;
  workspaceId: string;
  paneId: string;
  terminalId: string;
}

export interface TaskInboxEntry {
  id: number;
  receivedAt: number;
  kind: "blocked" | "completed";
  agent: string;
  title: string | null;
  connectionLabel: string;
  workspaceLabel: string | null;
  tabLabel: string | null;
  target: TaskInboxTarget | null;
}

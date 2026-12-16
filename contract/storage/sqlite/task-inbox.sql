CREATE TABLE IF NOT EXISTS events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  receivedAt INTEGER NOT NULL,
  kind TEXT NOT NULL,
  agent TEXT NOT NULL,
  title TEXT,
  connectionId TEXT NOT NULL,
  fingerprint TEXT NOT NULL,
  connectionLabel TEXT NOT NULL,
  workspaceLabel TEXT,
  tabLabel TEXT,
  workspaceId TEXT,
  paneId TEXT,
  terminalId TEXT,
  isRead INTEGER NOT NULL DEFAULT 0
);

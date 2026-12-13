import { Database } from "bun:sqlite";
import { existsSync } from "node:fs";
import type { TaskInboxEntry } from "../../../shared/taskInbox";
import { assertSafeDataPath, publishDataFile } from "../config/data-paths";
import type { TaskEvent } from "./task-events";

const RETENTION_MS = 24 * 60 * 60 * 1000;
const MAX_ENTRIES = 500;

type Source = {
  connectionId: string;
  fingerprint: string;
  connectionLabel: string;
};
type Metadata = Pick<TaskEvent, "terminalId" | "workspaceLabel">;

type StoredEntry = Omit<TaskInboxEntry, "read" | "target"> &
  Source & {
    isRead: number;
    workspaceId: string | null;
    paneId: string | null;
    terminalId: string | null;
  };

function label(value: string | undefined) {
  return value?.trim().slice(0, 200) || null;
}

function openInbox(path: string) {
  assertSafeDataPath(path);
  if (!existsSync(path)) publishDataFile(path, "");
  const db = new Database(path, { readwrite: true, strict: true });
  try {
    db.exec(`
      PRAGMA busy_timeout = 1000;
      PRAGMA secure_delete = ON;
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
    `);
    db.transaction(() => {
      const columns = db.query<{ name: string }, []>(
        "PRAGMA table_info(events)",
      );
      if (!columns.all().some(({ name }) => name === "isRead")) {
        db.exec(
          "ALTER TABLE events ADD COLUMN isRead INTEGER NOT NULL DEFAULT 0",
        );
      }
    }).immediate();
    const expire = db.query("DELETE FROM events WHERE receivedAt <= ?");
    const trim = db.query(`
      DELETE FROM events WHERE id IN (
        SELECT id FROM events ORDER BY receivedAt DESC, id DESC LIMIT -1 OFFSET ?
      )
    `);
    const insert = db.query<void, NewEntry>(`
      INSERT INTO events (
        receivedAt, kind, agent, title, connectionId, fingerprint, connectionLabel,
        workspaceLabel, tabLabel, workspaceId, paneId, terminalId
      ) VALUES (
        $receivedAt, $kind, $agent, $title, $connectionId, $fingerprint, $connectionLabel,
        $workspaceLabel, $tabLabel, $workspaceId, $paneId, $terminalId
      )
    `);
    return {
      add: db.transaction((entry: NewEntry, cutoff: number) => {
        const { lastInsertRowid } = insert.run(entry);
        expire.run(cutoff);
        trim.run(MAX_ENTRIES);
        return lastInsertRowid;
      }),
      enrich: db.query(`
        UPDATE events SET terminalId = COALESCE(?, terminalId),
          workspaceLabel = COALESCE(?, workspaceLabel) WHERE id = ?
      `),
      list: db.query<StoredEntry, [number]>(`
        SELECT * FROM events WHERE receivedAt > ? ORDER BY receivedAt DESC, id DESC
      `),
      unreadCount: db.query<{ count: number }, [number]>(`
        SELECT COUNT(*) AS count FROM events WHERE isRead = 0 AND receivedAt > ?
      `),
      markRead: db.query<void, [number, number]>(`
        UPDATE events SET isRead = 1 WHERE id = ? AND isRead = 0 AND receivedAt > ?
      `),
      expire,
      close: () => db.close(),
    };
  } catch (error) {
    db.close();
    throw error;
  }
}

type NewEntry = Omit<StoredEntry, "id" | "isRead">;

export function createTaskInbox(path: () => string, now = Date.now) {
  let storage: ReturnType<typeof openInbox> | undefined;
  const open = () => (storage ??= openInbox(path()));
  return {
    async add(
      event: TaskEvent,
      source: Source,
      receivedAt: number,
      enrich?: () => Promise<Metadata>,
    ) {
      const inbox = open();
      const id = inbox.add(
        {
          ...source,
          receivedAt,
          kind: event.kind,
          agent: label(event.agent) ?? "Agent",
          title: label(event.title),
          connectionLabel: label(source.connectionLabel) ?? "Herdr",
          workspaceLabel: label(event.workspaceLabel),
          tabLabel: label(event.tabLabel),
          workspaceId: event.workspaceId ?? null,
          paneId: event.paneId ?? null,
          terminalId: event.terminalId ?? null,
        },
        now() - RETENTION_MS,
      );
      if (!enrich) return;
      // Commit the receipt before waiting for host reads. Only update this row
      // while the same database handle is still open.
      const metadata = await enrich();
      if (
        storage === inbox &&
        (metadata.terminalId || metadata.workspaceLabel)
      ) {
        inbox.enrich.run(
          metadata.terminalId ?? null,
          label(metadata.workspaceLabel),
          id,
        );
      }
    },
    list(
      generationFor: (
        connectionId: string,
        fingerprint: string,
      ) => number | undefined,
    ): TaskInboxEntry[] {
      const cutoff = now() - RETENTION_MS;
      const inbox = open();
      inbox.expire.run(cutoff);
      return inbox.list.all(cutoff).map((entry) => {
        const {
          isRead,
          connectionId,
          fingerprint,
          workspaceId,
          paneId,
          terminalId,
          ...summary
        } = entry;
        const runtimeGeneration = generationFor(connectionId, fingerprint);
        return {
          ...summary,
          read: isRead === 1,
          target:
            runtimeGeneration !== undefined &&
            workspaceId &&
            paneId &&
            terminalId
              ? {
                  connectionId,
                  runtimeGeneration,
                  workspaceId,
                  paneId,
                  terminalId,
                }
              : null,
        };
      });
    },
    unreadCount() {
      return open().unreadCount.get(now() - RETENTION_MS)!.count;
    },
    markRead(id: number) {
      open().markRead.run(id, now() - RETENTION_MS);
    },
    close() {
      storage?.close();
      storage = undefined;
    },
  };
}

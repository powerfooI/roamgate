import { useEffect, useReducer, useState } from "react";
import type {
  TaskInboxEntry,
  TaskInboxSnapshot,
  TaskInboxSummary,
} from "../../shared/taskInbox";

const INBOX_URL = "/api/notifications/inbox";
const REFRESH_MS = 10_000;
const REQUEST_TIMEOUT_MS = 8_000;

async function withInboxDeadline<T>(
  controller: AbortController,
  request: (signal: AbortSignal) => Promise<T>,
): Promise<T> {
  const timer = window.setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS);
  try {
    return await request(controller.signal);
  } finally {
    window.clearTimeout(timer);
  }
}

export function useTaskInbox(
  open: boolean,
  onUnreadCountChange: (count: number) => void,
) {
  const [entries, setEntries] = useState<TaskInboxEntry[] | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const [revision, refreshAfterWrite] = useReducer(
    (value: number) => value + 1,
    0,
  );

  useEffect(() => {
    if (!open) setEntries(null);
    let stopped = false;
    let pending: AbortController | undefined;
    const refresh = async () => {
      if (stopped || pending || document.visibilityState === "hidden") return;
      const controller = new AbortController();
      pending = controller;
      try {
        const data = await withInboxDeadline(controller, async (signal) => {
          const response = await fetch(
            open ? INBOX_URL : `${INBOX_URL}?summary=1`,
            { credentials: "same-origin", cache: "no-store", signal },
          );
          if (!response.ok) throw new Error("Task inbox unavailable");
          return (await response.json()) as
            | TaskInboxSnapshot
            | TaskInboxSummary;
        });
        if (stopped) return;
        if ("entries" in data) setEntries(data.entries);
        onUnreadCountChange(data.unreadCount);
        setLoadFailed(false);
      } catch {
        if (!stopped && open) setLoadFailed(true);
      } finally {
        pending = undefined;
      }
    };
    void refresh();
    const timer = window.setInterval(refresh, REFRESH_MS);
    document.addEventListener("visibilitychange", refresh);
    window.addEventListener("online", refresh);
    return () => {
      stopped = true;
      pending?.abort();
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", refresh);
      window.removeEventListener("online", refresh);
    };
  }, [open, revision, onUnreadCountChange]);

  const markRead = async (id: number) => {
    await withInboxDeadline(new AbortController(), async (signal) => {
      const response = await fetch(INBOX_URL, {
        method: "POST",
        credentials: "same-origin",
        headers: {
          "content-type": "application/json",
          "x-roamgate-inbox": "1",
        },
        body: JSON.stringify({ id }),
        signal,
      });
      if (!response.ok) throw new Error("Could not mark task as read");
    });
    refreshAfterWrite();
  };

  return { entries, loadFailed, markRead };
}

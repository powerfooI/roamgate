import {
  ArrowUpRight,
  CheckCircle2,
  CircleAlert,
  LoaderCircle,
} from "lucide-react";
import { useEffect, useState, type RefObject } from "react";
import type {
  TaskInboxEntry,
  TaskInboxTarget,
} from "../../../shared/taskInbox";
import { formatUiDateTime } from "../uiLocale";
import { CloseButton } from "./CloseButton";
import { PopoverContent } from "./ui/popover";
import "./TaskInboxPopover.css";

const REFRESH_MS = 10_000;

export function TaskInboxPopover({
  returnFocusTo,
  onClose,
  onOpenTask,
}: {
  returnFocusTo?: RefObject<HTMLButtonElement | null>;
  onClose: () => void;
  onOpenTask: (target: TaskInboxTarget) => Promise<boolean>;
}) {
  const [entries, setEntries] = useState<TaskInboxEntry[] | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const [openingId, setOpeningId] = useState<number | null>(null);
  const [unavailableId, setUnavailableId] = useState<number | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    let loading = false;
    const refresh = async () => {
      if (loading || document.visibilityState === "hidden") return;
      loading = true;
      try {
        const response = await fetch("/api/notifications/inbox", {
          credentials: "same-origin",
          cache: "no-store",
          signal: controller.signal,
        });
        if (!response.ok) throw new Error("Task inbox unavailable");
        const data: { entries: TaskInboxEntry[] } = await response.json();
        if (!controller.signal.aborted) {
          setEntries(data.entries);
          setLoadFailed(false);
        }
      } catch {
        if (!controller.signal.aborted) setLoadFailed(true);
      } finally {
        loading = false;
      }
    };
    void refresh();
    const timer = window.setInterval(refresh, REFRESH_MS);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      controller.abort();
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, []);

  const openTask = async (entry: TaskInboxEntry) => {
    if (!entry.target || openingId !== null) return;
    setOpeningId(entry.id);
    setUnavailableId(null);
    try {
      if (!(await onOpenTask(entry.target))) setUnavailableId(entry.id);
    } catch {
      setUnavailableId(entry.id);
    } finally {
      setOpeningId(null);
    }
  };

  return (
    <PopoverContent
      className="task-inbox-popover"
      align="end"
      side={returnFocusTo ? "top" : "bottom"}
      collisionPadding={10}
      aria-labelledby="task-inbox-title"
      onCloseAutoFocus={() => {
        if (document.activeElement === document.body)
          returnFocusTo?.current?.focus({ preventScroll: true });
      }}
    >
      <header className="task-inbox-head">
        <div>
          <h2 id="task-inbox-title">Task inbox</h2>
          <p>Last 24 hours</p>
        </div>
        <CloseButton label="Close task inbox" onClick={onClose} />
      </header>
      {loadFailed ? (
        <p className="task-inbox-message task-inbox-error" role="status">
          Could not refresh the task inbox. Retrying when connected.
        </p>
      ) : !entries ? (
        <p className="task-inbox-message" role="status">
          Loading tasks...
        </p>
      ) : entries.length === 0 ? (
        <p className="task-inbox-message">
          No task events in the last 24 hours.
        </p>
      ) : null}
      {entries?.length ? (
        <ul className="task-inbox-list">
          {entries.map((entry) => {
            const blocked = entry.kind === "blocked";
            const Icon = blocked ? CircleAlert : CheckCircle2;
            const timestamp = new Date(entry.receivedAt).toISOString();
            const opening = openingId === entry.id;
            const row = (
              <>
                <span className="task-inbox-icon" data-kind={entry.kind}>
                  <Icon size={16} aria-hidden="true" />
                </span>
                <span className="task-inbox-summary">
                  <span className="task-inbox-status">
                    <span>{blocked ? "Needs input" : "Completed"}</span>
                    <time dateTime={timestamp}>
                      {formatUiDateTime(timestamp)}
                    </time>
                  </span>
                  <strong>{entry.title ?? entry.agent}</strong>
                  <span>
                    {[
                      entry.connectionLabel,
                      entry.workspaceLabel,
                      entry.tabLabel,
                    ]
                      .filter(Boolean)
                      .join(" \u00b7 ")}
                  </span>
                  {!entry.target ? <span>Session unavailable</span> : null}
                </span>
              </>
            );
            return (
              <li key={entry.id} className="task-inbox-entry">
                {entry.target ? (
                  <button
                    type="button"
                    className="task-inbox-row"
                    aria-disabled={openingId !== null}
                    aria-busy={opening || undefined}
                    onClick={() => void openTask(entry)}
                  >
                    {row}
                    {opening ? (
                      <LoaderCircle
                        size={15}
                        className="is-spinning task-inbox-arrow"
                        aria-hidden="true"
                      />
                    ) : (
                      <ArrowUpRight
                        size={15}
                        className="task-inbox-arrow"
                        aria-hidden="true"
                      />
                    )}
                  </button>
                ) : (
                  <div className="task-inbox-row">{row}</div>
                )}
                {unavailableId === entry.id ? (
                  <p
                    className="task-inbox-message task-inbox-error"
                    role="status"
                  >
                    Could not open the original session.
                  </p>
                ) : null}
              </li>
            );
          })}
        </ul>
      ) : null}
    </PopoverContent>
  );
}

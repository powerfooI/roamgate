import { ArrowUpRight, CheckCircle2, CircleAlert } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type {
  TaskInboxEntry,
  TaskInboxTarget,
} from "../../../shared/taskInbox";
import { formatUiDateTime } from "../uiLocale";
import { CloseButton } from "./CloseButton";
import "./TaskInboxDialog.css";

const REFRESH_MS = 10_000;

export function TaskInboxDialog({
  opener,
  onClose,
  onOpenTask,
}: {
  opener: HTMLButtonElement;
  onClose: () => void;
  onOpenTask: (target: TaskInboxTarget) => Promise<boolean>;
}) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const [entries, setEntries] = useState<TaskInboxEntry[] | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const [openingId, setOpeningId] = useState<number | null>(null);
  const [unavailableId, setUnavailableId] = useState<number | null>(null);

  useLayoutEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (typeof dialog.showModal === "function") dialog.showModal();
    else {
      dialog.setAttribute("open", "");
      dialog.querySelector("button")?.focus();
    }
    return () => {
      if (dialog.open) dialog.close?.();
      if (opener.isConnected && opener.getClientRects().length) {
        opener.focus({ preventScroll: true });
      } else {
        document
          .querySelector<HTMLElement>(".mobile-appbar-more")
          ?.focus({ preventScroll: true });
      }
    };
  }, [opener]);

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

  return createPortal(
    <dialog
      ref={dialogRef}
      className="modal-backdrop task-inbox-overlay"
      aria-labelledby="task-inbox-title"
      aria-modal="true"
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.preventDefault();
          onClose();
        }
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <section className="modal task-inbox">
        <div className="modal-head">
          <div>
            <h2 id="task-inbox-title">Task inbox</h2>
            <p>Last 24 hours</p>
          </div>
          <CloseButton label="Close task inbox" onClick={onClose} />
        </div>
        {loadFailed ? (
          <p className="modal-error" role="status">
            Could not refresh the task inbox. Retrying when connected.
          </p>
        ) : !entries ? (
          <p className="modal-meta" role="status">
            Loading tasks...
          </p>
        ) : entries.length === 0 ? (
          <p className="modal-meta">No task events in the last 24 hours.</p>
        ) : null}
        {entries?.length ? (
          <ul className="task-inbox-list">
            {entries.map((entry) => {
              const blocked = entry.kind === "blocked";
              const Icon = blocked ? CircleAlert : CheckCircle2;
              const timestamp = new Date(entry.receivedAt).toISOString();
              return (
                <li key={entry.id} className="task-inbox-entry">
                  <Icon
                    size={17}
                    className={
                      blocked ? "task-inbox-blocked" : "task-inbox-completed"
                    }
                    aria-hidden="true"
                  />
                  <div className="task-inbox-summary">
                    <div className="task-inbox-status">
                      <span>{blocked ? "Needs input" : "Completed"}</span>
                      <time dateTime={timestamp}>
                        {formatUiDateTime(timestamp)}
                      </time>
                    </div>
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
                    {unavailableId === entry.id ? (
                      <span className="modal-error" role="status">
                        Could not open the original session.
                      </span>
                    ) : null}
                  </div>
                  {entry.target ? (
                    <button
                      type="button"
                      className="ghost task-inbox-open"
                      aria-label={`Open ${entry.agent} session on ${entry.connectionLabel}`}
                      disabled={openingId !== null}
                      onClick={() => void openTask(entry)}
                    >
                      <ArrowUpRight size={16} aria-hidden="true" />
                      {openingId === entry.id ? "Opening..." : "Open"}
                    </button>
                  ) : (
                    <span className="task-inbox-unavailable">
                      Session unavailable
                    </span>
                  )}
                </li>
              );
            })}
          </ul>
        ) : null}
      </section>
    </dialog>,
    document.body,
  );
}

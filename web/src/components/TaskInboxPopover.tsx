import {
  ArrowUpRight,
  Check,
  CheckCircle2,
  CircleAlert,
  Inbox,
  LoaderCircle,
} from "lucide-react";
import { useCallback, useRef, useState, type RefObject } from "react";
import type {
  TaskInboxEntry,
  TaskInboxTarget,
} from "../../../shared/taskInbox";
import { store } from "../store";
import { formatUiDateTime } from "../uiLocale";
import { useTaskInbox } from "../useTaskInbox";
import { CloseButton } from "./CloseButton";
import { PopoverContent } from "./ui/popover";
import { PanelHeading } from "./PanelHeading";
import "./TaskInboxPopover.css";

export function TaskInbox({
  open,
  unreadCount,
  onUnreadCountChange,
  returnFocusTo,
  onClose,
  onOpenTask,
}: {
  open: boolean;
  unreadCount: number;
  onUnreadCountChange: (count: number) => void;
  returnFocusTo?: RefObject<HTMLButtonElement | null>;
  onClose: () => void;
  onOpenTask: (target: TaskInboxTarget) => Promise<boolean>;
}) {
  const { entries, loadFailed, markRead } = useTaskInbox(
    open,
    onUnreadCountChange,
  );
  return open ? (
    <TaskInboxPopover
      entries={entries}
      unreadCount={unreadCount}
      loadFailed={loadFailed}
      returnFocusTo={returnFocusTo}
      onClose={onClose}
      onOpenTask={onOpenTask}
      onMarkRead={markRead}
    />
  ) : null;
}

function TaskInboxPopover({
  entries,
  unreadCount,
  loadFailed,
  returnFocusTo,
  onClose,
  onOpenTask,
  onMarkRead,
}: {
  entries: TaskInboxEntry[] | null;
  unreadCount: number;
  loadFailed: boolean;
  returnFocusTo?: RefObject<HTMLButtonElement | null>;
  onClose: () => void;
  onOpenTask: (target: TaskInboxTarget) => Promise<boolean>;
  onMarkRead: (id: number) => Promise<void>;
}) {
  const [unreadOnly, setUnreadOnly] = useState(false);
  const [openingId, setOpeningId] = useState<number | null>(null);
  const [unavailableId, setUnavailableId] = useState<number | null>(null);
  const [markingId, setMarkingId] = useState<number | null>(null);
  const [markFailedId, setMarkFailedId] = useState<number | null>(null);
  const unreadFilterRef = useRef<HTMLButtonElement>(null);
  const keepFocusOnRemoval = useCallback((button: HTMLButtonElement | null) => {
    if (!button) return;
    return () => {
      // A poll can remove a focused action before the user activates it.
      if (document.activeElement === button)
        unreadFilterRef.current?.focus({ preventScroll: true });
    };
  }, []);
  const visibleEntries = unreadOnly
    ? entries?.filter((entry) => !entry.read)
    : entries;

  const openTask = async (entry: TaskInboxEntry) => {
    if (!entry.target || openingId !== null) return;
    setOpeningId(entry.id);
    setUnavailableId(null);
    try {
      if (!(await onOpenTask(entry.target))) {
        setUnavailableId(entry.id);
      } else if (!entry.read) {
        void onMarkRead(entry.id).catch(() => {
          store.notify({
            kind: "error",
            message: "Could not mark task as read",
            autoDismissMs: 5000,
          });
        });
      }
    } catch {
      setUnavailableId(entry.id);
    } finally {
      setOpeningId(null);
    }
  };

  const markRead = async (id: number) => {
    if (markingId !== null) return;
    setMarkingId(id);
    setMarkFailedId(null);
    try {
      await onMarkRead(id);
    } catch {
      setMarkFailedId(id);
    } finally {
      setMarkingId(null);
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
        <PanelHeading
          icon={Inbox}
          id="task-inbox-title"
          title="Task inbox"
          subtitle={
            <>{entries ? `${unreadCount} unread \u00b7 ` : null}Last 24 hours</>
          }
        />
        <div className="task-inbox-controls">
          <button
            ref={unreadFilterRef}
            type="button"
            className="task-inbox-filter"
            aria-pressed={unreadOnly}
            onClick={() => setUnreadOnly(!unreadOnly)}
          >
            Unread only
          </button>
          <CloseButton label="Close task inbox" onClick={onClose} />
        </div>
      </header>
      {loadFailed ? (
        <p className="task-inbox-message task-inbox-error" role="status">
          Could not refresh the task inbox. Retrying when connected.
        </p>
      ) : !entries ? (
        <p className="task-inbox-message" role="status">
          Loading tasks...
        </p>
      ) : !visibleEntries?.length ? (
        <p className="task-inbox-message is-empty" role="status">
          <CheckCircle2 size={22} aria-hidden="true" />
          {unreadOnly
            ? "No unread task events."
            : "No task events in the last 24 hours."}
        </p>
      ) : null}
      {visibleEntries?.length ? (
        <ul className="task-inbox-list">
          {visibleEntries.map((entry) => {
            const blocked = entry.kind === "blocked";
            const Icon = blocked ? CircleAlert : CheckCircle2;
            const timestamp = new Date(entry.receivedAt).toISOString();
            const opening = openingId === entry.id;
            const marking = markingId === entry.id;
            const title = entry.title ?? entry.agent;
            const row = (
              <>
                <span className="task-inbox-icon" data-kind={entry.kind}>
                  <Icon size={16} aria-hidden="true" />
                </span>
                <span className="task-inbox-summary">
                  <span className="task-inbox-status">
                    <span>
                      {!entry.read ? "Unread \u00b7 " : null}
                      {blocked ? "Needs input" : "Completed"}
                    </span>
                    <time dateTime={timestamp}>
                      {formatUiDateTime(timestamp)}
                    </time>
                  </span>
                  <strong>{title}</strong>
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
                    ref={keepFocusOnRemoval}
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
                {!entry.read ? (
                  <button
                    ref={keepFocusOnRemoval}
                    type="button"
                    className="task-inbox-mark-read"
                    title="Mark as read"
                    aria-label={`Mark as read: ${title}`}
                    aria-disabled={markingId !== null}
                    aria-busy={marking || undefined}
                    onClick={() => void markRead(entry.id)}
                  >
                    {marking ? (
                      <LoaderCircle
                        className="is-spinning"
                        size={16}
                        aria-hidden="true"
                      />
                    ) : (
                      <Check size={16} aria-hidden="true" />
                    )}
                  </button>
                ) : null}
                {unavailableId === entry.id ? (
                  <p
                    className="task-inbox-message task-inbox-error"
                    role="status"
                  >
                    Could not open the original session.
                  </p>
                ) : null}
                {markFailedId === entry.id ? (
                  <p
                    className="task-inbox-message task-inbox-error"
                    role="status"
                  >
                    Could not mark task as read.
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

import {
  Check,
  Clock3,
  AlertCircle,
  LoaderCircle,
  Pencil,
  RotateCw,
  X,
} from "lucide-react";
import { DraftAttachments } from "./LocalAttachments";
import { LocalMarkdown } from "./LocalMessage";
import type { PendingMessage } from "./localOutbox";

export function LocalPending({
  item,
  first,
  ready,
  canEdit,
  edit,
  retry,
  remove,
}: {
  item: PendingMessage;
  first: boolean;
  ready: boolean;
  canEdit: boolean;
  edit: () => void;
  retry: () => void;
  remove: () => void;
}) {
  const { phase, progress, files, names } = item;
  const failed = phase === "failed";
  const missing = names.length > files.length;
  const Icon = failed
    ? AlertCircle
    : phase === "sent"
      ? Check
      : phase === "sending"
        ? LoaderCircle
        : Clock3;
  const label = failed
    ? item.error
    : phase === "sent"
      ? "Sent"
      : phase === "sending"
        ? progress
          ? "Sending " + progress + "%"
          : "Sending..."
        : ready
          ? "Queued"
          : "Waiting for connection";
  return (
    <div className={"local-line is-user local-pending " + phase}>
      <div className="local-message-body">
        {!!files.length && <DraftAttachments files={files} disabled />}
        {missing && <small>{names.join(", ")}</small>}
        {item.text && <LocalMarkdown text={item.text} user />}
        <div className="local-delivery">
          <span role="status">
            <Icon size={14} />
            {label}
          </span>
          {failed && first && !missing && (
            <button
              type="button"
              className="local-action"
              onClick={retry}
              disabled={!ready}
            >
              <RotateCw size={14} />
              Retry
            </button>
          )}
          {(failed || phase === "queued") && (
            <>
              <button
                type="button"
                className="local-action"
                onClick={edit}
                disabled={!canEdit}
                title={
                  !canEdit
                    ? "Save or clear your current draft first"
                    : "Edit pending message"
                }
                aria-label="Edit pending message"
              >
                <Pencil size={15} />
              </button>
              <button
                type="button"
                className="local-action"
                title="Remove pending message"
                aria-label="Remove pending message"
                onClick={remove}
              >
                <X size={16} />
              </button>
            </>
          )}
        </div>
      </div>
    </div>
  );
}

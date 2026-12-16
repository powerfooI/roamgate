import { usePendingFeedback } from "../feedbackPending";
import { PendingStatus } from "./ReviewMessageBar";
import "./ReviewCard.css";

/*
 * The comments written on a file or a site's page in Files that are on
 * their way to the review store: Sending..., or why it did not take them
 * with Retry and Discard. Its thread replaces each once written.
 */
export function UnsavedFileComments({ path }: { path: string }) {
  const pending = usePendingFeedback();
  const notes = [...pending.values()].filter(
    ({ note }) => note.source === "file" && !!path && note.path === path,
  );
  if (!notes.length) return null;
  return (
    <div className="file-preview-unsaved" aria-label="Comments not saved yet">
      {notes.map(({ note, error, retry, discard }) => (
        <div key={note.id} className="file-preview-unsaved-item">
          <div className="file-preview-unsaved-comment">{note.comment}</div>
          <PendingStatus error={error} onRetry={retry} onDiscard={discard} />
        </div>
      ))}
    </div>
  );
}

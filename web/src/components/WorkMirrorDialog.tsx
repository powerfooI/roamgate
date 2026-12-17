import { useEffect, useEffectEvent, useRef, useState } from "react";
import { workCall } from "../work";
import {
  rememberMirror,
  type WorkMirrorAnswer,
  type WorkMirrorSettings,
} from "../workMirror";
import { CloseButton } from "./CloseButton";
import { focusDialogElement } from "./dialogFocus";

/** How long a run by hand may take: a first run makes every issue. */
const SYNC_TIMEOUT_MS = 10 * 60_000;

type Draft = { enabled: boolean; repo: string };

/**
 * A project's GitHub mirror (the board's head): its items mirrored as
 * issues of one private repository, set here and only here (the server
 * refuses an agent's change), with on or off, the last run and its error,
 * and Sync now. Before every run and every write the server checks that
 * the repository is private, and stops the mirror when it is not.
 */
export function WorkMirrorDialog({
  open,
  project,
  projectName,
  onClose,
}: {
  open: boolean;
  project: string | null;
  projectName: string;
  onClose: () => void;
}) {
  const [mirror, setMirror] = useState<WorkMirrorSettings | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [busy, setBusy] = useState<"save" | "sync" | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const dialogRef = useRef<HTMLFormElement>(null);
  const firstRef = useRef<HTMLInputElement>(null);
  const onCloseEvent = useEffectEvent(onClose);

  const take = (answer: WorkMirrorAnswer) => {
    rememberMirror(answer);
    setMirror(answer.mirror);
    setDraft({
      enabled: answer.mirror.enabled,
      repo: answer.mirror.repo ?? "",
    });
  };

  useEffect(() => {
    if (!open || !project) return;
    let cancelled = false;
    setFailure(null);
    setDone(null);
    workCall<WorkMirrorAnswer>("mirror.get", { project })
      .then((got) => !cancelled && take(got))
      .catch((cause: Error) => !cancelled && setFailure(cause.message));
    return () => {
      cancelled = true;
    };
  }, [open, project]);

  const ready = !!draft;
  useEffect(() => {
    if (!open || !project) return;
    // Keep Escape and focus inside the dialog during loading and errors too.
    const cancelFocus = focusDialogElement(
      firstRef.current ?? dialogRef.current,
    );
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onCloseEvent();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      cancelFocus();
      window.removeEventListener("keydown", onKey);
    };
  }, [open, project, ready]);

  if (!open || !project) return null;

  const changed =
    !!draft &&
    !!mirror &&
    (draft.enabled !== mirror.enabled ||
      draft.repo.trim() !== (mirror.repo ?? ""));

  const save = async () => {
    if (!draft) return false;
    setBusy("save");
    setFailure(null);
    setDone(null);
    try {
      take(
        await workCall<WorkMirrorAnswer>("mirror.set", {
          project,
          repo: draft.repo.trim() || null,
          enabled: draft.enabled,
        }),
      );
      return true;
    } catch (cause) {
      setFailure((cause as Error).message);
      return false;
    } finally {
      setBusy(null);
    }
  };

  const sync = async () => {
    if (changed && !(await save())) return;
    setBusy("sync");
    setFailure(null);
    setDone(null);
    try {
      const got = await workCall<WorkMirrorAnswer>(
        "mirror.sync",
        { project },
        SYNC_TIMEOUT_MS,
      );
      take(got);
      const report = got.report;
      if (report) {
        setDone(
          `Done: ${report.created} issues made, ${report.updated} written again, ${report.comments} comments posted, ${report.incoming} brought back.`,
        );
      }
    } catch (cause) {
      setFailure((cause as Error).message);
      // The run may have stopped the mirror: show it.
      void workCall<WorkMirrorAnswer>("mirror.get", { project })
        .then(take)
        .catch(() => {});
    } finally {
      setBusy(null);
    }
  };

  const issues = mirror ? Object.keys(mirror.issues).length : 0;

  return (
    <div className="modal-backdrop" onMouseDown={onClose}>
      <form
        ref={dialogRef}
        tabIndex={-1}
        className="modal compact-modal work-mirror-dialog"
        role="dialog"
        aria-modal="true"
        aria-label={`Mirror ${projectName} to GitHub issues`}
        aria-busy={!!busy}
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="modal-head">
          <h2>Mirror {projectName} to GitHub issues</h2>
          <CloseButton onClick={onClose} />
        </div>
        {!draft ? (
          <p className="work-mirror-note">{failure ?? "Reading…"}</p>
        ) : (
          <>
            <p className="work-mirror-note">
              Each item becomes an issue of one private repository, posted with
              your own gh account; its question threads become comments.
              Collaborators&apos; comments come back as threads on the item, and
              its owner&apos;s answers go back (an agent&apos;s marked
              “(agent)”). Session addresses, local paths and screenshots stay
              out. The board stays the source: edits on GitHub are replaced.
              Before every run and every write, the repository is checked to be
              private: when it is not, the mirror stops and asks you.
            </p>
            <label className="form-field">
              <span>Private repository (owner/name)</span>
              <input
                ref={firstRef}
                value={draft.repo}
                disabled={!!busy}
                spellCheck={false}
                autoComplete="off"
                onChange={(e) => {
                  const repo = e.currentTarget.value;
                  setDraft((current) =>
                    current ? { ...current, repo } : current,
                  );
                }}
                placeholder="owner/repo"
              />
            </label>
            <label className="form-field work-mirror-toggle">
              <input
                type="checkbox"
                checked={draft.enabled}
                disabled={!!busy}
                onChange={(e) => {
                  const enabled = e.currentTarget.checked;
                  setDraft((current) =>
                    current ? { ...current, enabled } : current,
                  );
                }}
              />
              <span>Mirror this board</span>
            </label>
            <div className="work-mirror-status" role="status">
              {mirror?.lastSyncAt ? (
                <p>
                  {issues} issues, last run{" "}
                  {new Date(mirror.lastSyncAt).toLocaleString()}. It runs again
                  a minute after the items change, and every few minutes for new
                  comments.
                </p>
              ) : (
                <p>Not run yet.</p>
              )}
              {mirror?.stoppedAt ? (
                <p className="work-mirror-error">
                  Stopped {new Date(mirror.stoppedAt).toLocaleString()}: turn it
                  back on once the repository is private again.
                </p>
              ) : null}
              {mirror?.error ? (
                <p className="work-mirror-error">Last run: {mirror.error}</p>
              ) : null}
              {done ? <p>{done}</p> : null}
              {failure ? <p className="work-mirror-error">{failure}</p> : null}
            </div>
            <div className="modal-actions">
              <button type="button" className="ghost" onClick={onClose}>
                Close
              </button>
              <button type="submit" disabled={!!busy || !changed}>
                {busy === "save" ? "Saving…" : "Save"}
              </button>
              <button
                type="button"
                disabled={!!busy || !draft.enabled || !draft.repo.trim()}
                onClick={() => void sync()}
              >
                {busy === "sync" ? "Syncing…" : "Sync now"}
              </button>
            </div>
          </>
        )}
      </form>
    </div>
  );
}

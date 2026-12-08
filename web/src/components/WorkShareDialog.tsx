import { useEffect, useEffectEvent, useRef, useState } from "react";
import { workCall } from "../work";
import { CloseButton } from "./CloseButton";
import { focusDialogElement } from "./dialogFocus";

/** How long a publish may take: the pages rendered, then sent. */
const PUBLISH_TIMEOUT_MS = 5 * 60_000;

/** A project's share on the share site, as `bridge.work.share.*` answer it. */
export type WorkShareSettings = {
  project: string;
  enabled: boolean;
  name: string;
  access: "passphrase" | "password";
  password?: string;
  expires: string;
  url?: string;
  publishedAt?: string;
  error?: string;
  folder: string;
};

type Answer = {
  share: WorkShareSettings;
  available: boolean;
  output?: string;
  passphrase?: string;
};

/**
 * A project's sharing settings (the board's head, Share): whether its
 * board is published read-only on the share site, the page's name, how
 * readers get in (the page's own passphrase or a named password), when it
 * expires, and Publish now. The first publish is the user's: after it, the
 * server publishes again a minute after the project's items change. A
 * passphrase made by a publish is shown here once and kept nowhere.
 */
export function WorkShareDialog({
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
  const [answer, setAnswer] = useState<Answer | null>(null);
  const [draft, setDraft] = useState<WorkShareSettings | null>(null);
  const [busy, setBusy] = useState<"save" | "publish" | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [passphrase, setPassphrase] = useState<string | null>(null);
  const firstRef = useRef<HTMLInputElement>(null);
  const onCloseEvent = useEffectEvent(onClose);

  useEffect(() => {
    if (!open || !project) return;
    let cancelled = false;
    setFailure(null);
    setPassphrase(null);
    workCall<Answer>("share.get", { project })
      .then((got) => {
        if (cancelled) return;
        setAnswer(got);
        setDraft(got.share);
      })
      .catch((cause: Error) => !cancelled && setFailure(cause.message));
    return () => {
      cancelled = true;
    };
  }, [open, project]);

  const ready = !!draft;
  useEffect(() => {
    if (!open || !ready) return;
    const cancelFocus = focusDialogElement(firstRef.current, {});
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onCloseEvent();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      cancelFocus();
      window.removeEventListener("keydown", onKey);
    };
  }, [open, ready]);

  if (!open || !project) return null;

  const share = answer?.share;
  const changed =
    !!draft &&
    !!share &&
    (draft.enabled !== share.enabled ||
      draft.name !== share.name ||
      draft.access !== share.access ||
      (draft.password ?? "") !== (share.password ?? "") ||
      draft.expires !== share.expires);

  const save = async () => {
    if (!draft) return null;
    setBusy("save");
    setFailure(null);
    try {
      const got = await workCall<Answer>("share.set", {
        project,
        enabled: draft.enabled,
        name: draft.name,
        access: draft.access,
        password: draft.access === "password" ? (draft.password ?? "") : null,
        expires: draft.expires,
      });
      setAnswer(got);
      setDraft(got.share);
      return got;
    } catch (cause) {
      setFailure((cause as Error).message);
      return null;
    } finally {
      setBusy(null);
    }
  };

  const publish = async () => {
    if (changed && !(await save())) return;
    setBusy("publish");
    setFailure(null);
    try {
      // Rendering a large board and sending it take a while.
      const got = await workCall<Answer>(
        "share.publish",
        { project },
        PUBLISH_TIMEOUT_MS,
      );
      setAnswer(got);
      setDraft(got.share);
      setPassphrase(got.passphrase ?? null);
    } catch (cause) {
      setFailure((cause as Error).message);
    } finally {
      setBusy(null);
    }
  };

  const set = (change: Partial<WorkShareSettings>) =>
    setDraft((current) => (current ? { ...current, ...change } : current));

  return (
    <div className="modal-backdrop" onMouseDown={onClose}>
      <form
        className="modal compact-modal work-share-dialog"
        role="dialog"
        aria-modal="true"
        aria-label={`Share ${projectName}`}
        aria-busy={!!busy}
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="modal-head">
          <h2>Share {projectName}</h2>
          <CloseButton onClick={onClose} />
        </div>
        {!draft ? (
          <p className="work-share-note">{failure ?? "Reading…"}</p>
        ) : (
          <>
            <p className="work-share-note">
              The board, read-only, on the share site: an index by state and
              tag, a page per item with its threads. Session addresses, local
              paths and screenshots stay out; agents sign as “agent”.
            </p>
            <label className="form-field work-share-toggle">
              <input
                ref={firstRef}
                type="checkbox"
                checked={draft.enabled}
                disabled={!!busy}
                onChange={(e) => set({ enabled: e.currentTarget.checked })}
              />
              <span>Share this board</span>
            </label>
            <label className="form-field">
              <span>Page name</span>
              <input
                value={draft.name}
                disabled={!!busy}
                onChange={(e) => set({ name: e.currentTarget.value })}
                placeholder="gst2-board"
              />
            </label>
            <label className="form-field">
              <span>Access</span>
              <select
                value={draft.access}
                disabled={!!busy}
                onChange={(e) =>
                  set({
                    access: e.currentTarget
                      .value as WorkShareSettings["access"],
                  })
                }
              >
                <option value="passphrase">Its own passphrase</option>
                <option value="password">A named shared password</option>
              </select>
            </label>
            {draft.access === "password" ? (
              <label className="form-field">
                <span>Password name (share password new NAME)</span>
                <input
                  value={draft.password ?? ""}
                  disabled={!!busy}
                  onChange={(e) => set({ password: e.currentTarget.value })}
                  placeholder="collaborators"
                />
              </label>
            ) : null}
            <label className="form-field">
              <span>Expires (30d, 2027-03-01 or never)</span>
              <input
                value={draft.expires}
                disabled={!!busy}
                onChange={(e) => set({ expires: e.currentTarget.value })}
              />
            </label>
            <div className="work-share-status" role="status">
              {share?.url ? (
                <p>
                  Published at{" "}
                  <a href={share.url} target="_blank" rel="noreferrer noopener">
                    {share.url}
                  </a>
                  {share.publishedAt
                    ? `, last ${new Date(share.publishedAt).toLocaleString()}`
                    : ""}
                  . It is published again a minute after its items change.
                </p>
              ) : (
                <p>Not published yet: the first publish is yours.</p>
              )}
              {share?.error ? (
                <p className="work-share-error">Last publish: {share.error}</p>
              ) : null}
              {answer && !answer.available ? (
                <p className="work-share-error">
                  The share command is not installed on this machine.
                </p>
              ) : null}
              {passphrase ? (
                <p className="work-share-passphrase">
                  Passphrase: <code>{passphrase}</code>. Shown once: keep it in
                  your password manager.
                </p>
              ) : null}
              {failure ? <p className="work-share-error">{failure}</p> : null}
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
                disabled={!!busy || !draft.enabled || !answer?.available}
                onClick={() => void publish()}
              >
                {busy === "publish" ? "Publishing…" : "Publish now"}
              </button>
            </div>
          </>
        )}
      </form>
    </div>
  );
}

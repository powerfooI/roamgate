import { useEffect, useRef, useState } from "react";
import {
  canPreview,
  canPublish,
  changeLine,
  entries,
  type Day,
  failureText,
  formatMinutes,
  overwriteLine,
  type Preview,
  previewExpired,
  previewKey,
  previewWorkedMinutes,
  proposedIds,
  plural,
  sameChanges,
  type SubmitResult,
  submitHint,
  UNIT_MINUTES,
} from "../hoursModel";
import { TimeReportError, timeReport } from "../timeReportApi";

/** What the last press did, shown in place under the bar. */
type Outcome =
  | { kind: "publishing" }
  | { kind: "done"; result: SubmitResult; error: string | null }
  | { kind: "failed"; message: string }
  /** The tracker's entries moved since the rows shown: press again. */
  | { kind: "moved" };

/**
 * The Hours view's publish bar: the entries the day would write, previewed
 * in the background as the day changes, and one press that sends them.
 * The press is the confirmation: it accepts the proposed blocks, previews
 * again only when the shown preview expired, and submits with that
 * preview's token. A day whose entries would replace or delete ones already
 * in the tracker says so on the bar and on the button.
 */
export function HoursPublish({
  date,
  day,
  busy,
  tracker = "Olmo",
  acceptAll,
  onPublished,
}: {
  date: string;
  day: Day;
  /** A block operation runs: wait for it. */
  busy: boolean;
  tracker?: string;
  /** Accepts the given blocks and reads the day again. */
  acceptAll: (ids: readonly string[]) => Promise<Day | null>;
  /** Reads the day again after a publish. */
  onPublished: () => void;
}) {
  const [preview, setPreview] = useState<Preview | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [previewing, setPreviewing] = useState(false);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const request = useRef(0);
  const submitted = useRef<Preview | null>(null);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  useEffect(() => {
    setOutcome(null);
  }, [date]);

  const key = previewKey(day);
  const previewable = canPreview(day) && !day.refreshing;
  const fetchPreview = async (): Promise<Preview | null> => {
    const id = ++request.current;
    setPreviewing(true);
    try {
      const next = await timeReport<Preview>("submit-preview", { date });
      if (!alive.current || id !== request.current) return null;
      setPreview(next);
      setPreviewError(null);
      return next;
    } catch (failure) {
      if (alive.current && id === request.current) {
        setPreview(null);
        setPreviewError(failureText(failure as TimeReportError));
      }
      return null;
    } finally {
      if (alive.current && id === request.current) setPreviewing(false);
    }
  };
  // biome-ignore lint/correctness/useExhaustiveDependencies: on the day's blocks only
  useEffect(() => {
    if (busy || outcome?.kind === "publishing") return;
    if (!previewable) {
      request.current++;
      setPreview(null);
      setPreviewError(null);
      setPreviewing(false);
      return;
    }
    void fetchPreview();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, previewable, busy]);

  const publish = async () => {
    setOutcome({ kind: "publishing" });
    try {
      let shown = preview;
      let current = preview;
      const proposed = proposedIds(day);
      if (proposed.length) {
        const next = await acceptAll(proposed);
        if (!alive.current) return;
        if (
          !next ||
          next.date !== date ||
          !canPublish(next) ||
          proposedIds(next).length
        ) {
          setOutcome({
            kind: "failed",
            message:
              "Some blocks could not be accepted: they are marked on the day.",
          });
          return;
        }
        shown = null;
        current = null;
      }
      if (
        !current ||
        current === submitted.current ||
        previewExpired(current)
      ) {
        current = await fetchPreview();
        if (!alive.current) return;
        if (!current) {
          setOutcome({
            kind: "failed",
            message: "The entries to publish could not be prepared.",
          });
          return;
        }
        // Accepting proposals only confirms additions. Let the user see
        // any replacements or deletions before submitting them.
        if (
          (proposed.length && overwriteLine(current)) ||
          (shown && !sameChanges(shown, current))
        ) {
          setOutcome({ kind: "moved" });
          return;
        }
      }
      if (!current.changes.length) {
        setOutcome({ kind: "done", result: { results: [] }, error: null });
        return;
      }
      // A submit consumes the token even when the provider rejects it.
      submitted.current = current;
      const result = await timeReport<SubmitResult>("submit", {
        date,
        confirm_token: current.confirm_token,
        confirmed: true,
      });
      if (alive.current) setOutcome({ kind: "done", result, error: null });
    } catch (failure) {
      if (!alive.current) return;
      const partial =
        failure instanceof TimeReportError
          ? (failure.partial as SubmitResult | null)
          : null;
      setOutcome(
        partial?.results
          ? { kind: "done", result: partial, error: (failure as Error).message }
          : {
              kind: "failed",
              message: failureText(failure as TimeReportError),
            },
      );
    }
    if (alive.current) onPublished();
  };

  const proposed = proposedIds(day).length;
  const count = preview?.changes.length ?? 0;
  const overwrite = preview ? overwriteLine(preview, tracker) : null;
  const worked = preview ? previewWorkedMinutes(preview.changes, day) : null;
  const publishing = outcome?.kind === "publishing";
  const ready =
    canPublish(day) && !busy && !publishing && !previewing && !day.refreshing;
  const hint = submitHint(day);
  const label = publishing
    ? "Publishing..."
    : proposed
      ? `Accept ${plural(proposed, "block")} and publish`
      : overwrite
        ? `Publish and replace in ${tracker}`
        : `Publish ${entries(count)} to ${tracker}`;

  return (
    <div className="hours-publish" aria-label="Publish">
      {preview && count ? (
        <>
          <p className="hours-muted">
            {plural(count, "change")} | {formatMinutes(preview.total_minutes)}{" "}
            to report
            {proposed
              ? `, plus ${plural(proposed, "proposed block")} accepted when you publish`
              : ""}
          </p>
          {worked !== null && worked !== preview.total_minutes ? (
            <p className="hours-muted hours-worked-total">
              Worked {formatMinutes(worked)}, reported{" "}
              {formatMinutes(preview.total_minutes)}: each block is rounded up
              to whole {UNIT_MINUTES}-minute units.
            </p>
          ) : null}
          <ul className="hours-changes">
            {preview.changes.map((change, index) => (
              <li
                // biome-ignore lint/suspicious/noArrayIndexKey: changes have no id
                key={index}
              >
                <span
                  className={`hours-chip ${change.action === "delete" ? "is-red" : change.action === "update" ? "is-yellow" : "is-green"}`}
                >
                  {change.action}
                </span>{" "}
                {changeLine(change)}
              </li>
            ))}
          </ul>
          {preview.warnings?.length ? (
            <div className="hours-warn">
              {preview.warnings.map((warning) => (
                <p key={warning}>{warning}</p>
              ))}
            </div>
          ) : null}
        </>
      ) : null}
      {previewError ? (
        <p className="hours-error" role="alert">
          {previewError}
        </p>
      ) : null}
      {overwrite ? <p className="hours-overwrite">{overwrite}.</p> : null}
      <div className="hours-submitbar">
        <span className="hours-muted">
          {previewing && !preview ? "Preparing the entries..." : hint}
        </span>
        <button
          type="button"
          className="hours-btn is-primary"
          disabled={!ready || (!proposed && !count)}
          onClick={() => void publish()}
        >
          {label}
        </button>
      </div>
      {outcome?.kind === "failed" ? (
        <p className="hours-error" role="alert">
          {outcome.message}
        </p>
      ) : null}
      {outcome?.kind === "moved" ? (
        <p className="hours-warn" role="alert">
          The entries changed since they were shown: check them and publish
          again.
        </p>
      ) : null}
      {outcome?.kind === "done" ? (
        <div className="hours-published" role="status">
          <p>
            {outcome.error
              ? `Published in part: ${outcome.error}. What was written stays; publish again to send the rest.`
              : `Published to ${tracker}.`}
          </p>
          {outcome.result.results.some((entry) => !entry.ok) ? (
            <ul className="hours-changes">
              {outcome.result.results
                .filter((entry) => !entry.ok)
                .map((entry, index) => (
                  <li
                    // biome-ignore lint/suspicious/noArrayIndexKey: results have no id
                    key={index}
                  >
                    <span className="hours-chip is-red">failed</span>{" "}
                    {entry.block_id ?? ""}
                    {entry.error ? ` | ${entry.error}` : ""}
                  </li>
                ))}
            </ul>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

import { useState } from "react";
import { bridge } from "../api";
import {
  copyChangedSomething,
  copyFromHome,
  type HomeCopyReport,
  lastHomeCopy,
} from "../homeCopy";

/**
 * On a node's page: when it took the home page's browser state, and a
 * button to take it again, the home's values replacing this page's.
 */
export function HomeCopySettings({
  home = bridge.homeForPreferences(),
  copy = copyFromHome,
  reload = () => window.location.reload(),
}: {
  home?: string | null;
  copy?: typeof copyFromHome;
  reload?: () => void;
}) {
  const [last, setLast] = useState<HomeCopyReport | null>(() => lastHomeCopy());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  if (!home) return null;
  const copyAgain = async () => {
    setBusy(true);
    setError("");
    const report = await copy(home, true);
    setBusy(false);
    if (!report) {
      setError(
        "The desktop page did not answer: sign in there in this browser, then try again.",
      );
      return;
    }
    setLast(report);
    if (copyChangedSomething(report)) reload();
  };
  return (
    <div className="instance-name-settings">
      <p className="instance-name-scope">
        This page started from what the desktop page ({home}) kept in this
        browser: drafts, layout, tabs, recent items and view state.
      </p>
      <p className="instance-name-status" role="status">
        {last
          ? `Copied ${new Date(last.at).toLocaleString()}: ${
              last.copied.length + last.merged.length + last.replaced.length
            } settings and ${Object.values(last.databases).reduce(
              (sum, count) => sum + count,
              0,
            )} saved entries.`
          : "Not copied yet."}
      </p>
      {last ? <HomeCopyDetails report={last} /> : null}
      <button type="button" disabled={busy} onClick={() => void copyAgain()}>
        {busy ? "Copying..." : "Copy again from the desktop page"}
      </button>
      <p className="instance-name-hint">
        The desktop page's values replace this page's, then the page reloads.
      </p>
      {error ? <p role="alert">{error}</p> : null}
    </div>
  );
}

/** What the last copy took, kept and left, key by key. */
function HomeCopyDetails({ report }: { report: HomeCopyReport }) {
  const groups: Array<[string, string[]]> = [
    ["Copied", report.copied],
    ["Merged (entries this page lacked)", report.merged],
    ["Replaced", report.replaced],
    ["Kept this page's own", report.kept],
  ];
  return (
    <details className="instance-name-hint">
      <summary>What was copied</summary>
      {groups.map(([label, keys]) =>
        keys.length ? (
          <p key={label}>
            {label}: {keys.join(", ")}
          </p>
        ) : null,
      )}
      <p>
        Saved entries:{" "}
        {Object.entries(report.databases)
          .map(([name, count]) => `${name} ${count}`)
          .join(", ") || "none"}
      </p>
      {report.skipped.length ? (
        <ul>
          {report.skipped.map(([key, reason]) => (
            <li key={key}>
              Not copied, {key}: {reason}
            </li>
          ))}
        </ul>
      ) : null}
    </details>
  );
}

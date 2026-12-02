import { resetWords, warnLevel } from "../usageView";
import "./UsageMeter.css";

/** One usage window as a labelled meter: its bar in the warning colours
 * (80 %, 95 %), its percent and its reset. `compact` keeps it to one short
 * line (a menu row). */
export function UsageMeter({
  profile,
  label,
  utilization,
  resetsAt,
  compact = false,
  now,
}: {
  profile: string;
  label: string;
  utilization: number;
  resetsAt?: string;
  compact?: boolean;
  now?: Date;
}) {
  const level = warnLevel(utilization);
  const percent = Math.round(utilization);
  const reset = resetWords(resetsAt, now);
  return (
    <div
      className={`usage-meter${compact ? " is-compact" : ""}`}
      data-level={level}
    >
      <span className="usage-meter-label">{label}</span>
      <span
        className="usage-meter-bar"
        role="meter"
        aria-label={`${profile} ${label}`}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
        aria-valuetext={`${percent}% used${reset ? `, ${reset}` : ""}`}
      >
        <span
          style={{ width: `${Math.min(100, Math.max(0, utilization))}%` }}
        />
      </span>
      <span className="usage-meter-value">{percent}%</span>
      <span className="usage-meter-reset">{reset}</span>
    </div>
  );
}

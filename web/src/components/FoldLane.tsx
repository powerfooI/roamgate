import { ChevronDown, ChevronRight, Info } from "lucide-react";
import type { CSSProperties, ReactNode } from "react";

/**
 * A lane that folds (za): its title a button with a chevron and a count,
 * its content drawn only while unfolded. On a board (`.mr-reviews-board`)
 * a folded lane is a narrow column with its title read sideways. The Work
 * board's columns, the inbox's lanes of one's own work and its Merged /
 * closed section.
 */
export function FoldLane({
  title,
  count,
  folded,
  onToggle,
  className = "",
  data,
  style,
  before,
  note,
  children,
}: {
  title: string;
  count: number;
  folded: boolean;
  onToggle: () => void;
  /** More classes (" is-done"...), each with its leading space. */
  className?: string;
  /** data-* attributes of the lane. */
  data?: Record<`data-${string}`, string>;
  style?: CSSProperties;
  /** Drawn before the title (a column's own buttons). */
  before?: ReactNode;
  /** About the lane (how the Work board's items get done): a small info icon, the tooltip. */
  note?: string;
  children?: ReactNode;
}) {
  return (
    <div
      className={`mr-reviews-lane${className}${folded ? " is-folded" : ""}`}
      role="group"
      aria-label={title}
      {...data}
      {...(style ? { style } : {})}
    >
      {before}
      <button
        type="button"
        className="mr-reviews-lane-title"
        aria-expanded={!folded}
        title={`${folded ? "Expand" : "Fold"} ${title} (za)${note ? `\n${note}` : ""}`}
        aria-description={note}
        onClick={onToggle}
      >
        {folded ? <ChevronRight size={13} /> : <ChevronDown size={13} />}
        {title}
        <span>{count}</span>
        {note ? (
          <Info size={11} className="mr-reviews-lane-note" aria-hidden="true" />
        ) : null}
      </button>
      {folded ? null : children}
    </div>
  );
}

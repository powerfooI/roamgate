import { ChevronDown, ChevronLeft, ChevronRight, Plus } from "lucide-react";
import {
  createContext,
  type ReactNode,
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  WORK_STATE_TITLE,
  WORK_STATES,
  type WorkItem,
  type WorkState,
} from "../../../shared/work";
import {
  needCandidates,
  type WorkLane,
  type WorkNeedArrow,
  type WorkRelationMap,
  relationsOf,
  stepShares,
} from "../workRelations";
import "./WorkRelations.css";

/**
 * What the cards need to draw an item's relations: the board's relations
 * and items, how to open one, and which features show their steps.
 */
export type WorkRelationsView = {
  relations: WorkRelationMap;
  byId: ReadonlyMap<string, WorkItem>;
  /** Opens an item's detail; `walk`: the list a swipe goes along. */
  open: (id: string, walk?: readonly string[]) => void;
  /** The features whose steps are unfolded in their card. */
  stepsOpen: ReadonlySet<string>;
  toggleSteps: (id: string) => void;
};

export const WorkRelationsContext = createContext<WorkRelationsView | null>(
  null,
);

export function useWorkRelationsView(): WorkRelationsView | null {
  return useContext(WorkRelationsContext);
}

function itemsOf(
  view: WorkRelationsView,
  ids: readonly string[] | undefined,
): WorkItem[] {
  return (ids ?? []).flatMap((id) => {
    const found = view.byId.get(id);
    return found ? [found] : [];
  });
}

/** A state's dot, colored as its column. */
export function WorkStateDot({ state }: { state: WorkState }) {
  return (
    <span
      className={`work-state-dot is-${state}`}
      title={WORK_STATE_TITLE[state]}
      aria-hidden="true"
    />
  );
}

/**
 * A feature's progress: a bar of its steps by state, "2/5 done", "1 for
 * you" while a step waits on the user, and "-> 2 need this".
 */
export function WorkProgress({
  item,
  view,
}: {
  item: WorkItem;
  view: WorkRelationsView;
}) {
  const rel = relationsOf(view.relations, item.id);
  const steps = itemsOf(view, rel.steps);
  const needers = rel.neededBy?.length ?? 0;
  if (!steps.length && !needers) return null;
  return (
    <span className="work-progress">
      {steps.length ? (
        <span
          className="work-progress-bar"
          role="progressbar"
          aria-label="Steps done"
          aria-valuemin={0}
          aria-valuemax={steps.length}
          aria-valuenow={rel.stepsDone ?? 0}
        >
          {stepShares(steps).map((share) => (
            <i
              key={share.state}
              className={`is-${share.state}`}
              style={{ width: `${(share.count / steps.length) * 100}%` }}
            />
          ))}
        </span>
      ) : null}
      <span className="work-progress-meta">
        {steps.length ? (
          <span className="work-progress-count">
            {rel.stepsDone ?? 0}/{steps.length} done
          </span>
        ) : null}
        {rel.stepsForYou ? (
          <span
            className="mr-reviews-chip is-wait work-steps-you"
            title="Steps of it wait on you"
          >
            {rel.stepsForYou} for you
          </span>
        ) : null}
        {needers ? (
          <span
            className="work-needed-by"
            title={itemsOf(view, rel.neededBy)
              .map((each) => `Needed by "${each.title}"`)
              .join("\n")}
          >
            {"→"} {needers} need{needers === 1 ? "s" : ""} this
          </span>
        ) : null}
      </span>
    </span>
  );
}

/** An item named on a card's line: a button that opens it. */
function ItemName({ item, view }: { item: WorkItem; view: WorkRelationsView }) {
  return (
    <button
      type="button"
      className="work-relation-name"
      title={`Open "${item.title}"`}
      onClick={(event) => {
        event.stopPropagation();
        view.open(item.id);
      }}
    >
      {item.title}
    </button>
  );
}

/**
 * A card's relation lines: its progress (a feature), "↳ feature" for each
 * item it is part of, "← needs A (doing)" for each item it needs (a quiet
 * ✓ once that is done), and its steps folded (`fold`), opened in place.
 */
export function WorkCardRelations({
  item,
  fold = true,
  besides,
}: {
  item: WorkItem;
  /** Its steps folded under it (the Nested view's card). */
  fold?: boolean;
  /** The item whose section shows it: its relation to it goes unsaid. */
  besides?: string;
}) {
  const view = useWorkRelationsView();
  if (!view) return null;
  const rel = relationsOf(view.relations, item.id);
  const other = (each: WorkItem) => each.id !== besides;
  const features = itemsOf(view, rel.partOf).filter(other);
  const needs = itemsOf(view, rel.needs).filter(other);
  const steps = fold ? itemsOf(view, rel.steps) : [];
  const unfolded = view.stepsOpen.has(item.id);
  if (
    !features.length &&
    !needs.length &&
    !rel.steps?.length &&
    !rel.neededBy?.filter((id) => id !== besides).length
  )
    return null;
  return (
    <span className="work-relations">
      <WorkProgress item={item} view={view} />
      {features.length ? (
        <span className="work-relation-line work-part-of">
          <span aria-hidden="true">{"↳"}</span>
          <span className="sr-only">Part of</span>
          {features.map((feature, index) => (
            <span key={feature.id} className="work-relation-each">
              {index ? <span aria-hidden="true"> · </span> : null}
              <ItemName item={feature} view={view} />
            </span>
          ))}
        </span>
      ) : null}
      {needs.map((needed) =>
        needed.state === "done" ? (
          <span
            key={needed.id}
            className="work-relation-line work-needs is-met"
          >
            <span aria-hidden="true">{"✓"}</span> needed{" "}
            <ItemName item={needed} view={view} /> (done)
          </span>
        ) : (
          <span key={needed.id} className="work-relation-line work-needs">
            <span aria-hidden="true">{"←"}</span> needs{" "}
            <ItemName item={needed} view={view} />{" "}
            <span className={`work-relation-state is-${needed.state}`}>
              ({WORK_STATE_TITLE[needed.state].toLowerCase()})
            </span>
          </span>
        ),
      )}
      {steps.length ? (
        <>
          <button
            type="button"
            className="work-steps-toggle"
            aria-expanded={unfolded}
            onClick={(event) => {
              event.stopPropagation();
              view.toggleSteps(item.id);
            }}
          >
            {unfolded ? (
              <ChevronDown size={12} aria-hidden="true" />
            ) : (
              <ChevronRight size={12} aria-hidden="true" />
            )}
            {steps.length} step{steps.length === 1 ? "" : "s"}
          </button>
          {unfolded ? (
            <span className="work-steps" role="list">
              {[
                ...steps.filter((step) => step.state !== "done"),
                ...steps.filter((step) => step.state === "done"),
              ].map((step, _, all) => (
                <button
                  key={step.id}
                  type="button"
                  role="listitem"
                  className={`work-step-row is-${step.state}`}
                  data-work-step={step.id}
                  title={`Open "${step.title}"`}
                  onClick={(event) => {
                    event.stopPropagation();
                    view.open(
                      step.id,
                      all.map((each) => each.id),
                    );
                  }}
                >
                  <WorkStateDot state={step.state} />
                  <span className="work-step-title">{step.title}</span>
                  <small>{WORK_STATE_TITLE[step.state]}</small>
                </button>
              ))}
            </span>
          ) : null}
        </>
      ) : null}
    </span>
  );
}

/** Whether an item waits on another not done yet: its card's mark. */
export function workBlocked(
  view: WorkRelationsView | null,
  item: WorkItem,
): boolean {
  return !!view && item.state !== "done"
    ? (relationsOf(view.relations, item.id).needsOpen ?? 0) > 0
    : false;
}

/**
 * The detail's relations: Steps (part of this, + Add a step), Needs (+
 * Needs...), Needed by, and Part of when it is a step; each row drawn as
 * the list draws its cards (`row`), its link removed by its own button.
 */
export function WorkRelationSections({
  item,
  items,
  row,
  onAddStep,
  onNeed,
  onUnlink,
}: {
  item: WorkItem;
  /** The board's items: what "Needs..." offers. */
  items: readonly WorkItem[];
  /**
   * A row: the list's card, with Remove when `remove` is given; `feature`:
   * a step, ordered among that feature's steps.
   */
  row: (
    each: WorkItem,
    options: {
      walk: readonly string[];
      remove?: RemoveAction;
      feature?: string;
    },
  ) => ReactNode;
  onAddStep: () => void;
  onNeed: (needed: WorkItem) => void;
  /** Removes a relation: `from` drops its link of `kind` to `to`. */
  onUnlink: (from: string, kind: "part" | "item", to: string) => void;
}) {
  const view = useWorkRelationsView();
  const [picking, setPicking] = useState(false);
  if (!view) return null;
  const rel = relationsOf(view.relations, item.id);
  // The steps in the user's order, the done ones last.
  const steps = itemsOf(view, rel.steps);
  const ordered = [
    ...steps.filter((step) => step.state !== "done"),
    ...steps.filter((step) => step.state === "done"),
  ];
  const needs = itemsOf(view, rel.needs);
  const neededBy = itemsOf(view, rel.neededBy);
  const partOf = itemsOf(view, rel.partOf);
  const list = (
    rows: WorkItem[],
    remove: (each: WorkItem) => RemoveAction,
    feature?: string,
  ) => {
    const walk = rows.map((each) => each.id);
    return (
      <ul
        className="assistant-task-list work-relation-list"
        // A feature's steps: dragged up and down, the user's order.
        {...(feature ? { "data-work-order": feature } : {})}
      >
        {rows.map((each) =>
          row(each, {
            walk,
            remove: remove(each),
            ...(feature ? { feature } : {}),
          }),
        )}
      </ul>
    );
  };
  return (
    <div className="work-relation-sections">
      {partOf.length ? (
        <section aria-label="Part of">
          <h4 className="work-relation-heading">Part of</h4>
          {list(partOf, (feature) => ({
            label: `No longer a step of "${feature.title}"`,
            run: () => onUnlink(item.id, "part", feature.id),
          }))}
        </section>
      ) : null}
      <section aria-label="Steps">
        <h4 className="work-relation-heading">
          Steps
          {steps.length ? (
            <span className="work-relation-sub">
              · part of this · {rel.stepsDone ?? 0}/{steps.length} done
            </span>
          ) : null}
        </h4>
        {ordered.length
          ? list(
              ordered,
              (step) => ({
                label: `"${step.title}" is no longer a step of this`,
                run: () => onUnlink(step.id, "part", item.id),
              }),
              item.id,
            )
          : null}
        <button
          type="button"
          className="ghost work-relation-add"
          onClick={onAddStep}
        >
          <Plus size={12} aria-hidden="true" /> Add a step
        </button>
      </section>
      <section aria-label="Needs">
        <h4 className="work-relation-heading">Needs</h4>
        {needs.length
          ? list(needs, (needed) => ({
              label: `No longer needs "${needed.title}"`,
              run: () => onUnlink(item.id, "item", needed.id),
            }))
          : null}
        {picking ? (
          <NeedPicker
            item={item}
            items={items}
            onPick={(needed) => {
              setPicking(false);
              onNeed(needed);
            }}
            onClose={() => setPicking(false)}
          />
        ) : (
          <button
            type="button"
            className="ghost work-relation-add"
            onClick={() => setPicking(true)}
          >
            <Plus size={12} aria-hidden="true" /> Needs…
          </button>
        )}
      </section>
      {neededBy.length ? (
        <section aria-label="Needed by">
          <h4 className="work-relation-heading">Needed by</h4>
          {list(neededBy, (needer) => ({
            label: `"${needer.title}" no longer needs this`,
            run: () => onUnlink(needer.id, "item", item.id),
          }))}
        </section>
      ) : null}
    </div>
  );
}

export type RemoveAction = { label: string; run: () => void };

/** "Needs...": the board's other items, found by their words. */
function NeedPicker({
  item,
  items,
  onPick,
  onClose,
}: {
  item: WorkItem;
  items: readonly WorkItem[];
  onPick: (needed: WorkItem) => void;
  onClose: () => void;
}) {
  const [words, setWords] = useState("");
  const [at, setAt] = useState(0);
  const found = useMemo(
    () => needCandidates(items, item, words),
    [items, item, words],
  );
  return (
    <div className="work-need-picker">
      <input
        // biome-ignore lint/a11y/noAutofocus: opened by its button
        autoFocus
        aria-label="The item it needs"
        placeholder="The item it needs: its title or id"
        value={words}
        onChange={(event) => {
          setWords(event.target.value);
          setAt(0);
        }}
        onKeyDown={(event) => {
          event.stopPropagation();
          if (event.key === "Escape") onClose();
          else if (event.key === "ArrowDown")
            setAt((now) => Math.min(found.length - 1, now + 1));
          else if (event.key === "ArrowUp")
            setAt((now) => Math.max(0, now - 1));
          else if (event.key === "Enter") {
            event.preventDefault();
            const chosen = found[at];
            if (chosen) onPick(chosen);
          } else return;
        }}
      />
      <ul className="work-need-choices">
        {found.map((each, index) => (
          <li key={each.id}>
            <button
              type="button"
              className={index === at ? "is-active" : undefined}
              onClick={() => onPick(each)}
            >
              <WorkStateDot state={each.state} />
              <span>{each.title}</span>
              <small>{WORK_STATE_TITLE[each.state]}</small>
            </button>
          </li>
        ))}
        {!found.length ? (
          <li className="work-need-none">No other item matches</li>
        ) : null}
      </ul>
      <button type="button" className="ghost" onClick={onClose}>
        Cancel
      </button>
    </div>
  );
}

/**
 * The By feature view: a row per feature, its steps across the state
 * columns, "Other" last. On a phone (`paged`), one feature at a time,
 * swiped sideways, its steps grouped by state.
 */
export function WorkLanes({
  lanes,
  paged,
  card,
}: {
  lanes: readonly WorkLane[];
  paged: boolean;
  card: (
    item: WorkItem,
    options: {
      dimmed: boolean;
      walk: readonly string[];
      besides?: string;
      feature?: string;
    },
  ) => ReactNode;
}) {
  const view = useWorkRelationsView();
  const pages = useRef<HTMLDivElement>(null);
  const [page, setPage] = useState(0);
  if (!view) return null;
  const head = (lane: WorkLane) =>
    lane.feature ? (
      <div className="work-lane-feature">
        <button
          type="button"
          className="work-lane-title"
          data-work-lane={lane.feature.id}
          onClick={() => view.open(lane.feature!.id)}
        >
          <WorkStateDot state={lane.feature.state} />
          <strong>{lane.feature.title}</strong>
        </button>
        <span className={`assistant-task-state is-${lane.feature.state}`}>
          {WORK_STATE_TITLE[lane.feature.state]}
        </span>
        <WorkCardRelations item={lane.feature} fold={false} />
      </div>
    ) : (
      <div className="work-lane-feature is-other">
        <strong>Other</strong>
        <small>Neither a feature nor one of its steps</small>
      </div>
    );
  const walkOf = (lane: WorkLane) =>
    WORK_STATES.flatMap((state) => lane.byState[state].map((each) => each.id));
  if (paged) {
    const go = (to: number) => {
      const element = pages.current;
      if (!element) return;
      const next = Math.max(0, Math.min(lanes.length - 1, to));
      element.scrollTo({
        left: next * element.clientWidth,
        behavior: "smooth",
      });
      setPage(next);
    };
    return (
      <div className="work-lanes is-paged">
        <div className="work-lanes-pager">
          <button
            type="button"
            className="assistant-icon-button"
            aria-label="Previous feature"
            disabled={page <= 0}
            onClick={() => go(page - 1)}
          >
            <ChevronLeft size={14} />
          </button>
          <span role="status">
            {lanes.length ? page + 1 : 0} / {lanes.length}
          </span>
          <button
            type="button"
            className="assistant-icon-button"
            aria-label="Next feature"
            disabled={page >= lanes.length - 1}
            onClick={() => go(page + 1)}
          >
            <ChevronRight size={14} />
          </button>
        </div>
        <div
          className="work-lane-pages"
          ref={pages}
          onScroll={(event) => {
            const element = event.currentTarget;
            if (!element.clientWidth) return;
            setPage(Math.round(element.scrollLeft / element.clientWidth));
          }}
        >
          {lanes.map((lane) => {
            const walk = walkOf(lane);
            return (
              <section
                key={lane.feature?.id ?? "other"}
                className="work-lane-page"
                aria-label={lane.feature ? lane.feature.title : "Other"}
              >
                {head(lane)}
                {WORK_STATES.map((state) =>
                  lane.byState[state].length ? (
                    <div key={state} className={`work-lane-group is-${state}`}>
                      <h4 className="work-relation-heading">
                        {WORK_STATE_TITLE[state]}
                      </h4>
                      <ul
                        className="assistant-task-list"
                        {...(lane.feature
                          ? { "data-work-order": lane.feature.id }
                          : state === "done"
                            ? {}
                            : { "data-work-order": "" })}
                      >
                        {lane.byState[state].map((each) =>
                          card(each, {
                            dimmed: !!lane.feature && state === "done",
                            ...(lane.feature
                              ? {
                                  besides: lane.feature.id,
                                  feature: lane.feature.id,
                                }
                              : {}),
                            walk,
                          }),
                        )}
                      </ul>
                    </div>
                  ) : null,
                )}
              </section>
            );
          })}
        </div>
      </div>
    );
  }
  return (
    <div className="work-lanes" role="table" aria-label="By feature">
      <div className="work-lane is-head" role="row">
        <div role="columnheader">Feature</div>
        {WORK_STATES.map((state) => (
          <div
            key={state}
            role="columnheader"
            className={`work-lane-state is-${state}`}
          >
            {WORK_STATE_TITLE[state]}
          </div>
        ))}
      </div>
      {lanes.map((lane) => {
        const walk = walkOf(lane);
        return (
          <div
            key={lane.feature?.id ?? "other"}
            className="work-lane"
            role="row"
          >
            <div role="rowheader">{head(lane)}</div>
            {WORK_STATES.map((state) => (
              <div
                key={state}
                role="cell"
                data-work-column={state}
                className={`work-lane-cell is-${state}`}
              >
                <ul
                  className="assistant-task-list"
                  // The user's order: a feature's steps among themselves,
                  // Other's as the columns' (Done keeps its own).
                  {...(lane.feature
                    ? { "data-work-order": lane.feature.id }
                    : state === "done"
                      ? {}
                      : { "data-work-order": "" })}
                >
                  {lane.byState[state].map((each) =>
                    card(each, {
                      dimmed: !!lane.feature && state === "done",
                      ...(lane.feature
                        ? { besides: lane.feature.id, feature: lane.feature.id }
                        : {}),
                      walk,
                    }),
                  )}
                </ul>
              </div>
            ))}
          </div>
        );
      })}
    </div>
  );
}

type Drawn = {
  key: string;
  d: string;
  from: string;
  to: string;
  done: boolean;
};

/** The element an item is drawn as: its card, else its folded step row. */
function anchorOf(container: HTMLElement, id: string): HTMLElement | null {
  const candidates = [
    ...container.querySelectorAll<HTMLElement>(
      `[data-work-item="${CSS.escape(id)}"], [data-work-step="${CSS.escape(id)}"], [data-work-lane="${CSS.escape(id)}"]`,
    ),
  ];
  return (
    candidates.find(
      (each) => each.getClientRects().length > 0 && onItsPage(each),
    ) ?? null
  );
}

/**
 * A phone's By feature shows one feature at a time: a card on another
 * page is not drawn, nor its arrows.
 */
function onItsPage(element: HTMLElement): boolean {
  const pages = element.closest<HTMLElement>(".work-lane-pages");
  if (!pages) return true;
  const box = pages.getBoundingClientRect();
  const at = element.getBoundingClientRect();
  return at.right > box.left + 1 && at.left < box.right - 1;
}

/**
 * Show links: the Needs arrows between the cards of `container`, dashed,
 * from the item needed to the one that needs it; with a card hovered,
 * only its own links stand out. Drawn again as the board scrolls or
 * changes size.
 */
export function WorkNeedArrows({
  container,
  arrows,
  hovered,
}: {
  container: HTMLElement | null;
  arrows: readonly WorkNeedArrow[];
  hovered: string | null;
}) {
  const [drawn, setDrawn] = useState<{
    width: number;
    height: number;
    paths: Drawn[];
  }>({ width: 0, height: 0, paths: [] });
  useLayoutEffect(() => {
    if (!container) return;
    let frame = 0;
    const measure = () => {
      frame = 0;
      const box = container.getBoundingClientRect();
      const x0 = box.left - container.scrollLeft;
      const y0 = box.top - container.scrollTop;
      const paths: Drawn[] = [];
      for (const arrow of arrows) {
        const from = anchorOf(container, arrow.from);
        const to = anchorOf(container, arrow.to);
        if (!from || !to || from === to) continue;
        const a = from.getBoundingClientRect();
        const b = to.getBoundingClientRect();
        const ay = a.top + a.height / 2 - y0;
        const by = b.top + b.height / 2 - y0;
        let d: string;
        if (b.left >= a.right - 4) {
          const ax = a.right - x0;
          const bx = b.left - x0;
          const bend = Math.max(24, (bx - ax) / 2);
          d = `M${ax},${ay} C${ax + bend},${ay} ${bx - bend},${by} ${bx},${by}`;
        } else if (a.left >= b.right - 4) {
          const ax = a.left - x0;
          const bx = b.right - x0;
          const bend = Math.max(24, (ax - bx) / 2);
          d = `M${ax},${ay} C${ax - bend},${ay} ${bx + bend},${by} ${bx},${by}`;
        } else {
          // The same column: around its left edge, else its right one (a
          // phone's one column).
          const left = Math.min(a.left, b.left) - x0;
          if (left >= 24) {
            const side = left - 18;
            d = `M${a.left - x0},${ay} C${side},${ay} ${side},${by} ${b.left - x0},${by}`;
          } else {
            const right = Math.max(a.right, b.right) - x0;
            // No room beside the cards: inside their right edge.
            const side =
              container.clientWidth - right >= 24 ? right + 18 : right - 18;
            d = `M${a.right - x0},${ay} C${side},${ay} ${side},${by} ${b.right - x0},${by}`;
          }
        }
        paths.push({
          key: `${arrow.from}>${arrow.to}`,
          d,
          from: arrow.from,
          to: arrow.to,
          done: arrow.done,
        });
      }
      const next = {
        width: container.scrollWidth,
        height: container.scrollHeight,
        paths,
      };
      // Drawn again only when it moved: the arrows' own change is seen too.
      setDrawn((current) =>
        JSON.stringify(current) === JSON.stringify(next) ? current : next,
      );
    };
    const later = () => {
      if (!frame) frame = requestAnimationFrame(measure);
    };
    measure();
    container.addEventListener("scroll", later, true);
    window.addEventListener("resize", later);
    const observer =
      typeof ResizeObserver === "undefined" ? null : new ResizeObserver(later);
    observer?.observe(container);
    // Cards added, moved or unfolded (another view, steps opened).
    const changes =
      typeof MutationObserver === "undefined"
        ? null
        : new MutationObserver((records) => {
            if (
              records.some(
                (record) =>
                  !(record.target as Element).closest?.(".work-need-arrows"),
              )
            )
              later();
          });
    changes?.observe(container, { childList: true, subtree: true });
    return () => {
      if (frame) cancelAnimationFrame(frame);
      container.removeEventListener("scroll", later, true);
      window.removeEventListener("resize", later);
      observer?.disconnect();
      changes?.disconnect();
    };
  }, [container, arrows]);
  if (!drawn.paths.length) return null;
  return (
    <svg
      className={`work-need-arrows${hovered ? " is-hovering" : ""}`}
      width={drawn.width}
      height={drawn.height}
      aria-hidden="true"
    >
      <defs>
        <marker
          id="work-need-head"
          markerWidth="8"
          markerHeight="8"
          refX="6"
          refY="4"
          orient="auto"
        >
          <path d="M0,0 L8,4 L0,8 z" className="work-need-head" />
        </marker>
      </defs>
      {drawn.paths.map((path) => (
        <path
          key={path.key}
          data-work-arrow={path.key}
          d={path.d}
          className={`work-need-arrow${path.done ? " is-met" : ""}${
            hovered && (path.from === hovered || path.to === hovered)
              ? " is-hot"
              : ""
          }`}
          markerEnd="url(#work-need-head)"
        />
      ))}
    </svg>
  );
}

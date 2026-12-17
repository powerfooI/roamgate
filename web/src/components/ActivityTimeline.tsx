import {
  Activity,
  CalendarDays,
  CirclePause,
  ChevronLeft,
  ChevronRight,
} from "lucide-react";
import {
  type CSSProperties,
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import type {
  ActivityInspectorRequest,
  ActivityView,
} from "../activityTimelineOpen";
import { bridge } from "../api";
import {
  type AgentLane,
  attentionTimes,
  addDays,
  type AxisWindow,
  axisWindow,
  colorFor,
  formatClock,
  formatDate,
  formatDuration,
  type GroupBy,
  jumpTarget,
  localMidnight,
  place,
  REFRESH_MS,
  SOURCE_LABELS,
  STATE_LABELS,
  type SubjectGroup,
  storedGroupBy,
  storeGroupBy,
  subjectGroups,
  type Timeline,
  type TimelineDay,
  type TimelineReply,
  type TimelineWorkspace,
  workspaceColor,
  type WorkspaceRow,
  workspaceRows,
} from "../activityTimelineModel";
import { store } from "../store";
import { useSystemBack } from "../systemBack";
import {
  InspectorHeaderControls,
  InspectorOverflowRow,
} from "./inspectorHeaderSlot";
import { CloseButton } from "./CloseButton";
import {
  loadProjectMappings,
  ProjectMappingEditor,
  type ProjectMappings,
} from "./ProjectMapping";
import { allocationLabel, mappingFor, timeReport } from "../timeReportApi";
import { HoursView } from "./HoursView";
import { PanelHeading } from "./PanelHeading";
import { PanelEmptyState } from "./PanelEmptyState";
import { TimelineZoomBar } from "./TimelineZoomBar";
import { ticksFor, useTimelineZoom, useWidth } from "./useTimelineZoom";
import {
  clampRange,
  fitRange,
  MIN_ZOOM_MINUTES,
  type Range,
  rangeTicks,
  tickStep,
} from "../timelineZoom";
import "./PanelDialog.css";
import "./ActivityTimeline.css";

type Tip = { x: number; y: number; title: string; lines: string[] };

const MINUTE = 60_000;

/** The workspace (or its subject) whose project is being corrected. */
type Editing = {
  workspace: TimelineWorkspace;
  scope: "workspace" | "subject";
};

type Load =
  | { state: "loading" }
  | { state: "error"; message: string }
  | { state: "off" }
  | { state: "ready"; timeline: Timeline };

function spanLines(
  span: { start: string; end: string | null; open?: boolean },
  now: number,
): string {
  const start = Date.parse(span.start);
  const end = span.end === null ? now : Date.parse(span.end);
  const until = span.open || span.end === null ? "now" : formatClock(end);
  return `${formatClock(start)} to ${until} · ${formatDuration(end - start)}`;
}

/** The day's attention, idle time, agent states and totals, per workspace. */
export function ActivityTimeline({
  onClose,
  request,
  standalone,
}: {
  onClose: () => void;
  request?: ActivityInspectorRequest;
  standalone?: boolean;
}) {
  const [view, setView] = useState<ActivityView>(request?.view ?? "timeline");
  const lastRequest = useRef(request);
  useEffect(() => {
    if (request && request !== lastRequest.current) setView(request.view);
    lastRequest.current = request;
  }, [request]);
  // Each view's zoom, while the timeline is open: Workspaces and Subjects
  // share theirs (from the day's start), Hours has its own (minutes).
  const [timelineZoom, setTimelineZoom] = useState<Range | null>(null);
  const [hoursZoom, setHoursZoom] = useState<Range | null>(null);
  const [hoursAvailable, setHoursAvailable] = useState(false);
  useEffect(() => {
    timeReport<{ ok: boolean }>("health").then(
      (health) => setHoursAvailable(health.ok),
      () => {
        setHoursAvailable(false);
        setView("timeline");
      },
    );
  }, []);
  // null: today, as the bridge's day start defines it.
  const [date, setDate] = useState<string | null>(null);
  const [today, setToday] = useState<string | null>(null);
  const [load, setLoad] = useState<Load>({ state: "loading" });
  const [tip, setTip] = useState<Tip | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const [groupBy, setGroupBy] = useState<GroupBy>(() =>
    storedGroupBy(typeof localStorage === "undefined" ? null : localStorage),
  );
  const chooseGroupBy = (value: GroupBy) => {
    setGroupBy(value);
    storeGroupBy(
      typeof localStorage === "undefined" ? null : localStorage,
      value,
    );
  };
  const panelRef = useRef<HTMLElement>(null);
  const [projects, setProjects] = useState<ProjectMappings | null>(null);
  const [editing, setEditing] = useState<Editing | null>(null);
  useSystemBack(!!standalone, onClose, "panel");
  useSystemBack(!!editing, () => setEditing(null), "popup");
  const reloadProjects = useCallback(() => {
    loadProjectMappings().then(setProjects, () => setProjects(null));
  }, []);
  useEffect(reloadProjects, [reloadProjects]);
  const loadSequence = useRef(0);
  const showsToday = date === null || date === today;

  const refresh = useCallback(async () => {
    const id = ++loadSequence.current;
    try {
      const reply: TimelineReply = await bridge.call(
        "bridge.activity.timeline",
        date === null ? {} : { from: date, to: date },
      );
      if (id !== loadSequence.current) return;
      setNow(Date.now());
      if (!reply.recording) {
        setLoad({ state: "off" });
        return;
      }
      if (date === null) setToday(reply.days[0]?.date ?? null);
      setLoad({ state: "ready", timeline: reply });
    } catch (error) {
      if (id !== loadSequence.current) return;
      setLoad({ state: "error", message: (error as Error).message });
    }
  }, [date]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  // Today keeps up with what happens.
  useEffect(() => {
    if (!showsToday) return;
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") void refresh();
    }, REFRESH_MS);
    const onVisible = () => {
      if (document.visibilityState === "visible") void refresh();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [refresh, showsToday]);

  useEffect(() => {
    if (standalone) panelRef.current?.focus({ preventScroll: true });
  }, [standalone]);

  const shown = load.state === "ready" ? (load.timeline.days[0] ?? null) : null;
  const current = date ?? today;
  const go = (offset: number) => {
    if (!current) return;
    const next = addDays(current, offset);
    setTip(null);
    setLoad({ state: "loading" });
    setDate(today && next >= today ? null : next);
  };

  const showTip: ShowTip = (point, title, lines) => {
    setTip({ x: point.clientX, y: point.clientY, title, lines });
  };

  const jump = (workspace: TimelineWorkspace) => {
    const state = store.get();
    const target = jumpTarget(
      workspace,
      state.activeConnectionId,
      state.workspaces,
    );
    if (!target) return;
    onClose();
    void store.jumpToConnectionWorkspace(workspace.connection_id, target);
  };

  return (
    <section
      ref={panelRef}
      className="activity-timeline"
      tabIndex={-1}
      aria-label="Activity timeline"
      onKeyDown={(event) => {
        if (
          event.key !== "Escape" ||
          event.nativeEvent.isComposing ||
          event.defaultPrevented
        )
          return;
        event.stopPropagation();
        if (editing) setEditing(null);
        else if (tip) setTip(null);
        else if (
          !(event.target as Element).closest(
            "input:not([type=radio]), select, textarea",
          )
        )
          onClose();
      }}
      onPointerDown={(event) => {
        if (!(event.target as HTMLElement).closest(".activity-band"))
          setTip(null);
      }}
      onPointerLeave={(event) => {
        if (event.pointerType === "mouse") setTip(null);
      }}
    >
      <header className="activity-timeline-head">
        <PanelHeading
          icon={Activity}
          title="Activity timeline"
          subtitle={
            load.state !== "off" && (current ? formatDate(current) : "Today")
          }
        />
        {load.state !== "off" && (
          <>
            <InspectorHeaderControls
              className="activity-head-slot"
              label="Activity date"
              fallback={(controls) => controls}
            >
              <InspectorOverflowRow
                className="activity-day-controls"
                moreClassName="activity-day-more"
              >
                <button
                  type="button"
                  data-overflow-keep
                  className="activity-timeline-nav-button"
                  aria-label="Previous day"
                  title="Previous day"
                  disabled={!current}
                  onClick={() => go(-1)}
                >
                  <ChevronLeft size={16} aria-hidden="true" />
                </button>
                <button
                  type="button"
                  data-overflow-keep
                  className="activity-timeline-nav-button"
                  aria-label="Next day"
                  title="Next day"
                  disabled={showsToday}
                  onClick={() => go(1)}
                >
                  <ChevronRight size={16} aria-hidden="true" />
                </button>
                <button
                  type="button"
                  data-overflow-keep
                  className="activity-timeline-today"
                  disabled={showsToday}
                  onClick={() => {
                    setTip(null);
                    setLoad({ state: "loading" });
                    setDate(null);
                  }}
                >
                  Today
                </button>
              </InspectorOverflowRow>
            </InspectorHeaderControls>
            <fieldset
              className="panel-segments activity-timeline-group"
              aria-label="View"
            >
              {(["workspace", "subject"] as const).map((value) => (
                <label key={value}>
                  <input
                    type="radio"
                    name="activity-group-by"
                    value={value}
                    checked={
                      (view === "timeline" || !hoursAvailable) &&
                      groupBy === value
                    }
                    onChange={() => {
                      setView("timeline");
                      chooseGroupBy(value);
                    }}
                  />
                  <span>
                    {value === "workspace" ? "Workspaces" : "Subjects"}
                  </span>
                </label>
              ))}
              {hoursAvailable ? (
                <label>
                  <input
                    type="radio"
                    name="activity-group-by"
                    value="hours"
                    checked={view === "hours"}
                    onChange={() => setView("hours")}
                  />
                  <span>Hours</span>
                </label>
              ) : null}
            </fieldset>
          </>
        )}
        {standalone && <CloseButton onClick={onClose} />}
      </header>
      <div className="activity-timeline-body" onScroll={() => setTip(null)}>
        {load.state === "loading" ? (
          <p className="activity-timeline-note">Loading...</p>
        ) : load.state === "error" ? (
          <p className="activity-timeline-note is-error" role="alert">
            {load.message}
          </p>
        ) : load.state === "off" ? (
          <PanelEmptyState
            icon={CirclePause}
            title="Activity recording is off"
            description="Set activity.enabled to true in settings.json and restart Roamgate to start recording."
          />
        ) : view === "hours" && hoursAvailable && current ? (
          <HoursView
            date={current}
            onDate={(next) => {
              setTip(null);
              setDate(today && next >= today ? null : next);
            }}
            workspaces={load.timeline.workspaces}
            zoom={hoursZoom}
            onZoom={setHoursZoom}
            onEditMapping={
              projects
                ? (workspace) => setEditing({ workspace, scope: "subject" })
                : undefined
            }
          />
        ) : !shown ||
          (load.timeline.recorder_running &&
            !shown.attention.length &&
            !shown.idle.length &&
            !shown.gaps.length &&
            !shown.agents.length &&
            !shown.totals.workspaces.length) ? (
          <PanelEmptyState
            icon={CalendarDays}
            title="Nothing recorded that day."
            description="Choose another date to see activity across your workspaces."
          />
        ) : (
          <DayView
            timeline={load.timeline}
            day={shown}
            now={now}
            showTip={showTip}
            onJump={jump}
            groupBy={groupBy}
            projects={projects}
            onEditProject={setEditing}
            zoom={timelineZoom}
            onZoom={setTimelineZoom}
          />
        )}
      </div>
      {editing && projects
        ? createPortal(
            <ProjectMappingEditor
              workspace={editing.workspace}
              initialScope={editing.scope}
              projects={projects}
              current={mappingFor(projects.mappings, editing.workspace)}
              onClose={() => setEditing(null)}
              onSaved={() => {
                setEditing(null);
                reloadProjects();
              }}
            />,
            document.body,
          )
        : null}
      {tip
        ? createPortal(
            <div
              className="activity-timeline-tip"
              role="tooltip"
              style={tipPosition(tip)}
            >
              <strong>{tip.title}</strong>
              {tip.lines.map((line) => (
                <span key={line}>{line}</span>
              ))}
            </div>,
            document.body,
          )
        : null}
    </section>
  );
}

function tipPosition(tip: Tip): CSSProperties {
  const right = tip.x > window.innerWidth / 2;
  const below = tip.y < window.innerHeight / 2;
  return {
    left: right ? undefined : tip.x + 12,
    right: right ? window.innerWidth - tip.x + 12 : undefined,
    top: below ? tip.y + 14 : undefined,
    bottom: below ? undefined : window.innerHeight - tip.y + 14,
  };
}

function DaySummary({ day }: { day: TimelineDay }) {
  const { totals } = day;
  return (
    <p className="activity-timeline-summary">
      <span>
        Attended <strong>{formatDuration(totals.attended_ms)}</strong>
      </span>
      {totals.idle_ms ? (
        <span>
          Idle <strong>{formatDuration(totals.idle_ms)}</strong>
        </span>
      ) : null}
      {totals.unrecorded_ms ? (
        <span>
          Not recorded <strong>{formatDuration(totals.unrecorded_ms)}</strong>
        </span>
      ) : null}
    </p>
  );
}

type ShowTip = (
  point: { clientX: number; clientY: number },
  title: string,
  lines: string[],
) => void;

function Band({
  span,
  axis,
  now,
  className,
  style,
  title,
  lines,
  showTip,
}: {
  span: { start: string; end: string | null };
  axis: AxisWindow;
  now: number;
  className: string;
  style?: CSSProperties;
  title: string;
  lines: string[];
  showTip: ShowTip;
}) {
  const at = place(span, axis, now);
  if (!at) return null;
  return (
    <div
      className={`activity-band ${className}`}
      style={{ ...style, left: `${at.left}%`, width: `${at.width}%` }}
      onPointerEnter={(event) => {
        if (event.pointerType === "mouse") showTip(event, title, lines);
      }}
      onPointerMove={(event) => {
        if (event.pointerType === "mouse") showTip(event, title, lines);
      }}
      onClick={(event) => showTip(event, title, lines)}
    />
  );
}

function Lane({
  label,
  className,
  children,
}: {
  label: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  return (
    <div className={`activity-lane ${className ?? ""}`}>
      <div className="activity-lane-label">{label}</div>
      <div className="activity-lane-track">{children}</div>
    </div>
  );
}

function DayView({
  timeline,
  day,
  now,
  showTip,
  onJump,
  groupBy,
  projects,
  onEditProject,
  zoom,
  onZoom,
}: {
  timeline: Timeline;
  day: TimelineDay;
  now: number;
  showTip: ShowTip;
  onJump: (workspace: TimelineWorkspace) => void;
  groupBy: GroupBy;
  projects: ProjectMappings | null;
  onEditProject: (editing: Editing) => void;
  /** The zoomed range, from the day's start; null: the automatic one. */
  zoom: Range | null;
  onZoom: (zoom: Range | null) => void;
}) {
  const chartRef = useRef<HTMLDivElement>(null);
  const trackRef = useRef<HTMLDivElement>(null);
  const width = useWidth(trackRef);
  const auto = axisWindow(day, now);
  const dayStart = Date.parse(day.start);
  const bounds = { start: dayStart, end: Date.parse(day.end) };
  const minSpan = MIN_ZOOM_MINUTES * MINUTE;
  const shownRange = zoom
    ? clampRange(
        { start: dayStart + zoom.start, end: dayStart + zoom.end },
        bounds,
        minSpan,
      )
    : auto;
  const axis: AxisWindow = {
    ...shownRange,
    ticks: rangeTicks(
      shownRange,
      tickStep((shownRange.end - shownRange.start) / MINUTE, ticksFor(width)),
      MINUTE,
      localMidnight(day.date),
    ),
  };
  const setRange = (range: Range) =>
    onZoom({ start: range.start - dayStart, end: range.end - dayStart });
  const brush = useTimelineZoom({
    surfaceRef: chartRef,
    trackRef,
    range: shownRange,
    bounds,
    minSpan,
    zoomed: zoom !== null,
    onRange: setRange,
  });
  const work = fitRange(attentionTimes(day, now), bounds, 10 * MINUTE, minSpan);
  const left = (ms: number) =>
    `${((ms - axis.start) / (axis.end - axis.start)) * 100}%`;
  const names = new Map(timeline.workspaces.map((entry) => [entry.id, entry]));
  const name = (id: string | null) =>
    (id && names.get(id)?.name) || "Unknown workspace";
  const rows = workspaceRows(day, timeline.workspaces);
  const groups =
    groupBy === "subject" ? subjectGroups(day, timeline.workspaces) : null;
  const color = (id: string) => colorFor(id, names.get(id), groupBy);
  const nowShown = now > axis.start && now < axis.end;
  const renderRow = (row: WorkspaceRow) => (
    <div className="activity-workspace" key={row.id}>
      <Lane
        label={
          <>
            <button
              type="button"
              className="activity-workspace-name"
              disabled={!row.workspace}
              title={
                row.workspace
                  ? `Go to ${row.name}${row.workspace.path ? ` (${row.workspace.path})` : ""}`
                  : row.name
              }
              onClick={() => row.workspace && onJump(row.workspace)}
            >
              <span
                className="activity-dot"
                style={{ background: color(row.id) }}
              />
              <span>{row.name}</span>
            </button>
            {groupBy === "workspace" && row.workspace?.subject ? (
              <span
                className="activity-subject-chip"
                title={subjectLine(row.workspace)[0]}
              >
                {row.workspace.subject.label}
              </span>
            ) : null}
          </>
        }
        className="activity-workspace-head"
      >
        {grid}
        {row.attention.map((segment) => (
          <Band
            key={`ws-${segment.start}`}
            span={segment}
            axis={axis}
            now={now}
            className={`is-attention is-thin${segment.source === "herdr" ? " is-herdr" : ""}`}
            style={{ "--band": color(row.id) } as CSSProperties}
            title={row.name}
            lines={[spanLines(segment, now), SOURCE_LABELS[segment.source]]}
            showTip={showTip}
          />
        ))}
      </Lane>
      {row.lanes.map((lane) => (
        <AgentRow
          key={`${lane.connection_id}-${lane.pane_id}-${lane.agent}`}
          lane={lane}
          workspaceName={row.name}
          axis={axis}
          now={now}
          grid={grid}
          showTip={showTip}
        />
      ))}
    </div>
  );
  const grid = (
    <div className="activity-grid" aria-hidden="true">
      {axis.ticks.map((tick) => (
        <span key={tick} style={{ left: left(tick) }} />
      ))}
      {nowShown ? (
        <span className="activity-now" style={{ left: left(now) }} />
      ) : null}
    </div>
  );
  const gaps = day.gaps.map((gap) => (
    <Band
      key={`gap-${gap.connection_id}-${gap.start}`}
      span={gap}
      axis={axis}
      now={now}
      className={gap.connection_id ? "is-disconnected" : "is-unrecorded"}
      title={gap.connection_id ? "Disconnected" : "Not recorded"}
      lines={[
        spanLines(gap, now),
        gap.connection_id
          ? `Connection ${gap.connection_id}`
          : "Roamgate was not running",
      ]}
      showTip={showTip}
    />
  ));

  return (
    <>
      {!timeline.recorder_running ? (
        <p className="activity-timeline-note is-warning">
          The recorder is not running: nothing is recorded since its last stamp.
        </p>
      ) : null}
      <div className="activity-plot">
        <div className="activity-plot-controls">
          <DaySummary day={day} />
          <TimelineZoomBar
            range={shownRange}
            auto={auto}
            bounds={bounds}
            work={work}
            minSpan={minSpan}
            zoomed={zoom !== null}
            label={formatClock}
            onRange={setRange}
            onReset={() => onZoom(null)}
          />
        </div>
        <div
          ref={chartRef}
          className={`activity-chart timeline-zoom-surface${zoom ? " is-zoomed" : ""}`}
        >
          {brush ? (
            <div
              className="timeline-brush"
              style={{ left: brush.left, width: brush.width }}
            />
          ) : null}
          <div className="activity-lane activity-axis">
            <div className="activity-lane-label" />
            <div
              ref={trackRef}
              className="activity-lane-track"
              data-zoom-brush
              title="Drag across the hours to zoom"
            >
              {axis.ticks.map((tick) => {
                const at = (tick - axis.start) / (axis.end - axis.start);
                // Labels at the edges stay inside the track.
                const edge = width ? 19 / width : 0.06;
                const shift =
                  at > 1 - edge ? "-100%" : at < edge ? "0" : "-50%";
                return (
                  <span
                    key={tick}
                    style={{
                      left: left(tick),
                      transform: `translateX(${shift})`,
                    }}
                  >
                    {formatClock(tick)}
                  </span>
                );
              })}
            </div>
          </div>
          <Lane label={<strong>You</strong>} className="activity-you">
            {grid}
            {day.idle.map((span) => (
              <Band
                key={`idle-${span.client_id}-${span.start}`}
                span={span}
                axis={axis}
                now={now}
                className="is-idle"
                title="Idle"
                lines={[
                  spanLines(span, now),
                  span.client_kind === "phone" ? "Phone" : "Browser",
                ]}
                showTip={showTip}
              />
            ))}
            {day.attention.map((segment) => (
              <Band
                key={`you-${segment.start}`}
                span={segment}
                axis={axis}
                now={now}
                className={`is-attention${segment.source === "herdr" ? " is-herdr" : ""}`}
                style={
                  {
                    "--band": color(segment.workspace_id),
                  } as CSSProperties
                }
                title={name(segment.workspace_id)}
                lines={[
                  spanLines(segment, now),
                  SOURCE_LABELS[segment.source],
                  ...subjectLine(names.get(segment.workspace_id)),
                ]}
                showTip={showTip}
              />
            ))}
            {gaps}
          </Lane>
          {groups
            ? groups.map((group) => (
                <SubjectSection
                  key={group.id ?? "none"}
                  group={group}
                  axis={axis}
                  now={now}
                  grid={grid}
                  showTip={showTip}
                  renderRow={renderRow}
                />
              ))
            : rows.map(renderRow)}
        </div>
        <Legend />
      </div>
      <div className="activity-breakdown">
        <TotalsTable
          day={day}
          rows={rows}
          groups={groups}
          color={color}
          onJump={onJump}
          projects={projects}
          onEditProject={onEditProject}
        />
      </div>
    </>
  );
}

function AgentRow({
  lane,
  workspaceName,
  axis,
  now,
  grid,
  showTip,
}: {
  lane: AgentLane;
  workspaceName: string;
  axis: AxisWindow;
  now: number;
  grid: ReactNode;
  showTip: ShowTip;
}) {
  return (
    <Lane
      label={<span className="activity-agent-name">{lane.agent}</span>}
      className="activity-agent"
    >
      {grid}
      {lane.spans.map((span) => (
        <Band
          key={span.start}
          span={span}
          axis={axis}
          now={now}
          className={`is-agent is-${span.state}`}
          title={`${lane.agent} · ${STATE_LABELS[span.state]}`}
          lines={[
            spanLines(span, now),
            lane.task ? `${workspaceName}: ${lane.task}` : workspaceName,
          ]}
          showTip={showTip}
        />
      ))}
    </Lane>
  );
}

function Legend() {
  return (
    <ul className="activity-legend" aria-label="Legend">
      <li>
        <span className="activity-swatch is-attention" /> Browser or phone
      </li>
      <li>
        <span className="activity-swatch is-attention is-herdr" /> Herdr TUI
      </li>
      <li>
        <span className="activity-swatch is-idle" /> Idle
      </li>
      <li>
        <span className="activity-swatch is-disconnected" /> Disconnected
      </li>
      <li>
        <span className="activity-swatch is-working" /> Working
      </li>
      <li>
        <span className="activity-swatch is-blocked" /> Blocked
      </li>
    </ul>
  );
}

const activityMetrics = [
  ["attended_ms", "Attended"],
  ["herdr_ms", "Herdr"],
  ["working_ms", "Working"],
  ["blocked_ms", "Blocked"],
] as const;

function TotalsTable({
  day,
  rows,
  groups,
  color,
  onJump,
  projects,
  onEditProject,
}: {
  day: TimelineDay;
  rows: WorkspaceRow[];
  groups: SubjectGroup[] | null;
  color: (workspaceId: string) => string;
  onJump: (workspace: TimelineWorkspace) => void;
  projects: ProjectMappings | null;
  onEditProject: (editing: Editing) => void;
}) {
  if (rows.length === 0)
    return <p className="activity-timeline-note">Nothing recorded that day.</p>;
  const cell = (ms: number | undefined) => (ms ? formatDuration(ms) : "-");
  const metrics = (totals: WorkspaceRow["totals"] | SubjectGroup["totals"]) =>
    activityMetrics.map(([key, label]) => (
      <td key={key} data-label={label}>
        {cell(totals?.[key])}
      </td>
    ));
  const totalsRow = (row: WorkspaceRow, nested: boolean) => (
    <tr key={row.id} className={nested ? "is-nested" : undefined}>
      <th scope="row">
        <button
          type="button"
          className="activity-workspace-name"
          disabled={!row.workspace}
          onClick={() => row.workspace && onJump(row.workspace)}
        >
          <span
            className="activity-dot"
            style={{ background: color(row.id) }}
          />
          <span>{row.name}</span>
        </button>
        {projects && row.workspace ? (
          <span className="activity-project-inline">
            <ProjectButton
              projects={projects}
              workspace={row.workspace}
              scope="workspace"
              onEdit={onEditProject}
            />
          </span>
        ) : null}
      </th>
      {metrics(row.totals)}
      {projects ? (
        <td className="activity-project-cell">
          {row.workspace ? (
            <ProjectButton
              projects={projects}
              workspace={row.workspace}
              scope="workspace"
              onEdit={onEditProject}
            />
          ) : null}
        </td>
      ) : null}
    </tr>
  );
  return (
    <table className="activity-totals">
      <thead>
        <tr>
          <th scope="col">{groups ? "Subject" : "Workspace"}</th>
          {activityMetrics.map(([key, label]) => (
            <th
              key={key}
              scope="col"
              title={
                key === "herdr_ms"
                  ? "Of the attended time, from Herdr's TUI"
                  : undefined
              }
            >
              {label}
            </th>
          ))}
          {projects ? (
            <th scope="col" className="activity-project-cell">
              Project
            </th>
          ) : null}
        </tr>
      </thead>
      <tbody>
        {groups
          ? groups.flatMap((group) => [
              <tr
                key={`s-${group.id ?? "none"}`}
                className="activity-subject-total"
              >
                <th scope="row">
                  <span className="activity-workspace-name">
                    <span
                      className="activity-dot"
                      style={{
                        background: group.id
                          ? workspaceColor(group.id)
                          : "transparent",
                      }}
                    />
                    <span>{group.label}</span>
                  </span>
                  {projects && group.subject && group.rows[0]?.workspace ? (
                    <span className="activity-project-inline">
                      <ProjectButton
                        projects={projects}
                        workspace={group.rows[0].workspace}
                        scope="subject"
                        onEdit={onEditProject}
                      />
                    </span>
                  ) : null}
                </th>
                {metrics(group.totals)}
                {projects ? (
                  <td className="activity-project-cell">
                    {group.subject && group.rows[0]?.workspace ? (
                      <ProjectButton
                        projects={projects}
                        workspace={group.rows[0].workspace}
                        scope="subject"
                        onEdit={onEditProject}
                      />
                    ) : null}
                  </td>
                ) : null}
              </tr>,
              ...group.rows.map((row) => totalsRow(row, true)),
            ])
          : rows.map((row) => totalsRow(row, false))}
      </tbody>
      <tfoot>
        <tr>
          <th scope="row">Total</th>
          <td data-label="Attended">
            {formatDuration(day.totals.attended_ms)}
          </td>
          <td data-label="Herdr">
            {cell(
              day.totals.workspaces.reduce(
                (sum, entry) => sum + entry.herdr_ms,
                0,
              ),
            )}
          </td>
          <td colSpan={2} />
          {projects ? <td className="activity-project-cell" /> : null}
        </tr>
      </tfoot>
    </table>
  );
}

/** A tooltip line naming a workspace's subject. */
function subjectLine(workspace: TimelineWorkspace | undefined): string[] {
  const subject = workspace?.subject;
  if (!subject) return [];
  const chain = subject.groups.map((group) => group.label).join(" / ");
  return [`Subject: ${chain || subject.label}`];
}

/** A subject's header lane (all its attention), then its workspaces. */
function SubjectSection({
  group,
  axis,
  now,
  grid,
  showTip,
  renderRow,
}: {
  group: SubjectGroup;
  axis: AxisWindow;
  now: number;
  grid: ReactNode;
  showTip: ShowTip;
  renderRow: (row: WorkspaceRow) => ReactNode;
}) {
  const chain = group.subject?.groups.map((entry) => entry.label) ?? [];
  const title =
    group.subject?.source === "explicit"
      ? `Group ${chain.join(" / ")} of the Workspaces tree`
      : group.subject
        ? `Folder ${group.subject.path ?? chain.join("/")}`
        : "Workspaces in no group nor subject folder";
  return (
    <section
      className={`activity-subject${group.id ? "" : " is-none"}`}
      aria-label={`Subject ${group.label}`}
    >
      <Lane
        label={
          <span className="activity-subject-name" title={title}>
            {group.id ? (
              <span
                className="activity-dot"
                style={{ background: workspaceColor(group.id) }}
              />
            ) : null}
            <span>{group.label}</span>
            <span className="activity-subject-total-time">
              {formatDuration(group.totals.attended_ms)}
            </span>
          </span>
        }
        className="activity-subject-head"
      >
        {grid}
        {group.id
          ? group.attention.map((segment) => (
              <Band
                key={`subject-${segment.start}`}
                span={segment}
                axis={axis}
                now={now}
                className={`is-attention${segment.source === "herdr" ? " is-herdr" : ""}`}
                style={{ "--band": workspaceColor(group.id!) } as CSSProperties}
                title={group.label}
                lines={[spanLines(segment, now), SOURCE_LABELS[segment.source]]}
                showTip={showTip}
              />
            ))
          : null}
      </Lane>
      {group.rows.map(renderRow)}
    </section>
  );
}

/** The project a workspace (or its subject) goes to; opens the correction. */
function ProjectButton({
  projects,
  workspace,
  scope,
  onEdit,
}: {
  projects: ProjectMappings;
  workspace: TimelineWorkspace;
  scope: "workspace" | "subject";
  onEdit: (editing: Editing) => void;
}) {
  const mapping =
    scope === "subject"
      ? (projects.mappings.find(
          (entry) =>
            entry.scope === "subject" &&
            entry.subject_label === workspace.subject?.label,
        ) ?? null)
      : mappingFor(projects.mappings, workspace);
  const inherited = scope === "workspace" && mapping?.scope === "subject";
  const label = mapping
    ? allocationLabel(mapping.allocations)
    : scope === "subject"
      ? "Set for subject"
      : "Set";
  return (
    <button
      type="button"
      className={`activity-project${mapping ? "" : " is-unset"}${inherited ? " is-inherited" : ""}`}
      title={
        inherited
          ? `From ${workspace.subject?.label}: ${label}. Click to correct.`
          : mapping
            ? `${label}. Click to correct.`
            : "Tell where this time goes"
      }
      onClick={() => onEdit({ workspace, scope })}
    >
      {label}
    </button>
  );
}

import { useEffect, useLayoutEffect, useRef } from "react";
import {
  focusTreeItem,
  keyboardContextMenuPoint,
  treeKeyboardAction,
} from "./treeKeyboard";
import { store, useStoreSelector } from "../store";
import type { Pane, Tab } from "../types";
import { agentClass, basename, shortId } from "../utils";
import { shouldShowAgentStatusLabel } from "./agentSession";
import { AgentStatusIcon } from "./AgentStatusIcon";
import {
  type BackgroundWork,
  agentPresence,
  backgroundCountLabel,
  backgroundTooltip,
  showsBackground,
  statusWord,
} from "../agentBackground";
import { hasAgentIcon } from "./AgentIcon";
import {
  accountTag,
  accountTitle,
  sessionAccountOf,
  useSessionAccounts,
} from "../sessionAccounts";
import { observeClampedContextMenu } from "./contextMenuPosition";
import { TREE_DEPTH_INDENT } from "./treeIndent";
import {
  isServerSourceAvailable,
  type ServerSessionSource,
} from "../useAllServerAgentSessions";
import "./WorkspaceAgentRows.css";
import "./LimitPauseChip.css";
import { bridge } from "../api";
import { limitPauseOf, limitPauseWords, useLimitPause } from "../limitPauses";
import { limitPauseGroup, runLimitPauseAction } from "./LimitPauseChip";
import "./ContextMenu.css";

const LONG_PRESS_MS = 550;
const LONG_PRESS_MOVE_PX = 10;

export interface AgentMenuState {
  pane: Pane;
  x: number;
  y: number;
  source?: ServerSessionSource;
}

type AgentContextMenuItem = {
  label: string;
  danger?: boolean;
  action: () => void;
};

type AgentContextMenuGroup = {
  label: string;
  items: AgentContextMenuItem[];
  danger?: boolean;
};

function agentLocationName(pane: Pane): string {
  const location = pane.foreground_cwd ?? pane.cwd;
  return location ? basename(location.replace(/\\/g, "/")) : "";
}

function meaningfulTabLabel(label: string): string {
  const trimmed = label.trim();
  return /^(?:Tab )?\d+$/.test(trimmed) ? "" : trimmed;
}

function nestedAgentTitle(pane: Pane, tabLabel: string): string[] {
  const location = agentLocationName(pane);
  const agent = pane.agent?.trim() || "Agent";
  const primary = meaningfulTabLabel(tabLabel) || location || agent;
  return [
    ...new Set([primary, location, hasAgentIcon(pane.agent) ? "" : agent]),
  ].filter(Boolean);
}

// Panes belong to a single workspace, as grouped by WorkspaceTree.
export function nestedAgentPaneIds(
  panes: readonly Pane[],
  tabs: readonly Tab[],
): Set<string> {
  const tabLabels = new Map(
    tabs
      .filter((tab) => tab.workspace_id === panes[0]?.workspace_id)
      .map((tab) => [tab.tab_id, tab.label]),
  );
  const tabCounts = new Map<string, number>();
  const titleCounts = new Map<string, number>();
  const titles = panes.map((pane) => {
    const title = nestedAgentTitle(pane, tabLabels.get(pane.tab_id) ?? "").join(
      " · ",
    );
    tabCounts.set(pane.tab_id, (tabCounts.get(pane.tab_id) ?? 0) + 1);
    titleCounts.set(title, (titleCounts.get(title) ?? 0) + 1);
    return title;
  });
  return new Set(
    panes
      .filter(
        (pane, index) =>
          tabCounts.get(pane.tab_id)! > 1 ||
          titleCounts.get(titles[index])! > 1,
      )
      .map((pane) => pane.pane_id),
  );
}

export function AgentRow({
  pane,
  selected,
  depth = 0,
  showPaneId,
  variant = "nested",
  workspaceLabel,
  serverLabel,
  tabLabel: sourceTabLabel,
  onActivate,
  onSelect,
  onOpenMenu,
  drag,
  background,
  connectionId,
}: {
  pane: Pane;
  selected: boolean;
  depth?: number;
  showPaneId: boolean;
  variant?: "nested" | "standalone";
  workspaceLabel?: string;
  serverLabel?: string;
  tabLabel?: string;
  onActivate?: () => void;
  onSelect?: (pane: Pane) => void;
  onOpenMenu?: (x: number, y: number) => void;
  drag?: {
    isDragging: boolean;
    dropPosition: "before" | "after" | null;
    onDragStart: (event: React.DragEvent<HTMLDivElement>) => void;
    onDragOver: (event: React.DragEvent<HTMLDivElement>) => void;
    onDrop: (event: React.DragEvent<HTMLDivElement>) => void;
    onDragEnd: () => void;
  };
  /** What it still runs once its turn is over, from the list's task reads. */
  background?: BackgroundWork;
  /** The pane's connection (absent: the active one), for its usage limit. */
  connectionId?: string;
}) {
  const activeConnectionId = useStoreSelector(
    (state) => state.activeConnectionId,
  );
  const limitPause = useLimitPause(
    connectionId ?? activeConnectionId,
    pane.pane_id,
  );
  const limitWords = limitPause ? limitPauseWords(limitPause) : null;
  // The account it runs on (its own, or clauth's for the normal
  // configuration), as the server says it.
  const account = sessionAccountOf(
    useSessionAccounts(),
    connectionId ?? activeConnectionId,
    pane.pane_id,
  );
  const accountWords = accountTag(account);
  const rawTabLabel = useStoreSelector(
    (state) =>
      sourceTabLabel ??
      state.tabs
        .find(
          (tab) =>
            tab.tab_id === pane.tab_id &&
            tab.workspace_id === pane.workspace_id,
        )
        ?.label.trim() ??
      "",
  );
  const tabLabel = meaningfulTabLabel(rawTabLabel);
  const longPressTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const longPressStart = useRef<{ x: number; y: number } | null>(null);
  const longPressTriggered = useRef(false);

  const clearLongPressTimer = () => {
    if (!longPressTimer.current) return;
    clearTimeout(longPressTimer.current);
    longPressTimer.current = null;
  };

  useEffect(() => clearLongPressTimer, []);

  const openMenu = (x: number, y: number) => {
    onOpenMenu?.(x, y);
  };
  const activate = () => {
    if (onActivate) onActivate();
    else {
      void store.focusPane(pane.pane_id);
      onSelect?.(pane);
    }
  };
  const inBackground =
    !!background && showsBackground(pane.agent_status, background);
  const backgroundLabel =
    inBackground && background ? backgroundCountLabel(background) : "";
  const showStatus =
    inBackground || shouldShowAgentStatusLabel(pane.agent_status);
  const nested = variant === "nested";
  const [primaryTitle, ...secondaryTitles] = nestedAgentTitle(
    pane,
    rawTabLabel,
  );
  const details = [
    `${pane.agent?.trim() || "Agent"} pane ${pane.pane_id}`,
    rawTabLabel ? `tab ${rawTabLabel}` : `tab ${pane.tab_id}`,
    `status ${pane.agent_status}${backgroundLabel ? `, ${backgroundLabel}` : ""}`,
    ...(limitWords ? [limitWords.text] : []),
    ...new Set([pane.foreground_cwd, pane.cwd].filter(Boolean)),
  ].join(", ");

  return (
    <div
      className={`agent-row ${nested ? "is-nested" : "is-standalone"} ${
        selected ? "is-selected" : ""
      } ${pane.focused ? "is-focused" : ""} ${
        drag?.isDragging ? "is-dragging" : ""
      } ${drag?.dropPosition ? `drop-${drag.dropPosition}` : ""}`}
      style={
        nested
          ? { marginLeft: TREE_DEPTH_INDENT + depth * TREE_DEPTH_INDENT }
          : undefined
      }
      role={nested ? "treeitem" : "button"}
      draggable={!!drag}
      onDragStart={drag?.onDragStart}
      onDragOver={drag?.onDragOver}
      onDrop={drag?.onDrop}
      onDragEnd={drag?.onDragEnd}
      tabIndex={nested ? (selected ? 0 : -1) : 0}
      aria-level={nested ? depth + 1 : undefined}
      aria-selected={nested ? selected : undefined}
      aria-pressed={nested ? undefined : selected}
      onClick={(e) => {
        if (longPressTriggered.current) {
          longPressTriggered.current = false;
          e.preventDefault();
          e.stopPropagation();
          return;
        }
        activate();
      }}
      onKeyDown={(event) => {
        if (event.target !== event.currentTarget) return;
        const action = treeKeyboardAction(event.key, event.shiftKey);
        if (!action) return;
        if (
          nested &&
          (action === "next" ||
            action === "previous" ||
            action === "first" ||
            action === "last")
        ) {
          event.preventDefault();
          focusTreeItem(event.currentTarget, action);
          return;
        }
        if (nested && (action === "expand" || action === "collapse")) {
          event.preventDefault();
          focusTreeItem(
            event.currentTarget,
            action === "expand" ? "next" : "previous",
          );
          return;
        }
        if (action !== "activate" && action !== "context-menu") return;
        if (action === "context-menu" && !onOpenMenu) return;
        event.preventDefault();
        event.stopPropagation();
        if (action === "activate") {
          activate();
        } else {
          const point = keyboardContextMenuPoint(event.currentTarget);
          openMenu(point.x, point.y);
        }
      }}
      onPointerDown={(e) => {
        if (e.pointerType === "mouse" || !onOpenMenu) return;
        longPressTriggered.current = false;
        longPressStart.current = { x: e.clientX, y: e.clientY };
        clearLongPressTimer();
        longPressTimer.current = setTimeout(() => {
          longPressTriggered.current = true;
          openMenu(e.clientX, e.clientY);
        }, LONG_PRESS_MS);
      }}
      onPointerMove={(e) => {
        const start = longPressStart.current;
        if (!start) return;
        const dx = Math.abs(e.clientX - start.x);
        const dy = Math.abs(e.clientY - start.y);
        if (dx > LONG_PRESS_MOVE_PX || dy > LONG_PRESS_MOVE_PX) {
          clearLongPressTimer();
          longPressStart.current = null;
        }
      }}
      onPointerUp={() => {
        clearLongPressTimer();
        longPressStart.current = null;
      }}
      onPointerCancel={() => {
        clearLongPressTimer();
        longPressStart.current = null;
      }}
      onPointerLeave={() => {
        clearLongPressTimer();
        longPressStart.current = null;
      }}
      onContextMenu={
        onOpenMenu
          ? (e) => {
              e.preventDefault();
              openMenu(e.clientX, e.clientY);
            }
          : undefined
      }
      title={
        (nested
          ? details
          : [serverLabel, pane.pane_id, tabLabel, pane.cwd]
              .filter(Boolean)
              .join(" · ")) +
        (inBackground && background
          ? `\n${backgroundTooltip(pane.agent_status, background)}`
          : "") +
        (limitWords && !nested ? `\n${limitWords.text}` : "")
      }
      aria-label={
        nested
          ? details
          : `${serverLabel ? `${serverLabel}, ` : ""}${pane.agent ?? "Agent"} pane${tabLabel ? `, tab ${tabLabel}` : ""}, status ${pane.agent_status}${limitWords ? `, ${limitWords.text}` : ""}`
      }
    >
      <AgentStatusIcon
        agent={pane.agent}
        status={pane.agent_status}
        background={inBackground}
      />
      <div className="agent-info">
        <div className="agent-title">
          <span className="agent-title-label">
            {nested ? primaryTitle : (workspaceLabel ?? pane.workspace_id)}
            {nested ? (
              secondaryTitles.map((label) => (
                <span key={label} className="muted">
                  {" "}
                  · {label}
                </span>
              ))
            ) : tabLabel ? (
              <span className="muted"> · {tabLabel}</span>
            ) : null}
            {showPaneId ? (
              <span className="muted"> · {shortId(pane.pane_id)}</span>
            ) : null}
          </span>
          {accountWords ? (
            <span
              className="badge agent-account-tag"
              title={accountTitle(account)}
            >
              {accountWords}
            </span>
          ) : null}
          {showStatus ? (
            <span
              className={`${
                inBackground &&
                agentPresence(pane.agent_status, background!) === "background"
                  ? "badge badge-background"
                  : agentClass(pane.agent_status)
              } agent-row-status`}
            >
              {inBackground
                ? `${statusWord(pane.agent_status)} · ${background!.running} running`
                : pane.agent_status}
            </span>
          ) : null}
          {limitWords ? (
            <span
              className="badge agent-row-status limit-pause-badge"
              title={`${limitWords.text}.\n${limitWords.detail}`}
            >
              {limitWords.short}
            </span>
          ) : null}
        </div>
        {!nested ? (
          <div className="agent-sub muted">
            {serverLabel ? `${serverLabel} · ` : ""}
            {pane.agent ?? "Agent"}
            {pane.cwd ? ` · ${basename(pane.cwd)}` : ""}
          </div>
        ) : null}
      </div>
    </div>
  );
}

/**
 * "Resume now" and "Don't resume" for an agent a usage limit paused, run
 * against its connection; nothing when it is not paused.
 */
function limitPauseMenuGroups(
  state: AgentMenuState,
  onClose: () => void,
): AgentContextMenuGroup[] {
  const snapshot = store.get();
  const connectionId =
    state.source?.connectionId ?? snapshot.activeConnectionId;
  const pause = limitPauseOf(connectionId, state.pane.pane_id);
  if (!pause) return [];
  const generation =
    snapshot.connections.find((each) => each.id === connectionId)?.generation ??
    null;
  const group = limitPauseGroup(pause, (what) => {
    onClose();
    void runLimitPauseAction(
      bridge.connection(connectionId, generation),
      state.pane.pane_id,
      what,
    ).then((result) => {
      if (!result.ok && result.reason)
        store.notify({
          kind: "error",
          message: "Could not resume the session",
          detail: result.reason,
        });
    });
  });
  return [
    {
      label: limitPauseWords(pause).text,
      items: group.items
        .filter((item) => !item.disabled)
        .map((item) => ({ label: item.label, action: item.action })),
    },
  ];
}

export function AgentContextMenu({
  state,
  onClose,
  onFocus,
  onBrowseFiles,
  onReviewChanges,
  onViewHistory,
  onExportSession,
  onClosePane,
}: {
  state: AgentMenuState | null;
  onClose: () => void;
  onFocus: (pane: Pane) => void;
  onBrowseFiles?: (pane: Pane) => void;
  onReviewChanges?: (pane: Pane) => void;
  onViewHistory?: (pane: Pane) => void;
  onExportSession: (pane: Pane) => void;
  onClosePane: (pane: Pane) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!state) return;
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    const onScroll = (e: Event) => {
      const target = e.target;
      if (target instanceof Node && ref.current?.contains(target)) return;
      onClose();
    };
    const t = setTimeout(() => {
      window.addEventListener("mousedown", onDown);
      window.addEventListener("keydown", onKey);
      window.addEventListener("scroll", onScroll, true);
    }, 0);
    return () => {
      clearTimeout(t);
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [state, onClose]);

  useLayoutEffect(() => {
    const menu = ref.current;
    if (!state || !menu) return;
    return observeClampedContextMenu(menu, {
      left: state.x,
      top: state.y,
    });
  }, [state]);

  if (!state || (state.source && !isServerSourceAvailable(state.source)))
    return null;
  const remote =
    !!state.source &&
    state.source.connectionId !== store.get().activeConnectionId;
  const pauseGroups = limitPauseMenuGroups(state, onClose);

  const groups: AgentContextMenuGroup[] = remote
    ? [
        ...pauseGroups,
        {
          label: state.source!.serverLabel,
          items: [
            { label: "Open terminal", action: () => onFocus(state.pane) },
          ],
        },
      ]
    : [
        ...pauseGroups,
        {
          label: "Open",
          items: [
            { label: "Open terminal", action: () => onFocus(state.pane) },
            {
              label: "Browse files at agent CWD",
              action: () => onBrowseFiles?.(state.pane),
            },
            {
              label: "Review workspace changes",
              action: () => onReviewChanges?.(state.pane),
            },
          ],
        },
        {
          label: "Session",
          items: [
            {
              label: "View agent history",
              action: () => onViewHistory?.(state.pane),
            },
            {
              label: "Export session",
              action: () => onExportSession(state.pane),
            },
          ],
        },
        {
          label: "Pane",
          danger: true,
          items: [
            {
              label: "Close pane",
              danger: true,
              action: () => onClosePane(state.pane),
            },
          ],
        },
      ];
  const style: React.CSSProperties = {
    position: "fixed",
    left: state.x,
    top: state.y,
    zIndex: 1000,
  };
  const agentName = state.pane.agent ?? "Agent";
  const locationName = agentLocationName(state.pane);

  return (
    <div ref={ref} className="context-menu context-menu--grouped" style={style}>
      <div className="context-menu-header">
        <span>Agent</span>
        <strong title={agentName}>{agentName}</strong>
        <small>
          {state.pane.agent_status}
          {locationName ? ` · ${locationName}` : ""}
        </small>
      </div>
      {groups.map((group) => (
        <div
          key={group.label}
          className={`context-menu-group ${group.danger ? "is-danger" : ""}`}
        >
          <div className="context-menu-group-title">{group.label}</div>
          {group.items.map((item) => (
            <button
              key={item.label}
              className={`context-menu-item ${item.danger ? "is-danger" : ""}`}
              onClick={() => {
                onClose();
                if (
                  state.source &&
                  (!isServerSourceAvailable(state.source) ||
                    (!remote &&
                      store.get().activeConnectionId !==
                        state.source.connectionId))
                )
                  return;
                item.action();
              }}
            >
              {item.label}
            </button>
          ))}
        </div>
      ))}
    </div>
  );
}

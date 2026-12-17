import { workspaceChangeCount } from "../workspaceTreeBadges";
import { shortcutTitle, useShortcutPreferences } from "../shortcutPreferences";
import {
  shallowEqual,
  store,
  useStoreSelector,
  useEndpointCreationReason,
} from "../store";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  GitPullRequestArrow,
  MessageSquareText,
  PanelRight,
  Pin,
  Plus,
  SquareTerminal,
  X,
} from "lucide-react";
import type { Tab } from "../types";
import {
  orderTabsForDisplay,
  PINNED_TAB_CLOSE_REASON,
  setTabPinned,
  useTabPins,
} from "../tabPins";
import { AgentStatusIcon } from "./AgentStatusIcon";
import { ConfirmDialog, TextInputDialog } from "./ModalDialogs";
import {
  terminalComposerCloseWarning,
  terminalComposerDraftPaneIds,
} from "../terminalComposer";
import { summarizeTabAgents } from "./agentSession";
import { tabMoveInsertIndex } from "../tabReorder";
import { useTabReorderDrag } from "./useTabReorderDrag";
import { useTabStripScroll } from "./useTabStripScroll";
import "./TabBar.css";

const LONG_PRESS_MS = 550;
const LONG_PRESS_MOVE_PX = 10;
const REQUEST_CLOSE_TAB_EVENT = "roamgate:request-close-tab";
const REQUEST_CLOSE_PANE_EVENT = "roamgate:request-close-pane";

interface TabMenuState {
  tab: Tab;
  x: number;
  y: number;
}

export function tabName(tab?: Tab) {
  if (!tab) return "";
  return tab.label && tab.label !== String(tab.number)
    ? tab.label
    : `Tab ${tab.number}`;
}

/**
 * Routes non-TabBar close controls through the same confirmation dialog used
 * by the tab strip, so keyboard shortcuts cannot bypass destructive-action UX.
 */
export function requestCloseTab(tabId: string) {
  window.dispatchEvent(
    new CustomEvent(REQUEST_CLOSE_TAB_EVENT, { detail: { tabId } }),
  );
}

/** Routes pane shortcuts through confirmation even when terminals are hidden. */
export function requestClosePane(paneId: string) {
  window.dispatchEvent(
    new CustomEvent(REQUEST_CLOSE_PANE_EVENT, { detail: { paneId } }),
  );
}

/**
 * Tab strip for the focused workspace, with create (+) and close (×) controls.
 * Mobile uses the bottom-bar tab switcher; shared confirmation dialogs stay mounted.
 */
export function TabBar({
  mobile = false,
  inspectorOpen = false,
  annotationsOpen = false,
  onToggleReview,
  annotationCount = 0,
  onToggleInspector,
  onToggleAnnotations,
}: {
  mobile?: boolean;
  inspectorOpen?: boolean;
  annotationsOpen?: boolean;
  /** The review toggle: Changes on the workspace's review, or back. */
  onToggleReview?: () => void;
  annotationCount?: number;
  onToggleInspector?: () => void;
  onToggleAnnotations?: () => void;
}) {
  useShortcutPreferences();
  const s = useStoreSelector(
    (state) => ({
      activeConnectionId: state.activeConnectionId,
      connectionGeneration: state.connectionGeneration,
      tabMoveSupported: state.tabMoveSupported,
      panes: state.panes,
      tabs: state.tabs,
      overlayPanes: state.overlayPanes,
      overlayTabs: state.overlayTabs,
      workspaces: state.workspaces,
    }),
    shallowEqual,
  );
  const [pendingCloseTabId, setPendingCloseTabId] = useState<string | null>(
    null,
  );
  const [pendingClosePaneId, setPendingClosePaneId] = useState<string | null>(
    null,
  );
  const [pendingRenameTab, setPendingRenameTab] = useState<Tab | null>(null);
  const [menu, setMenu] = useState<TabMenuState | null>(null);
  const pinnedTabIds = useTabPins(s.activeConnectionId);
  const focusedWs = s.workspaces.find((w) => w.focused);
  const createReason = useEndpointCreationReason(
    "tab.create",
    focusedWs?.workspace_id,
  );
  const tabs = orderTabsForDisplay(
    s.tabs.filter((t) => t.workspace_id === focusedWs?.workspace_id),
    pinnedTabIds,
  );
  const reorder = useTabReorderDrag({
    groupOf: (tabId) => {
      if (!s.tabMoveSupported) return [];
      const pinned = pinnedTabIds.has(tabId);
      return tabs
        .filter((tab) => pinnedTabIds.has(tab.tab_id) === pinned)
        .map((tab) => tab.tab_id);
    },
    orderKey: tabs.map((tab) => tab.tab_id).join(" "),
    onDrop: (tabId, groupOrder) => {
      const herdrOrder = s.tabs
        .filter((tab) => tab.workspace_id === focusedWs?.workspace_id)
        .map((tab) => tab.tab_id);
      const insertIndex = tabMoveInsertIndex(herdrOrder, tabId, groupOrder);
      if (insertIndex !== null) void store.moveTab(tabId, insertIndex);
    },
  });
  const stripScroll = useTabStripScroll({
    activeTabId: tabs.find((tab) => tab.focused)?.tab_id,
    tabsKey: tabs.map((tab) => tab.tab_id).join(" "),
  });
  // The overlay tab closes through the same dialogs as strip tabs.
  const pendingCloseTab =
    s.tabs.find((t) => t.tab_id === pendingCloseTabId) ??
    s.overlayTabs.find((t) => t.tab_id === pendingCloseTabId);
  const pendingCloseTabName = tabName(pendingCloseTab);
  const pendingCloseTabPaneIds = [...s.panes, ...s.overlayPanes]
    .filter((pane) => pane.tab_id === pendingCloseTabId)
    .map((pane) => pane.pane_id);
  const pendingCloseDraftWarning = terminalComposerCloseWarning(
    terminalComposerDraftPaneIds(
      s.activeConnectionId,
      s.connectionGeneration,
      pendingCloseTabPaneIds,
    ).length,
  );
  const pendingClosePane =
    s.panes.find((pane) => pane.pane_id === pendingClosePaneId) ??
    s.overlayPanes.find((pane) => pane.pane_id === pendingClosePaneId);
  const pendingClosePaneDraftWarning = terminalComposerCloseWarning(
    terminalComposerDraftPaneIds(
      s.activeConnectionId,
      s.connectionGeneration,
      pendingClosePane ? [pendingClosePane.pane_id] : [],
    ).length,
  );
  const showTabStrip = !!focusedWs && !mobile;
  const changedCount = workspaceChangeCount(focusedWs?.worktree?.git_status);

  useEffect(() => {
    const onRequestClose = (event: Event) => {
      const tabId = (event as CustomEvent<{ tabId?: unknown }>).detail?.tabId;
      if (typeof tabId === "string" && tabId && store.guardTabClose(tabId)) {
        setPendingCloseTabId(tabId);
      }
    };
    const onRequestClosePane = (event: Event) => {
      const paneId = (event as CustomEvent<{ paneId?: unknown }>).detail
        ?.paneId;
      if (
        typeof paneId === "string" &&
        paneId &&
        store.guardPaneClose(paneId)
      ) {
        setPendingClosePaneId(paneId);
      }
    };
    window.addEventListener(REQUEST_CLOSE_TAB_EVENT, onRequestClose);
    window.addEventListener(REQUEST_CLOSE_PANE_EVENT, onRequestClosePane);
    return () => {
      window.removeEventListener(REQUEST_CLOSE_TAB_EVENT, onRequestClose);
      window.removeEventListener(REQUEST_CLOSE_PANE_EVENT, onRequestClosePane);
    };
  }, []);

  if (!focusedWs) return null;

  const overlays = (
    <>
      <TabContextMenu
        state={menu}
        pinned={!!menu && pinnedTabIds.has(menu.tab.tab_id)}
        onClose={() => setMenu(null)}
        onFocus={(tab) => {
          store.focusTab(tab.tab_id);
        }}
        onRename={(tab) => setPendingRenameTab(tab)}
        onTogglePin={(tab, pinned) =>
          setTabPinned(s.activeConnectionId, tab.tab_id, pinned)
        }
        onShowAsOverlay={(tab) => void store.markOverlayTab(tab.tab_id)}
        onCloseTab={(tab) => setPendingCloseTabId(tab.tab_id)}
        createReason={createReason}
        onCreateTab={() => {
          store.createTab(focusedWs.workspace_id);
        }}
      />
      <ConfirmDialog
        open={!!pendingCloseTabId}
        title="Close Tab"
        message={`${
          pendingCloseTabName
            ? `Close "${pendingCloseTabName}"?`
            : "Close this tab?"
        }${pendingCloseDraftWarning}`}
        confirmLabel="Close"
        danger
        onClose={() => setPendingCloseTabId(null)}
        onConfirm={() => {
          if (pendingCloseTabId) {
            store.closeTab(pendingCloseTabId);
          }
        }}
      />
      <ConfirmDialog
        open={!!pendingClosePane}
        title="Close Pane"
        message={`Close this terminal pane?${pendingClosePaneDraftWarning}`}
        confirmLabel="Close"
        danger
        onClose={() => setPendingClosePaneId(null)}
        onConfirm={() => {
          if (!pendingClosePane) return;
          store.closePane(pendingClosePane.pane_id);
        }}
      />
      <TextInputDialog
        open={!!pendingRenameTab}
        title="Rename Tab"
        label="Name"
        initialValue={tabName(pendingRenameTab ?? undefined)}
        submitLabel="Rename"
        onClose={() => setPendingRenameTab(null)}
        onSubmit={(label) => {
          const value = label.trim();
          if (pendingRenameTab && value) {
            store.renameTab(pendingRenameTab.tab_id, value);
          }
          setPendingRenameTab(null);
        }}
      />
    </>
  );

  return (
    <>
      {showTabStrip ? (
        <div className="tabbar">
          <div
            ref={stripScroll.ref}
            className="tabbar-tabs"
            data-overflow-start={stripScroll.overflow.start || undefined}
            data-overflow-end={stripScroll.overflow.end || undefined}
          >
            {tabs.map((t) => {
              const name = tabName(t);
              const agentSummary = summarizeTabAgents(s.panes, t.tab_id);
              const pinned = pinnedTabIds.has(t.tab_id);
              const reorderHandlers = reorder.handlers(t.tab_id);
              return (
                <div
                  key={t.tab_id}
                  data-tab-id={t.tab_id}
                  ref={reorder.register(t.tab_id)}
                  {...reorderHandlers}
                  onPointerDown={
                    s.tabMoveSupported
                      ? reorderHandlers.onPointerDown
                      : undefined
                  }
                  className={`tabbar-tab ${t.focused ? "is-active" : ""} ${
                    pinned ? "is-pinned" : ""
                  }`}
                  onClick={() => {
                    store.focusTab(t.tab_id);
                  }}
                  onDoubleClick={(e) => {
                    if (
                      (e.target as Element).closest("button") ||
                      e.currentTarget.matches(".is-dragging, .is-settling")
                    )
                      return;
                    e.preventDefault();
                    setPendingRenameTab(t);
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setMenu({ tab: t, x: e.clientX, y: e.clientY });
                  }}
                  title={name}
                >
                  {agentSummary ? (
                    <span
                      className="tabbar-agent-marker"
                      title={`${agentSummary.primaryAgent} · ${agentSummary.status}${
                        agentSummary.additionalAgents > 0
                          ? ` · ${agentSummary.additionalAgents} more agent${
                              agentSummary.additionalAgents === 1 ? "" : "s"
                            }`
                          : ""
                      }`}
                      aria-label={`${agentSummary.primaryAgent}, status ${agentSummary.status}`}
                    >
                      <AgentStatusIcon
                        agent={agentSummary.primaryAgent}
                        status={agentSummary.status}
                      />
                      {agentSummary.additionalAgents > 0 ? (
                        <span className="tabbar-agent-more">
                          +{agentSummary.additionalAgents}
                        </span>
                      ) : null}
                    </span>
                  ) : (
                    <SquareTerminal
                      className="tabbar-terminal-icon"
                      size={15}
                      aria-hidden="true"
                    />
                  )}
                  <TabLongPressTarget
                    tab={t}
                    onOpenMenu={(x, y) => setMenu({ tab: t, x, y })}
                  >
                    <span className="tabbar-name">{name}</span>
                  </TabLongPressTarget>
                  {pinned ? (
                    <Pin
                      className="tabbar-pin"
                      size={11}
                      fill="currentColor"
                      aria-label="Pinned"
                    />
                  ) : (
                    <button
                      className="tabbar-close"
                      onClick={(e) => {
                        e.stopPropagation();
                        setPendingCloseTabId(t.tab_id);
                      }}
                      title="Close tab"
                      aria-label={"Close " + name}
                    >
                      <X size={13} />
                    </button>
                  )}
                </div>
              );
            })}
          </div>
          {/* Outside the scrolling strip so it stays reachable with many tabs. */}
          <button
            className="tabbar-add"
            aria-label="New tab"
            onClick={() => {
              store.createTab(focusedWs.workspace_id);
            }}
            disabled={!!createReason}
            title={createReason ?? shortcutTitle("New tab", "tab.create")}
          >
            <Plus size={16} />
          </button>
          <div className="tabbar-utilities">
            <button
              type="button"
              className={inspectorOpen ? "is-active" : ""}
              aria-label={
                inspectorOpen
                  ? "Close Workspace Inspector"
                  : "Open Workspace Inspector"
              }
              aria-expanded={inspectorOpen}
              title={shortcutTitle(
                inspectorOpen
                  ? "Close Workspace Inspector"
                  : "Open Workspace Inspector",
                "inspector.toggle",
              )}
              onClick={onToggleInspector}
            >
              <PanelRight size={14} />
              <span className="tabbar-action-label">Inspector</span>
              {changedCount > 0 ? (
                <span className="tabbar-change-count">{changedCount}</span>
              ) : null}
            </button>
            <button
              type="button"
              className={annotationsOpen ? "is-active" : ""}
              aria-label={annotationsOpen ? "Close threads" : "Open threads"}
              aria-expanded={annotationsOpen}
              title={shortcutTitle(
                annotationsOpen ? "Close threads" : "Open threads",
                "annotations.toggle",
              )}
              onClick={onToggleAnnotations}
            >
              <MessageSquareText size={14} />
              <span className="tabbar-action-label">Threads</span>
              {annotationCount > 0 ? (
                <span className="tabbar-change-count">{annotationCount}</span>
              ) : null}
            </button>
            {onToggleReview ? (
              <button
                type="button"
                aria-label="Review this branch"
                title={shortcutTitle("Review this branch", "review.toggle")}
                onClick={onToggleReview}
              >
                <GitPullRequestArrow size={14} />
                <span className="tabbar-action-label">Review</span>
              </button>
            ) : null}
          </div>
        </div>
      ) : null}
      {createPortal(overlays, document.body)}
    </>
  );
}

function TabLongPressTarget({
  tab,
  children,
  onOpenMenu,
}: {
  tab: Tab;
  children: React.ReactNode;
  onOpenMenu: (x: number, y: number) => void;
}) {
  // Touch long-press opens the same menu as desktop right-click.
  const longPressTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const longPressStart = useRef<{ x: number; y: number } | null>(null);
  const longPressTriggered = useRef(false);

  const clearLongPressTimer = () => {
    if (!longPressTimer.current) return;
    clearTimeout(longPressTimer.current);
    longPressTimer.current = null;
  };

  useEffect(() => clearLongPressTimer, []);

  return (
    <span
      className="tabbar-name-hit"
      role="button"
      tabIndex={0}
      aria-pressed={tab.focused}
      onMouseDown={(event) => event.preventDefault()}
      onKeyDown={(event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          void store.focusTab(tab.tab_id);
        }
      }}
      onClick={(e) => {
        if (!longPressTriggered.current) return;
        longPressTriggered.current = false;
        e.preventDefault();
        e.stopPropagation();
      }}
      onPointerDown={(e) => {
        if (e.pointerType === "mouse") return;
        longPressTriggered.current = false;
        longPressStart.current = { x: e.clientX, y: e.clientY };
        clearLongPressTimer();
        longPressTimer.current = setTimeout(() => {
          longPressTriggered.current = true;
          onOpenMenu(e.clientX, e.clientY);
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
      onPointerUp={clearLongPressTimer}
      onPointerCancel={clearLongPressTimer}
      onPointerLeave={clearLongPressTimer}
      title={tab.tab_id}
    >
      {children}
    </span>
  );
}

function TabContextMenu({
  state,
  pinned,
  onClose,
  onFocus,
  onRename,
  onTogglePin,
  onShowAsOverlay,
  onCloseTab,
  onCreateTab,
  createReason,
}: {
  state: TabMenuState | null;
  pinned: boolean;
  onClose: () => void;
  onFocus: (tab: Tab) => void;
  onRename: (tab: Tab) => void;
  onTogglePin: (tab: Tab, pinned: boolean) => void;
  onShowAsOverlay: (tab: Tab) => void;
  onCloseTab: (tab: Tab) => void;
  onCreateTab: () => void;
  createReason: string | null;
}) {
  const ref = useRef<HTMLDivElement>(null);

  // Keep the floating menu tied to the current interaction.
  useEffect(() => {
    if (!state) return;
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    const t = setTimeout(() => {
      window.addEventListener("mousedown", onDown);
      window.addEventListener("keydown", onKey);
      window.addEventListener("scroll", onClose, true);
    }, 0);
    return () => {
      clearTimeout(t);
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("scroll", onClose, true);
    };
  }, [state, onClose]);

  if (!state) return null;

  const items = [
    { label: "Focus tab", action: () => onFocus(state.tab) },
    { label: "Rename tab...", action: () => onRename(state.tab) },
    {
      label: pinned ? "Unpin tab" : "Pin tab",
      action: () => onTogglePin(state.tab, !pinned),
    },
    {
      label: "Show as overlay",
      title: shortcutTitle(
        "Float this tab above the others; one overlay tab per Space",
        "overlay.toggle",
      ),
      action: () => onShowAsOverlay(state.tab),
    },
    { label: "Create tab", action: onCreateTab, reason: createReason },
    {
      label: "Close tab",
      danger: true,
      action: () => onCloseTab(state.tab),
      reason: pinned ? PINNED_TAB_CLOSE_REASON : null,
    },
  ];
  const menuMargin = 8;
  const menuWidth = 200;
  const style: React.CSSProperties = {
    position: "fixed",
    left: Math.max(
      menuMargin,
      Math.min(state.x, window.innerWidth - menuWidth - menuMargin),
    ),
    top: Math.max(
      menuMargin,
      Math.min(state.y, window.innerHeight - items.length * 34 - menuMargin),
    ),
    zIndex: 1000,
  };

  return (
    <div ref={ref} className="context-menu" style={style}>
      {items.map((item) => (
        <button
          key={item.label}
          disabled={!!item.reason}
          title={item.reason ?? item.title}
          className={`context-menu-item ${item.danger ? "is-danger" : ""}`}
          onClick={() => {
            onClose();
            item.action();
          }}
        >
          {item.label}
        </button>
      ))}
    </div>
  );
}

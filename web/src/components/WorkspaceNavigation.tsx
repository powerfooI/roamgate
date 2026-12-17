import { ChevronDown, MessagesSquare, SquareTerminal } from "lucide-react";
import { useId } from "react";
import { INSPECTOR_VIEW_NAMES } from "../inspectorCommands";
import {
  updateLayoutPreferences,
  useLayoutPreferences,
} from "../layoutPreferences";
import { formatShortcut } from "../shortcutBindings";
import { shortcutTitle, useShortcutPreferences } from "../shortcutPreferences";
import type { Workspace } from "../types";
import type { InspectorView } from "../workspaceResource";
import { workspaceChangeCount } from "../workspaceTreeBadges";
import { VIEW_TABS } from "./workspaceViews";
import "./WorkspaceNavigation.css";

type View = InspectorView | "session";
const views: View[] = ["session", ...INSPECTOR_VIEW_NAMES];

export function WorkspaceNavigation({
  active,
  workspace,
  chat,
  historyAvailable,
  workCount,
  workTitle,
  onSelect,
}: {
  active: View;
  workspace: Workspace;
  chat: boolean;
  historyAvailable: boolean;
  workCount: number;
  workTitle?: string;
  onSelect: (view: View) => void;
}) {
  const listId = useId();
  const { mobile, preferences } = useLayoutPreferences();
  const collapsed = !mobile && preferences.desktopViewsCollapsed;
  const { preset, platform } = useShortcutPreferences();
  const changes = workspaceChangeCount(workspace.worktree?.git_status);
  const session = {
    label: chat ? "Chat" : "Terminal",
    icon: chat ? MessagesSquare : SquareTerminal,
    shortcut: "terminal.focus" as const,
  };
  const current = active === "session" ? session : VIEW_TABS[active];

  return (
    <nav className="workspace-navigation" aria-label="Workspace views">
      {!mobile && (
        <button
          type="button"
          className="workspace-views-toggle"
          aria-expanded={!collapsed}
          aria-controls={listId}
          title={
            collapsed ? "Expand workspace views" : "Collapse workspace views"
          }
          onClick={() =>
            updateLayoutPreferences({ desktopViewsCollapsed: !collapsed })
          }
        >
          Views
          {collapsed && (
            <span>
              <current.icon size={14} aria-hidden="true" />
              {current.label}
            </span>
          )}
          <ChevronDown size={15} aria-hidden="true" />
        </button>
      )}
      <div className="workspace-view-list" id={listId} hidden={collapsed}>
        {views.map((view) => {
          // On phones the rail only shows above the session. History is the
          // Chat control in the input bar.
          if (mobile && (view === "session" || view === "history")) return null;
          if (view === "history" && !historyAvailable && active !== view)
            return null;
          const {
            label,
            icon: Icon,
            shortcut,
          } = view === "session" ? session : VIEW_TABS[view];
          const binding = shortcut && preset.bindings[shortcut][0];
          const badge =
            view === "changes" ? changes : view === "work" ? workCount : 0;
          return (
            <button
              type="button"
              key={view}
              aria-current={active === view ? "page" : undefined}
              aria-description={view === "work" ? workTitle : undefined}
              title={shortcut ? shortcutTitle(label, shortcut) : label}
              onClick={() => onSelect(view)}
            >
              <Icon size={17} aria-hidden="true" />
              <span>{label}</span>
              {badge > 0 ? (
                <span className="workspace-view-count">{badge}</span>
              ) : !mobile && binding ? (
                <kbd aria-hidden="true">
                  {formatShortcut(binding, platform)}
                </kbd>
              ) : null}
            </button>
          );
        })}
      </div>
    </nav>
  );
}

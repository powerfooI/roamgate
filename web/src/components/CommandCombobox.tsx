import { useCloseGlobalMenuForDialog } from "./useCloseGlobalMenuForDialog";
import {
  isLaunchOffered,
  switchSessionProfile,
  useSessionProfileEntry,
} from "../sessionProfiles";
import { useConnectionClient } from "../useConnectionClient";
import {
  shortcutMatches,
  shortcutTitle,
  shortcutLabel,
  useShortcutPreferences,
} from "../shortcutPreferences";
import { formatShortcut } from "../shortcutBindings";
import { appKeyInMessageBox } from "../messageBoxKeys";
import { USAGE_ENTRY, openUsageView } from "../usageViewOpen";
import {
  ACTIVITY_ENTRY,
  activityViewForSearch,
  openActivityTimeline,
} from "../activityTimelineOpen";
import { ARCHIVE_SEARCH_ENTRY, openArchiveSearch } from "../archiveSearchOpen";
import { askCompanion, callCompanion } from "../companionCallOpen";
import {
  MR_REVIEWS_ENTRY,
  openMrReviewByKey,
  openMrReviews,
} from "../mrReviewsOpen";
import { latestMrInbox, loadMrInbox } from "../mrReviews";
import { openWork, WORK_ENTRY } from "../workOpen";
import { forgeRefLabel } from "../../../shared/forge";
import { voiceFronting } from "../voiceFrontFlag";
import { endpointCreationReason } from "../store";
import { useEffect, useMemo, useState } from "react";
import {
  ArrowDown,
  Gauge,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  FileDiff,
  FileText,
  Folder,
  FolderInput,
  FolderOutput,
  FolderPlus,
  FolderOpen,
  GitCommitHorizontal,
  GitBranch,
  Keyboard,
  ListChecks,
  ChartGantt,
  FileSearch,
  MessageCircleQuestionMark,
  PhoneCall,
  Maximize2,
  MoveDown,
  MoveLeft,
  MoveRight,
  MoveUp,
  PanelTop,
  Search,
  PictureInPicture2,
  SplitSquareHorizontal,
  SplitSquareVertical,
  Waypoints,
  X,
  ClipboardList,
  GitPullRequest,
} from "lucide-react";
import { shallowEqual, store, useStoreSelector } from "../store";
import { canForwardPorts } from "../portForwarding";
import {
  terminalComposerCloseWarning,
  terminalComposerDraftPaneIds,
} from "../terminalComposer";
import type { FileExplorerEntry, Pane, Tab, Workspace } from "../types";
import { basename, shortId } from "../utils";
import { luckyWorktreeBranchName } from "../luckyName";
import { ConfirmDialog, TextInputDialog } from "./ModalDialogs";
import { WorktreeHooksDialog } from "./WorktreeHooksDialog";
import { WorktreeLocationDialog } from "./WorktreeLocationDialog";
import { WorktreeOpenDialog } from "./WorktreeOpenDialog";
import { AgentIcon } from "./AgentIcon";
import {
  accountTag,
  sessionAccountOf,
  useSessionAccounts,
} from "../sessionAccounts";
import { requestAgentTasks } from "../agentTasksOpen";
import {
  findWorkspaceNode,
  workspaceRefFor,
} from "../../../shared/workspaceTree";
import {
  applyWorkspaceTreeOps,
  requestWorkspaceArrange,
  useWorkspaceTree,
} from "../workspaceTreeStore";
import {
  type ActionDefinition,
  type ActionGroupDefinition,
  ActionList,
} from "./ActionList";
import { Popover, PopoverContent, PopoverTrigger } from "./ui/popover";
import { canCreateWorktree, worktreeCreationSource } from "../worktree";
import { WorktreeLifecycleDialog } from "./WorktreeLifecycleDialog";

/** Fired on window when Cmd+K opens the menu, so overlays above it close. */
export const COMMAND_MENU_OPENING = "roamgate:command-menu-opening";

export {
  commandFilter,
  commandNumberedActions,
  commandNumberShortcutIndex,
  commandNumberShortcutTarget,
  normalizeSearchText,
  runCommandNumberShortcut,
} from "./ActionList";

type TextAction =
  | { type: "rename-workspace"; workspace: Workspace }
  | { type: "rename-tab"; tab: Tab }
  | { type: "create-worktree"; workspace: Workspace }
  | { type: "forward-port" };

/** The inbox as last read, read once more when a search starts. */
function useMrInboxForSearch(search: string) {
  const [inbox, setInbox] = useState(latestMrInbox);
  const searching = search.trim().length > 0;
  useEffect(() => {
    if (!searching) return;
    let live = true;
    loadMrInbox({ viewer: false }).then(
      (next) => live && setInbox(next),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [searching]);
  return inbox;
}
function isTypingTarget(target: EventTarget | null) {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  return ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName);
}

function tabName(tab?: Tab) {
  if (!tab) return "";
  return tab.label && tab.label !== String(tab.number)
    ? tab.label
    : `Tab ${tab.number}`;
}

function workspaceName(workspace?: Workspace) {
  return workspace?.label || workspace?.workspace_id || "";
}

function agentName(pane: Pane) {
  return [
    pane.agent || "Agent",
    basename(pane.foreground_cwd || pane.cwd),
    shortId(pane.pane_id),
  ]
    .filter(Boolean)
    .join(" · ");
}

function pathLeaf(path: string) {
  return path.split("/").filter(Boolean).pop() ?? path;
}

export function commandPathQuery(value: string) {
  const trimmed = value.trim();
  if (!trimmed || /\s/.test(trimmed)) return "";
  const normalized = trimmed
    .replace(/\\/g, "/")
    .replace(/^\.\/+/, "")
    .replace(/\/+$/, "");
  if (!normalized) return "";
  if (
    normalized.includes("/") ||
    normalized.startsWith(".") ||
    /\.[^/]+$/.test(normalized)
  ) {
    return normalized;
  }
  return "";
}

export function CommandCombobox({
  onCreateWorkspace,
  onOpenFileExplorer,
  onOpenFile,
  onOpenDiffViewer,
  onShowShortcuts,
}: {
  onCreateWorkspace: () => void;
  onOpenFileExplorer?: (workspaceId?: string) => void;
  onOpenFile?: (workspaceId: string, entry: FileExplorerEntry) => void;
  onOpenDiffViewer?: (workspaceId?: string) => void;
  onShowShortcuts?: () => void;
}) {
  const { preset, platform } = useShortcutPreferences();
  const menuShortcut = preset.bindings["command.menu"][0];
  const workspaceTree = useWorkspaceTree();
  const s = useStoreSelector(
    (state) => ({
      activeConnectionId: state.activeConnectionId,
      connectionGeneration: state.connectionGeneration,
      connections: state.connections,
      forwards: state.forwards,
      layout: state.layout,
      panes: state.panes,
      selectedPaneId: state.selectedPaneId,
      tabs: state.tabs,
      overlayTabs: state.overlayTabs,
      overlayOpen: state.overlayOpen,
      workspaces: state.workspaces,
      endpointAvailability: state.endpointAvailability,
    }),
    shallowEqual,
  );
  const [open, setOpen] = useState(false);
  useCloseGlobalMenuForDialog(open, setOpen);
  const [search, setSearch] = useState("");
  const [openWorktreeWorkspaceId, setOpenWorktreeWorkspaceId] = useState<
    string | null
  >(null);
  const [worktreeHooksWorkspaceId, setWorktreeHooksWorkspaceId] = useState<
    string | null
  >(null);
  const [locationWorkspaceId, setLocationWorkspaceId] = useState<string | null>(
    null,
  );
  const [lifecycleWorkspaceId, setLifecycleWorkspaceId] = useState<
    string | null
  >(null);
  const [textAction, setTextAction] = useState<TextAction | null>(null);
  const [pendingCloseWorkspace, setPendingCloseWorkspace] =
    useState<Workspace | null>(null);
  const [pendingCloseTab, setPendingCloseTab] = useState<Tab | null>(null);
  const [pendingClosePane, setPendingClosePane] = useState<Pane | null>(null);
  const [pendingRemoveWorktree, setPendingRemoveWorktree] =
    useState<Workspace | null>(null);

  const composerDraftWarningFor = (paneIds: string[]) =>
    terminalComposerCloseWarning(
      terminalComposerDraftPaneIds(
        s.activeConnectionId,
        s.connectionGeneration,
        paneIds,
      ).length,
    );

  const focusedWorkspace = s.workspaces.find((w) => w.focused);
  const activeTab =
    s.tabs.find((t) => t.tab_id === focusedWorkspace?.active_tab_id) ??
    s.tabs.find((t) => t.focused);
  const activePane =
    s.panes.find((p) => p.pane_id === s.selectedPaneId) ??
    s.panes.find((p) => p.pane_id === s.layout?.focused_pane_id) ??
    s.panes.find((p) => p.tab_id === activeTab?.tab_id && p.focused) ??
    s.panes.find((p) => p.tab_id === activeTab?.tab_id);
  const profileClient = useConnectionClient();
  const sessionAccounts = useSessionAccounts();
  const profileEntry = useSessionProfileEntry(
    profileClient.connectionId,
    activePane?.pane_id ?? null,
  );
  const agents = useMemo(
    () =>
      s.panes
        .filter((p) => p.agent && p.agent_status !== "unknown")
        .sort((a, b) => agentName(a).localeCompare(agentName(b))),
    [s.panes],
  );
  const focusedWorkspaceTabs = useMemo(
    () =>
      s.tabs.filter(
        (tab) => tab.workspace_id === focusedWorkspace?.workspace_id,
      ),
    [focusedWorkspace?.workspace_id, s.tabs],
  );
  const activeAgent =
    activePane && activePane.agent && activePane.agent_status !== "unknown"
      ? activePane
      : null;
  const mainWorktreeWorkspaces = useMemo(
    () =>
      s.workspaces
        .filter(canCreateWorktree)
        .sort((a, b) => a.number - b.number),
    [s.workspaces],
  );
  const focusedWorktreeSource = useMemo(
    () =>
      focusedWorkspace
        ? worktreeCreationSource(s.workspaces, focusedWorkspace)
        : undefined,
    [focusedWorkspace, s.workspaces],
  );
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // The pane switcher owns K even when its held modifiers match this
      // shortcut. Both handlers run on window, so listener order cannot decide.
      // The shortcut first: a page-wide query on every key typed costs a
      // long chat's page more than the key itself.
      if (e.defaultPrevented || !shortcutMatches(e, "command.menu") || e.repeat)
        return;
      if (
        document.querySelector(
          ".configuration-page, .modal-backdrop, .pane-jump-backdrop",
        )
      )
        return;
      // A message box (composer, review comment) lets it through: it edits
      // nothing there.
      if (
        isTypingTarget(e.target) &&
        !(e.target as HTMLElement).closest(".command-popover, .xterm") &&
        !appKeyInMessageBox(e)
      )
        return;
      e.preventDefault();
      e.stopPropagation();
      // The menu draws under the review overlay: put the review away.
      window.dispatchEvent(new Event(COMMAND_MENU_OPENING));
      setOpen((value) => {
        const next = !value;
        if (!next) setSearch("");
        return next;
      });
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  const run = (fn: () => void) => {
    setOpen(false);
    setSearch("");
    fn();
  };

  const submitTextAction = (value: string) => {
    const action = textAction;
    const trimmed = value.trim();
    if (!action) return;
    if (!trimmed) {
      setTextAction(null);
      return;
    }
    if (action.type === "rename-workspace") {
      store.renameWorkspace(action.workspace.workspace_id, trimmed);
    } else if (action.type === "rename-tab") {
      store.renameTab(action.tab.tab_id, trimmed);
    } else if (action.type === "create-worktree") {
      store.createWorktree(action.workspace.workspace_id, trimmed);
    } else if (action.type === "forward-port") {
      const port = Number(trimmed);
      if (!Number.isInteger(port) || port < 1 || port > 65535) {
        store.notify({
          kind: "error",
          message: "Invalid port",
          detail: `${trimmed} is not a port between 1 and 65535.`,
        });
      } else {
        void store
          .openForward(port)
          .then((forward) => {
            if (!forward) return;
            store.notify({
              kind: "info",
              message: `Forwarding port ${port}`,
              detail:
                forward.local_port === port
                  ? `Reachable at http://localhost:${port}`
                  : `Port ${port} was taken here, so it is at http://localhost:${forward.local_port}`,
            });
          })
          .catch((error: unknown) =>
            store.notify({
              kind: "error",
              message: "Port forwarding failed",
              detail: error instanceof Error ? error.message : String(error),
            }),
          );
      }
    }
    setTextAction(null);
  };

  const textDialogProps =
    textAction?.type === "rename-workspace"
      ? {
          title: "Rename Workspace",
          label: "Name",
          initialValue: workspaceName(textAction.workspace),
          submitLabel: "Rename",
        }
      : textAction?.type === "rename-tab"
        ? {
            title: "Rename Tab",
            label: "Name",
            initialValue: tabName(textAction.tab),
            submitLabel: "Rename",
          }
        : textAction?.type === "create-worktree"
          ? {
              title: "New Worktree",
              label: "Branch",
              initialValue: luckyWorktreeBranchName,
              placeholder: "my-branch",
              submitLabel: "Create",
            }
          : textAction?.type === "forward-port"
            ? {
                title: "Forward a Port",
                label: "Remote port",
                initialValue: "",
                placeholder: "5173",
                submitLabel: "Forward",
              }
            : null;

  const allWorkspaces = [...s.workspaces].sort((a, b) => a.number - b.number);
  const otherWorkspaces = focusedWorkspace
    ? allWorkspaces.filter(
        (workspace) => workspace.workspace_id !== focusedWorkspace.workspace_id,
      )
    : allWorkspaces;

  const currentActions: ActionDefinition[] = [];
  if (focusedWorkspace && focusedWorktreeSource) {
    currentActions.push({
      key: "current-new-worktree",
      icon: <GitBranch size={15} />,
      title: "New worktree",
      detail:
        focusedWorktreeSource.worktree?.checkout_path ??
        workspaceName(focusedWorktreeSource),
      keywords: [
        "create worktree",
        "add worktree",
        "branch",
        "new branch",
        workspaceName(focusedWorkspace),
        workspaceName(focusedWorktreeSource),
      ],
      run: () =>
        setTextAction({
          type: "create-worktree",
          workspace: focusedWorktreeSource,
        }),
    });
  }
  if (focusedWorkspace) {
    currentActions.push({
      key: "current-file-explorer",
      icon: <FolderOpen size={15} />,
      title: "Open file explorer",
      detail:
        focusedWorkspace.worktree?.checkout_path ??
        focusedWorkspace.cwd ??
        workspaceName(focusedWorkspace),
      keywords: [
        "files",
        "file browser",
        "file tree",
        "explorer",
        "browse repository",
      ],
      run: () => onOpenFileExplorer?.(focusedWorkspace.workspace_id),
    });
    currentActions.push({
      key: "current-diff-viewer",
      icon: <FileDiff size={15} />,
      title: "Open Diff Viewer",
      detail:
        focusedWorkspace.worktree?.checkout_path ??
        focusedWorkspace.cwd ??
        workspaceName(focusedWorkspace),
      keywords: [
        "diff",
        "diff viewer",
        "changes",
        "git diff",
        "changed files",
        "source control",
      ],
      run: () => onOpenDiffViewer?.(focusedWorkspace.workspace_id),
    });
  }
  if (focusedWorkspace) {
    // Herdr resolves the repository from the workspace on demand, so this
    // works for a plain workspace in a Git checkout too (see ContextMenu).
    currentActions.push({
      key: "current-open-worktree",
      icon: <FolderOpen size={15} />,
      title: "Open worktree",
      detail: workspaceName(focusedWorkspace),
      keywords: ["existing worktree", "open existing", "checkout", "branch"],
      run: () => setOpenWorktreeWorkspaceId(focusedWorkspace.workspace_id),
    });
    currentActions.push({
      key: "current-worktree-location",
      icon: <FolderOpen size={15} />,
      title: "Worktree location",
      detail: workspaceName(focusedWorkspace),
      keywords: [
        "worktree directory",
        "worktree path",
        "where worktrees are created",
        "worktree folder",
      ],
      run: () => setLocationWorkspaceId(focusedWorkspace.workspace_id),
    });
  }
  if (focusedWorkspace?.worktree) {
    currentActions.push({
      key: "current-worktree-lifecycle",
      icon: <GitCommitHorizontal size={15} />,
      title: "Open worktree lifecycle",
      detail: focusedWorkspace.worktree.repo_name,
      keywords: [
        "worktree center",
        "manage worktrees",
        "repository lifecycle",
        "git worktree status",
        "hooks auto sync",
      ],
      run: () => setLifecycleWorkspaceId(focusedWorkspace.workspace_id),
    });
    currentActions.push({
      key: "current-worktree-hooks",
      icon: <GitBranch size={15} />,
      title: "Worktree hooks",
      detail: focusedWorkspace.worktree.repo_name,
      keywords: ["hook config", "hooks config", "paseo", "setup teardown"],
      run: () => setWorktreeHooksWorkspaceId(focusedWorkspace.workspace_id),
    });
    if (focusedWorkspace.worktree.is_linked_worktree) {
      currentActions.push({
        key: "current-remove-worktree",
        icon: <X size={15} />,
        title: "Remove worktree",
        detail: focusedWorkspace.worktree.checkout_path,
        keywords: [
          "delete worktree",
          "close worktree",
          "teardown worktree",
          "remove branch",
          workspaceName(focusedWorkspace),
          focusedWorkspace.worktree.repo_name,
        ],
        danger: true,
        run: () => setPendingRemoveWorktree(focusedWorkspace),
      });
    }
  }
  if (activeTab && focusedWorkspace) {
    currentActions.push({
      key: "current-create-tab",
      icon: <PanelTop size={15} />,
      title: "Create tab",
      detail: workspaceName(focusedWorkspace),
      keywords: ["new tab", "add tab", "open tab"],
      disabledReason: endpointCreationReason(
        store.get(),
        "tab.create",
        focusedWorkspace.workspace_id,
      ),
      run: () => store.createTab(focusedWorkspace.workspace_id),
    });
  }
  if (activePane) {
    currentActions.push({
      key: "current-toggle-pane-zoom",
      icon: <Maximize2 size={15} />,
      title: "Toggle pane zoom",
      detail: shortId(activePane.pane_id),
      keywords: ["maximize pane", "unmaximize pane", "zoom pane", "full pane"],
      run: () => store.zoomPane(activePane.pane_id),
    });
  }

  const directPathQuery = commandPathQuery(search);
  const fileActions: ActionDefinition[] =
    focusedWorkspace && onOpenFile && directPathQuery
      ? [
          {
            key: `quick-open-path-${focusedWorkspace.workspace_id}-${directPathQuery}`,
            icon: <FileText size={15} />,
            title: `Open path: ${pathLeaf(directPathQuery)}`,
            detail: directPathQuery,
            keywords: [
              "quick open",
              "open file",
              "open path",
              "file explorer",
              "preview file",
              directPathQuery,
              pathLeaf(directPathQuery),
            ],
            run: () =>
              onOpenFile(focusedWorkspace.workspace_id, {
                name: pathLeaf(directPathQuery),
                path: directPathQuery,
                type: "file",
                size: 0,
                mtime_ms: 0,
                hidden: pathLeaf(directPathQuery).startsWith("."),
              }),
          },
        ]
      : [];

  const focusedWorkspaceNode = focusedWorkspace
    ? findWorkspaceNode(
        workspaceTree,
        workspaceRefFor(s.activeConnectionId, focusedWorkspace),
      )
    : undefined;
  const workspaceActions: ActionDefinition[] = [
    {
      key: "create-workspace",
      icon: <FolderPlus size={15} />,
      title: "Create workspace",
      detail: "Open a new Herdr workspace",
      keywords: ["new workspace", "add workspace", "open workspace"],
      run: onCreateWorkspace,
    },
    {
      key: "new-workspace-group",
      icon: <Folder size={15} />,
      title: "New workspace group",
      detail: "A label to arrange workspaces under",
      keywords: ["group workspaces", "folder", "arrange workspaces"],
      run: () => requestWorkspaceArrange({ type: "new-group" }),
    },
    ...(focusedWorkspace
      ? [
          {
            key: "move-workspace-into",
            icon: <FolderInput size={15} />,
            title: "Move workspace into…",
            detail: workspaceName(focusedWorkspace),
            keywords: ["nest workspace", "group workspace", "arrange"],
            run: () =>
              requestWorkspaceArrange({
                type: "move-into",
                connectionId: s.activeConnectionId,
                workspace: focusedWorkspace,
              }),
          },
          ...(focusedWorkspaceNode?.parent
            ? [
                {
                  key: "move-workspace-out",
                  icon: <FolderOutput size={15} />,
                  title: "Move workspace out",
                  detail: workspaceName(focusedWorkspace),
                  keywords: ["unnest workspace", "usual place", "arrange"],
                  run: () =>
                    void applyWorkspaceTreeOps([
                      {
                        op: "move",
                        subject: { node: focusedWorkspaceNode.id },
                        parent: null,
                      },
                    ]),
                },
              ]
            : []),
          {
            key: "rename-workspace",
            icon: <PanelTop size={15} />,
            title: "Rename workspace",
            detail: workspaceName(focusedWorkspace),
            keywords: ["edit workspace", "workspace name"],
            run: () =>
              setTextAction({
                type: "rename-workspace",
                workspace: focusedWorkspace,
              }),
          },
          {
            key: "close-workspace",
            icon: <X size={15} />,
            title: "Close workspace",
            detail: workspaceName(focusedWorkspace),
            keywords: [
              "delete workspace",
              "remove workspace",
              "close current workspace",
            ],
            danger: true,
            run: () => setPendingCloseWorkspace(focusedWorkspace),
          },
        ]
      : []),
    ...otherWorkspaces.map((workspace) => ({
      key: `focus-workspace-${workspace.workspace_id}`,
      icon: <PanelTop size={15} />,
      title: `Focus workspace: ${workspaceName(workspace)}`,
      detail: workspace.workspace_id,
      keywords: [
        "switch workspace",
        "open workspace",
        workspaceName(workspace),
      ],
      run: () => store.focusWorkspace(workspace.workspace_id),
    })),
  ];

  const worktreeActions: ActionDefinition[] = [];
  for (const workspace of mainWorktreeWorkspaces.filter(
    (workspace) =>
      workspace.workspace_id !== focusedWorktreeSource?.workspace_id,
  )) {
    worktreeActions.push({
      key: `new-worktree-${workspace.workspace_id}`,
      icon: <GitBranch size={15} />,
      title:
        workspace.workspace_id === focusedWorkspace?.workspace_id
          ? "New worktree"
          : `New worktree: ${workspaceName(workspace)}`,
      detail: workspace.worktree?.checkout_path,
      keywords: [
        "create worktree",
        "add worktree",
        "new branch",
        "branch",
        workspaceName(workspace),
        workspace.worktree?.repo_name ?? "",
      ],
      run: () =>
        setTextAction({
          type: "create-worktree",
          workspace,
        }),
    });
  }
  for (const workspace of allWorkspaces.filter(
    (workspace) =>
      workspace.worktree &&
      workspace.workspace_id !== focusedWorkspace?.workspace_id,
  )) {
    worktreeActions.push({
      key: `open-worktree-${workspace.workspace_id}`,
      icon: <FolderOpen size={15} />,
      title:
        workspace.workspace_id === focusedWorkspace?.workspace_id
          ? "Open worktree"
          : `Open worktree: ${workspaceName(workspace)}`,
      detail: workspace.worktree?.checkout_path,
      keywords: [
        "existing worktree",
        "open existing",
        "checkout",
        "branch",
        workspaceName(workspace),
        workspace.worktree?.repo_name ?? "",
      ],
      run: () => setOpenWorktreeWorkspaceId(workspace.workspace_id),
    });
    worktreeActions.push({
      key: `worktree-hooks-${workspace.workspace_id}`,
      icon: <GitBranch size={15} />,
      title:
        workspace.workspace_id === focusedWorkspace?.workspace_id
          ? "Worktree hooks"
          : `Worktree hooks: ${workspaceName(workspace)}`,
      detail: workspace.worktree?.repo_name,
      keywords: [
        "hook config",
        "hooks config",
        "paseo",
        "setup teardown",
        workspaceName(workspace),
      ],
      run: () => setWorktreeHooksWorkspaceId(workspace.workspace_id),
    });
  }
  const tabActions: ActionDefinition[] = [];
  if (focusedWorkspace) {
    tabActions.push({
      key: "create-tab",
      icon: <PanelTop size={15} />,
      title: "Create tab",
      detail: workspaceName(focusedWorkspace),
      keywords: ["new tab", "add tab", "open tab"],
      disabledReason: endpointCreationReason(
        store.get(),
        "tab.create",
        focusedWorkspace.workspace_id,
      ),
      run: () => store.createTab(focusedWorkspace.workspace_id),
    });
    for (const workspace of otherWorkspaces) {
      tabActions.push({
        key: `create-tab-${workspace.workspace_id}`,
        icon: <PanelTop size={15} />,
        title: `Create tab: ${workspaceName(workspace)}`,
        detail: workspace.workspace_id,
        keywords: ["new tab", "add tab", "open tab", workspaceName(workspace)],
        disabledReason: endpointCreationReason(
          store.get(),
          "tab.create",
          workspace.workspace_id,
        ),
        run: () => store.createTab(workspace.workspace_id),
      });
    }
  }
  if (activeTab) {
    tabActions.push(
      {
        key: "rename-tab",
        icon: <PanelTop size={15} />,
        title: "Rename tab",
        detail: tabName(activeTab),
        keywords: ["edit tab", "tab name"],
        run: () => setTextAction({ type: "rename-tab", tab: activeTab }),
      },
      {
        key: "close-active-tab",
        icon: <X size={15} />,
        title: "Close active tab",
        detail: tabName(activeTab),
        keywords: ["delete tab", "remove tab"],
        danger: true,
        run: () => {
          if (store.guardTabClose(activeTab.tab_id))
            setPendingCloseTab(activeTab);
        },
      },
    );
  }
  const overlayTab = focusedWorkspace
    ? s.overlayTabs.find(
        (tab) => tab.workspace_id === focusedWorkspace.workspace_id,
      )
    : undefined;
  if (focusedWorkspace) {
    tabActions.push({
      key: "toggle-overlay-tab",
      icon: <PictureInPicture2 size={15} />,
      title: s.overlayOpen ? "Hide the overlay tab" : "Show the overlay tab",
      detail: overlayTab
        ? tabName(overlayTab)
        : "Opens a shell in the workspace root",
      shortcut: shortcutLabel("overlay.toggle"),
      keywords: ["float", "floating terminal", "popup", "overlay", "scratch"],
      run: () => void store.toggleOverlay(),
    });
  }
  if (activeTab) {
    tabActions.push({
      key: "show-tab-as-overlay",
      icon: <PictureInPicture2 size={15} />,
      title: "Show tab as overlay",
      detail: tabName(activeTab),
      keywords: ["float", "floating", "overlay", "popup"],
      run: () => void store.markOverlayTab(activeTab.tab_id),
    });
  }
  if (overlayTab) {
    tabActions.push(
      {
        key: "overlay-back-to-tabs",
        icon: <PanelTop size={15} />,
        title: "Back to tabs",
        detail: tabName(overlayTab),
        keywords: ["overlay", "float", "unfloat", "tab strip"],
        run: () => void store.unmarkOverlayTab(overlayTab.tab_id),
      },
      {
        key: "overlay-stop",
        icon: <X size={15} />,
        title: "Stop the overlay tab",
        detail: tabName(overlayTab),
        keywords: ["overlay", "float", "close", "kill", "shell"],
        danger: true,
        run: () => {
          if (store.guardTabClose(overlayTab.tab_id))
            setPendingCloseTab(overlayTab);
        },
      },
    );
  }
  for (const tab of focusedWorkspaceTabs) {
    tabActions.push({
      key: `focus-tab-${tab.tab_id}`,
      icon: <PanelTop size={15} />,
      title: `Focus tab: ${tabName(tab)}`,
      detail: tab.tab_id,
      keywords: ["switch tab", "open tab", "go tab", tabName(tab)],
      run: () => store.focusTab(tab.tab_id),
    });
  }
  for (const tab of focusedWorkspaceTabs.filter(
    (tab) => tab.tab_id !== activeTab?.tab_id,
  )) {
    tabActions.push({
      key: `close-tab-${tab.tab_id}`,
      icon: <X size={15} />,
      title: `Close tab: ${tabName(tab)}`,
      detail: tab.tab_id,
      keywords: ["delete tab", "remove tab", tabName(tab)],
      danger: true,
      run: () => {
        if (store.guardTabClose(tab.tab_id)) setPendingCloseTab(tab);
      },
    });
  }

  const forwardingOffered = canForwardPorts(
    s.connections.find((connection) => connection.id === s.activeConnectionId)
      ?.type,
  );
  const forwardActions: ActionDefinition[] = [];
  if (forwardingOffered) {
    forwardActions.push({
      key: "forward-port",
      icon: <Waypoints size={15} />,
      title: "Forward a port",
      detail: "Reach a port on this connection's host from here",
      keywords: ["ssh", "tunnel", "port", "forward", "localhost"],
      run: () => setTextAction({ type: "forward-port" }),
    });
  }
  for (const forward of s.forwards) {
    forwardActions.push({
      key: `close-forward-${forward.id}`,
      icon: <X size={15} />,
      title: `Stop forwarding port ${forward.remote_port}`,
      detail:
        forward.state === "failed"
          ? (forward.error ?? "failed")
          : `localhost:${forward.local_port}`,
      keywords: ["ssh", "tunnel", "port", "close", "stop"],
      run: () => void store.closeForward(forward.id),
    });
  }

  const paneActions: ActionDefinition[] = activePane
    ? [
        {
          key: "focus-pane-left",
          icon: <ArrowLeft size={15} />,
          title: "Focus pane left",
          detail: shortId(activePane.pane_id),
          keywords: ["switch pane left", "select pane left"],
          run: () => store.focusPaneDirection(activePane.pane_id, "left"),
        },
        {
          key: "focus-pane-right",
          icon: <ArrowRight size={15} />,
          title: "Focus pane right",
          detail: shortId(activePane.pane_id),
          keywords: ["switch pane right", "select pane right"],
          run: () => store.focusPaneDirection(activePane.pane_id, "right"),
        },
        {
          key: "focus-pane-up",
          icon: <ArrowUp size={15} />,
          title: "Focus pane up",
          detail: shortId(activePane.pane_id),
          keywords: ["switch pane up", "select pane up"],
          run: () => store.focusPaneDirection(activePane.pane_id, "up"),
        },
        {
          key: "focus-pane-down",
          icon: <ArrowDown size={15} />,
          title: "Focus pane down",
          detail: shortId(activePane.pane_id),
          keywords: ["switch pane down", "select pane down"],
          run: () => store.focusPaneDirection(activePane.pane_id, "down"),
        },
        {
          key: "split-pane-right",
          icon: <SplitSquareHorizontal size={15} />,
          title: "Split pane right",
          detail: shortId(activePane.pane_id),
          keywords: ["new pane right", "create pane right", "vertical split"],
          run: () => store.splitPane(activePane.pane_id, "right"),
        },
        {
          key: "split-pane-down",
          icon: <SplitSquareVertical size={15} />,
          title: "Split pane down",
          detail: shortId(activePane.pane_id),
          keywords: ["new pane down", "create pane down", "horizontal split"],
          run: () => store.splitPane(activePane.pane_id, "down"),
        },
        {
          key: "move-pane-left",
          icon: <MoveLeft size={15} />,
          title: "Move pane left",
          detail: shortId(activePane.pane_id),
          keywords: ["swap pane left", "rearrange pane"],
          run: () => store.movePane(activePane.pane_id, "left"),
        },
        {
          key: "move-pane-right",
          icon: <MoveRight size={15} />,
          title: "Move pane right",
          detail: shortId(activePane.pane_id),
          keywords: ["swap pane right", "rearrange pane"],
          run: () => store.movePane(activePane.pane_id, "right"),
        },
        {
          key: "move-pane-up",
          icon: <MoveUp size={15} />,
          title: "Move pane up",
          detail: shortId(activePane.pane_id),
          keywords: ["swap pane up", "rearrange pane"],
          run: () => store.movePane(activePane.pane_id, "up"),
        },
        {
          key: "move-pane-down",
          icon: <MoveDown size={15} />,
          title: "Move pane down",
          detail: shortId(activePane.pane_id),
          keywords: ["swap pane down", "rearrange pane"],
          run: () => store.movePane(activePane.pane_id, "down"),
        },
        {
          key: "toggle-pane-zoom",
          icon: <Maximize2 size={15} />,
          title: "Toggle pane zoom",
          detail: shortId(activePane.pane_id),
          keywords: [
            "maximize pane",
            "unmaximize pane",
            "zoom pane",
            "full pane",
          ],
          run: () => store.zoomPane(activePane.pane_id),
        },
        {
          key: "close-pane",
          icon: <X size={15} />,
          title: "Close pane",
          detail: shortId(activePane.pane_id),
          keywords: ["delete pane", "remove pane"],
          danger: true,
          run: () => {
            if (store.guardPaneClose(activePane.pane_id)) {
              setPendingClosePane(activePane);
            }
          },
        },
      ]
    : [];

  const agentActions: ActionDefinition[] = [];
  if (activeAgent?.agent === "claude") {
    agentActions.push({
      key: "show-agent-tasks",
      icon: <ListChecks size={15} />,
      title: "Show background tasks",
      detail: agentName(activeAgent),
      shortcut: shortcutLabel("pane.tasks"),
      keywords: [
        "tasks",
        "workflows",
        "subagents",
        "background commands",
        "monitors",
      ],
      run: () => requestAgentTasks(activeAgent.pane_id),
    });
  }
  if (activeAgent) {
    agentActions.push({
      key: "close-active-agent-pane",
      icon: <X size={15} />,
      title: "Close active agent pane",
      detail: agentName(activeAgent),
      keywords: ["close agent", "delete agent", "remove agent", "close pane"],
      danger: true,
      run: () => {
        if (store.guardPaneClose(activeAgent.pane_id)) {
          setPendingClosePane(activeAgent);
        }
      },
    });
  }
  for (const pane of agents) {
    agentActions.push({
      key: `focus-agent-${pane.pane_id}`,
      icon: <AgentIcon agent={pane.agent} compact />,
      title: `Focus agent: ${agentName(pane)}`,
      detail: [
        pane.agent_status,
        accountTag(
          sessionAccountOf(sessionAccounts, s.activeConnectionId, pane.pane_id),
        ),
      ]
        .filter(Boolean)
        .join(" · "),
      keywords: [
        "switch agent",
        "open agent",
        "select agent",
        pane.agent ?? "",
      ],
      run: () => store.focusPane(pane.pane_id),
    });
  }

  const helpActions: ActionDefinition[] = onShowShortcuts
    ? [
        {
          key: "show-shortcut-cheatsheet",
          icon: <Keyboard size={15} />,
          title: "Show shortcut cheat sheet",
          detail: "Read-only overview of keyboard shortcuts",
          shortcut: shortcutLabel("shortcuts.show"),
          keywords: ["keyboard", "shortcuts", "keybindings", "hotkeys", "help"],
          run: onShowShortcuts,
        },
      ]
    : [];

  const activityActions: ActionDefinition[] = [
    ...(voiceFronting()
      ? [
          {
            key: "companion-call",
            icon: <PhoneCall size={15} />,
            title: "Call the companion",
            detail: "Talk with the one agent in charge of your sessions",
            shortcut: shortcutLabel("companion.call"),
            keywords: ["voice", "call", "companion", "talk", "phone"],
            run: () => callCompanion(),
          },
          {
            key: "companion-ask",
            icon: <MessageCircleQuestionMark size={15} />,
            title: "Ask the companion",
            detail: "Type a question, no call: the answer is written",
            shortcut: shortcutLabel("companion.ask"),
            keywords: [
              "companion",
              "ask",
              "question",
              "type",
              "text",
              "write",
              "chat",
            ],
            run: () => askCompanion(),
          },
        ]
      : []),
    {
      key: "activity-timeline",
      icon: <ChartGantt size={15} />,
      title: ACTIVITY_ENTRY.title,
      detail: ACTIVITY_ENTRY.detail,
      shortcut: shortcutLabel("activity.open"),
      keywords: ACTIVITY_ENTRY.keywords,
      // One entry: a search for the hours opens it on its Hours tab.
      run: () => openActivityTimeline(activityViewForSearch(search)),
    },
    {
      key: "usage-view",
      icon: <Gauge size={15} />,
      title: USAGE_ENTRY.title,
      detail: USAGE_ENTRY.detail,
      shortcut: shortcutLabel("usage.open"),
      keywords: USAGE_ENTRY.keywords,
      run: () => openUsageView(),
    },
    {
      key: "archive-search",
      icon: <FileSearch size={15} />,
      title: ARCHIVE_SEARCH_ENTRY.title,
      detail: ARCHIVE_SEARCH_ENTRY.detail,
      keywords: ARCHIVE_SEARCH_ENTRY.keywords,
      run: () => openArchiveSearch(),
    },
    {
      key: "mr-reviews",
      icon: <GitPullRequest size={15} />,
      title: MR_REVIEWS_ENTRY.title,
      detail: MR_REVIEWS_ENTRY.detail,
      shortcut: shortcutLabel("reviews.inbox"),
      keywords: MR_REVIEWS_ENTRY.keywords,
      run: () => openMrReviews(),
    },
    {
      key: "work-board",
      icon: <ClipboardList size={15} />,
      title: WORK_ENTRY.title,
      detail: WORK_ENTRY.detail,
      shortcut: shortcutLabel("work.board"),
      keywords: WORK_ENTRY.keywords,
      run: () => openWork(),
    },
  ];

  // The inbox's requests, found by number or title once you type.
  const mrInbox = useMrInboxForSearch(search);
  const reviewActions: ActionDefinition[] = search.trim()
    ? (mrInbox?.entries ?? []).map((entry) => ({
        key: `mr-review-${entry.key}`,
        icon: <GitPullRequest size={15} />,
        title: `${forgeRefLabel(entry, true)} ${entry.title}`,
        detail: `Review · ${entry.project} · ${entry.author}`,
        keywords: [
          String(entry.number),
          `!${entry.number}`,
          `#${entry.number}`,
          entry.project,
          entry.author,
          "review",
        ],
        run: () => openMrReviewByKey(entry.key),
      }))
    : [];

  // The active pane's session: Run with: another agent profile.
  const profileActions: ActionDefinition[] = [];
  if (activePane && profileEntry.data?.session_id) {
    const data = profileEntry.data;
    const current = data.profile ?? data.default;
    const launch = data.launch ?? current;
    for (const each of data.profiles) {
      const isLaunch = isLaunchOffered(each);
      // A launch profile changes how the session starts, an account whose
      // sign-in it runs on: each keeps the other.
      if (isLaunch ? each.name === launch : each.name === data.account)
        continue;
      if (!isLaunch && data.launch === undefined && each.name === current)
        continue;
      profileActions.push({
        key: `run-with-${each.name}`,
        icon: <Gauge size={15} />,
        title: isLaunch ? `Launch with: ${each.name}` : `Run on: ${each.name}`,
        detail: `${each.label !== each.name ? `${each.label}; ` : ""}now ${
          isLaunch ? launch : (data.account ?? current)
        }`,
        keywords: [
          "profile",
          "model",
          "backend",
          "switch",
          "limit",
          each.label,
        ],
        disabledReason: profileEntry.switching ? "A switch is running" : null,
        run: () => {
          void switchSessionProfile(
            profileClient,
            activePane.pane_id,
            isLaunch && data.launch !== undefined
              ? { launch: each.name }
              : each.name,
          ).then((result) => {
            if (!result.ok && result.reason)
              store.notify({
                kind: "error",
                message: "Profile switch refused",
                detail: result.reason,
              });
          });
        },
      });
    }
  }

  const actionGroups: ActionGroupDefinition[] = [
    { heading: "Current", actions: currentActions },
    { heading: "Profiles", actions: profileActions },
    { heading: "Files", actions: fileActions },
    { heading: "Workspaces", actions: workspaceActions },
    { heading: "Worktrees", actions: worktreeActions },
    { heading: "Tabs", actions: tabActions },
    { heading: "Panes", actions: paneActions },
    { heading: "Ports", actions: forwardActions },
    { heading: "Agents", actions: agentActions },
    { heading: "Activity", actions: activityActions },
    { heading: "Reviews", actions: reviewActions },
    { heading: "Help", actions: helpActions },
  ].filter((group) => group.actions.length > 0);

  const setCommandOpen = (next: boolean) => {
    setOpen(next);
    if (!next) setSearch("");
  };

  return (
    <>
      <Popover open={open} onOpenChange={setCommandOpen}>
        <PopoverTrigger asChild>
          <button
            type="button"
            className="topbar-button command-trigger"
            aria-label="Search actions or files"
            title={shortcutTitle("Open command menu", "command.menu")}
          >
            <Search size={16} aria-hidden="true" />
            <span>Search actions or files</span>
            {menuShortcut ? (
              <kbd aria-hidden="true">
                {formatShortcut(menuShortcut, platform)}
              </kbd>
            ) : null}
          </button>
        </PopoverTrigger>
        <PopoverContent
          className="command-popover"
          aria-label="Command menu"
          align="center"
          collisionPadding={8}
          onCloseAutoFocus={(event) => {
            if (document.querySelector(".modal-backdrop:not([hidden])"))
              event.preventDefault();
          }}
        >
          <Search
            className="command-search-icon"
            size={18}
            aria-hidden="true"
          />
          <ActionList
            groups={actionGroups}
            search={search}
            onSearch={setSearch}
            onRun={(action) => action.run && run(action.run)}
            placeholder="Search actions or enter file path..."
            numbered
          />
          <div className="command-help" aria-hidden="true">
            <span>
              <kbd>Up</kbd> <kbd>Down</kbd> Navigate
            </span>
            <span>
              <kbd>Enter</kbd> Select
            </span>
            <span>
              <kbd>Esc</kbd> Close
            </span>
          </div>
        </PopoverContent>
      </Popover>

      <WorktreeOpenDialog
        open={!!openWorktreeWorkspaceId}
        workspaceId={openWorktreeWorkspaceId}
        onClose={() => setOpenWorktreeWorkspaceId(null)}
      />
      <WorktreeHooksDialog
        open={!!worktreeHooksWorkspaceId}
        workspaceId={worktreeHooksWorkspaceId ?? undefined}
        onClose={() => setWorktreeHooksWorkspaceId(null)}
      />
      <WorktreeLocationDialog
        open={!!locationWorkspaceId}
        workspaceId={locationWorkspaceId}
        onClose={() => setLocationWorkspaceId(null)}
      />
      <WorktreeLifecycleDialog
        open={!!lifecycleWorkspaceId}
        workspaceId={lifecycleWorkspaceId}
        onClose={() => setLifecycleWorkspaceId(null)}
      />
      <ConfirmDialog
        open={!!pendingCloseWorkspace}
        title="Close Workspace"
        message={
          pendingCloseWorkspace
            ? `Close workspace "${workspaceName(pendingCloseWorkspace)}"?${composerDraftWarningFor(
                s.panes
                  .filter(
                    (pane) =>
                      pane.workspace_id === pendingCloseWorkspace.workspace_id,
                  )
                  .map((pane) => pane.pane_id),
              )}`
            : "Close this workspace?"
        }
        confirmLabel="Close"
        danger
        onClose={() => setPendingCloseWorkspace(null)}
        onConfirm={() => {
          if (pendingCloseWorkspace) {
            store.closeWorkspace(pendingCloseWorkspace.workspace_id);
          }
        }}
      />
      <ConfirmDialog
        open={!!pendingCloseTab}
        title="Close Tab"
        message={
          pendingCloseTab
            ? `Close "${tabName(pendingCloseTab)}"?${composerDraftWarningFor(
                s.panes
                  .filter((pane) => pane.tab_id === pendingCloseTab.tab_id)
                  .map((pane) => pane.pane_id),
              )}`
            : "Close this tab?"
        }
        confirmLabel="Close"
        danger
        onClose={() => setPendingCloseTab(null)}
        onConfirm={() => {
          if (pendingCloseTab) {
            store.closeTab(pendingCloseTab.tab_id);
          }
        }}
      />
      <ConfirmDialog
        open={!!pendingClosePane}
        title="Close Pane"
        message={
          pendingClosePane
            ? `Close pane "${shortId(pendingClosePane.pane_id)}"?${composerDraftWarningFor(
                [pendingClosePane.pane_id],
              )}`
            : "Close this pane?"
        }
        confirmLabel="Close"
        danger
        onClose={() => setPendingClosePane(null)}
        onConfirm={() => {
          if (pendingClosePane) {
            store.closePane(pendingClosePane.pane_id);
          }
        }}
      />
      <ConfirmDialog
        open={!!pendingRemoveWorktree}
        title="Remove Worktree"
        message={
          pendingRemoveWorktree
            ? `Remove worktree "${workspaceName(pendingRemoveWorktree)}"?`
            : "Remove this worktree?"
        }
        confirmLabel="Remove"
        danger
        onClose={() => setPendingRemoveWorktree(null)}
        onConfirm={() => {
          if (pendingRemoveWorktree) {
            store.removeWorktree(pendingRemoveWorktree.workspace_id, false);
          }
        }}
      />
      {textDialogProps ? (
        <TextInputDialog
          open={!!textAction}
          {...textDialogProps}
          onClose={() => setTextAction(null)}
          onSubmit={submitTextAction}
        />
      ) : null}
    </>
  );
}

import { shortcutLabel } from "../shortcutPreferences";
import { roamgateLocalStorage } from "../browserStorage";
import {
  type DragEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  Suspense,
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import {
  ChevronDown,
  ChevronRight,
  Ellipsis,
  Eye,
  EyeOff,
  File,
  Folder,
  FolderOpen,
  FolderPlus,
  RefreshCw,
  Search,
  Upload,
} from "lucide-react";
import { FilesystemBrowser } from "./FilesystemBrowser";
import { createFileSearchMatcher } from "../fileSearch";
import { connectionHttpPath } from "../connectionHttp";
import { connectionStorageKey } from "../connectionStorage";
import { downloadFileFromUrl, fileDownloadNotice } from "../downloadFile";
import {
  lastStepCompletionKey,
  subscribeLastStepCompletion,
} from "../lastStepCompletionStore";
import {
  refreshGitDiffSummary,
  useGitDiffSummaryState,
} from "../gitDiffSummaryStore";
import {
  fileExplorerRefreshKey,
  readFileExplorerRefresh,
  subscribeFileExplorerRefresh,
} from "../fileExplorerRefresh";
import { store, useStoreSelector } from "../store";
import { copyTextFromUserGesture } from "../terminalClipboard";
import { useLiveConnectionClient } from "../useReloadOnReconnect";
import { useInspectorCommands } from "../useInspectorCommands";
import {
  setWorkspaceFileDragData,
  setWorkspacePathDragData,
} from "../workspacePathDrag";
import { checkoutKeyForWorkspace } from "../workspaceResource";
import {
  revealInFileManager,
  revealMenuLabel,
  useCanRevealInFileManager,
} from "../fileManager";
import type {
  FileExplorerEntry,
  FileExplorerList,
  FilePreview,
  FileSearchResponse,
  GitDiffEntry,
} from "../types";
import { CloseButton } from "./CloseButton";
import { ConfirmDialog, TextInputDialog } from "./ModalDialogs";
import { selectFilePaths } from "./fileExplorerSelection";
import { ThemedSelect } from "./ThemedSelect";
import {
  focusTreeItem,
  keyboardContextMenuPoint,
  treeKeyboardAction,
} from "./treeKeyboard";
import {
  FilePreviewContent,
  type ActiveFilePreviewSelection,
  type FilePreviewSelectionMeta,
} from "./FilePreviewContent";

import {
  workspaceName,
  displaySize,
  absolutePath,
  initialWorkspacePath,
  type FileExplorerCache,
  FILE_SHOW_HIDDEN_PREFIX,
  explorerRuntimeContextKey,
  explorerCacheKey,
  advanceExplorerCacheRevision,
  readExplorerCache,
  writeExplorerCache,
  filePreviewCacheKey,
  readCachedPreview,
  invalidateFilePreviewCache,
  parentDirectoryPaths,
  parentDirectoryPath,
  directoryPaths,
  isWorkspaceRelativePath,
  treeRelativePath,
  buildGitStatusMaps,
  mapGitPathToExplorerPath,
  requestFilePreview,
  uploadExplorerFile,
  deleteExplorerEntry,
} from "./fileExplorerResources";
import type { ReviewFileMark } from "../useReviewFileMarks";

/** The review's files (repository paths) and its root, for the tree. */
export type ExplorerReviewMarks = {
  root: string | undefined;
  marks: ReadonlyMap<string, ReviewFileMark>;
};
import "./FileExplorerDialog.css";

const LONG_PRESS_MS = 550;
const LONG_PRESS_MOVE_PX = 10;

const FILE_TREE_INDENT = 10;
const FILE_TREE_BASE_INDENT = 6;
const FILE_MOVE_DRAG_TYPE = "application/x-roamgate-files";

export function FileExplorerDialog({
  open,
  workspaceId,
  onClose,
}: {
  open: boolean;
  workspaceId?: string;
  onClose: () => void;
}) {
  if (!open) return null;

  return (
    <div className="modal-backdrop" onMouseDown={onClose}>
      <div
        className="modal file-explorer-modal"
        role="dialog"
        aria-modal="true"
        aria-label="File Explorer"
        onMouseDown={(e) => e.stopPropagation()}
      >
        <FileExplorerContent
          open={open}
          workspaceId={workspaceId}
          onClose={onClose}
          showCloseButton
        />
      </div>
    </div>
  );
}

export function FileExplorerPanel({
  open,
  workspaceId,
  resourceKey,
  initialDirectory,
  activePath,
  previewRequestRef,
  keyboardActive = false,
  onClose,
  onPreviewChange,
  onPinFileTab,
  onActiveDiffEntriesChange,
  reviewMarks,
  onOpenBeside,
}: {
  open: boolean;
  workspaceId?: string;
  resourceKey?: string;
  initialDirectory?: string;
  activePath?: string;
  previewRequestRef?: React.MutableRefObject<number>;
  keyboardActive?: boolean;
  /**
   * Opens a file on the Files view's other side (its split): the entry
   * menu's Open beside and a middle click.
   */
  onOpenBeside?: (entry: FileExplorerEntry) => void;
  onClose: () => void;
  onPreviewChange?: (
    selection: ActiveFilePreviewSelection,
    meta?: FilePreviewSelectionMeta,
  ) => void;
  onPinFileTab?: (path: string) => void;
  onActiveDiffEntriesChange?: (entries: GitDiffEntry[]) => void;
  /** The review's files and ticks (reviews in Changes). */
  reviewMarks?: ExplorerReviewMarks;
}) {
  if (!open) return null;

  return (
    <aside className="file-explorer-side" aria-label="File Explorer">
      <FileExplorerContent
        open={open}
        workspaceId={workspaceId}
        resourceKey={resourceKey}
        initialDirectory={initialDirectory}
        onClose={onClose}
        showCloseButton={false}
        previewPlacement="external"
        activePath={activePath}
        previewRequestRef={previewRequestRef}
        keyboardActive={keyboardActive}
        onPreviewChange={onPreviewChange}
        onPinFileTab={onPinFileTab}
        onActiveDiffEntriesChange={onActiveDiffEntriesChange}
        reviewMarks={reviewMarks}
        onOpenBeside={onOpenBeside}
      />
    </aside>
  );
}

type FileExplorerEntryMenuState = {
  x: number;
  y: number;
  entry: FileExplorerEntry | null;
};

// Maximum number of directory actions, used to position the actions popup.
const ENTRY_MENU_ITEM_COUNT = 6;
const ENTRY_MENU_WIDTH = 220;
const ENTRY_MENU_HEIGHT = ENTRY_MENU_ITEM_COUNT * 34 + 8;

function FileExplorerEntryMenu({
  state,
  onClose,
  onDownload,
  onCopy,
  onReveal,
  onDelete,
  onCreateDirectory,
  onRefresh,
  onOpenBeside,
}: {
  state: FileExplorerEntryMenuState | null;
  onClose: () => void;
  onOpenBeside?: (entry: FileExplorerEntry) => void;
  onDownload: (entry: FileExplorerEntry) => void;
  onCopy: (entry: FileExplorerEntry) => void;
  onReveal?: (entry: FileExplorerEntry) => void;
  onDelete?: (entry: FileExplorerEntry) => void;
  onCreateDirectory?: (directory: string) => void;
  onRefresh: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    if (!state) return;
    const previousFocus = document.activeElement as HTMLElement | null;
    const close = () => onCloseRef.current();
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" || e.key === "Tab") {
        e.preventDefault();
        close();
        return;
      }
      if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
      const buttons = Array.from(
        ref.current?.querySelectorAll<HTMLButtonElement>("[role='menuitem']") ??
          [],
      );
      const currentIndex = buttons.indexOf(
        document.activeElement as HTMLButtonElement,
      );
      if (!buttons.length || currentIndex < 0) return;
      e.preventDefault();
      const nextIndex =
        e.key === "Home"
          ? 0
          : e.key === "End"
            ? buttons.length - 1
            : e.key === "ArrowDown"
              ? (currentIndex + 1) % buttons.length
              : (currentIndex - 1 + buttons.length) % buttons.length;
      buttons[nextIndex]?.focus();
    };
    const t = setTimeout(() => {
      window.addEventListener("mousedown", onDown);
      window.addEventListener("keydown", onKey);
      window.addEventListener("scroll", close, true);
      ref.current?.querySelector<HTMLButtonElement>("button")?.focus();
    }, 0);
    return () => {
      clearTimeout(t);
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("scroll", close, true);
      if (previousFocus?.isConnected)
        previousFocus.focus({ preventScroll: true });
    };
  }, [state]);

  if (!state) return null;

  const { entry } = state;
  const isDirectory = entry?.type === "directory";
  const items: { label: string; action: () => void; danger?: boolean }[] = entry
    ? [
        ...(!isDirectory && onOpenBeside
          ? [{ label: "Open beside", action: () => onOpenBeside(entry) }]
          : []),
        ...(isDirectory && onCreateDirectory
          ? [
              {
                label: "New folder",
                action: () => onCreateDirectory(entry.path),
              },
            ]
          : []),
        {
          label: isDirectory ? "Download directory" : "Download file",
          action: () => onDownload(entry),
        },
        {
          label: "Copy absolute path",
          action: () => onCopy(entry),
        },
        ...(onReveal
          ? [
              {
                label: revealMenuLabel(isDirectory),
                action: () => onReveal(entry),
              },
            ]
          : []),
        ...(onDelete
          ? [
              {
                label: isDirectory ? "Delete directory" : "Delete file",
                danger: true,
                action: () => onDelete(entry),
              },
            ]
          : []),
      ]
    : [
        ...(onCreateDirectory
          ? [{ label: "New folder", action: () => onCreateDirectory("") }]
          : []),
        { label: "Refresh files", action: onRefresh },
      ];
  const menuMargin = 8;
  const menuWidth = ENTRY_MENU_WIDTH;
  const style: React.CSSProperties = {
    position: "fixed",
    width: `min(${ENTRY_MENU_WIDTH}px, calc(100vw - 2 * ${menuMargin}px))`,
    left: Math.max(
      menuMargin,
      Math.min(state.x, window.innerWidth - menuWidth - menuMargin),
    ),
    top: Math.max(
      menuMargin,
      Math.min(
        state.y,
        window.innerHeight - (items.length * 34 + 8) - menuMargin,
      ),
    ),
    zIndex: 1000,
  };

  return (
    <div ref={ref} className="context-menu" style={style} role="menu">
      {items.map((item) => (
        <button
          key={item.label}
          className={`context-menu-item ${item.danger ? "is-danger" : ""}`}
          role="menuitem"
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

function FileExplorerContent({
  open,
  workspaceId,
  resourceKey,
  initialDirectory,
  onClose,
  showCloseButton,
  previewPlacement = "inline",
  previewRequestRef,
  activePath: givenActivePath,
  keyboardActive = false,
  onPreviewChange,
  onPinFileTab,
  onActiveDiffEntriesChange,
  reviewMarks,
  onOpenBeside,
}: {
  open: boolean;
  workspaceId?: string;
  resourceKey?: string;
  initialDirectory?: string;
  onClose: () => void;
  onOpenBeside?: (entry: FileExplorerEntry) => void;
  showCloseButton: boolean;
  previewPlacement?: "inline" | "external";
  previewRequestRef?: React.MutableRefObject<number>;
  activePath?: string;
  keyboardActive?: boolean;
  onPreviewChange?: (
    selection: ActiveFilePreviewSelection,
    meta?: FilePreviewSelectionMeta,
  ) => void;
  onPinFileTab?: (path: string) => void;
  onActiveDiffEntriesChange?: (entries: GitDiffEntry[]) => void;
  reviewMarks?: ExplorerReviewMarks;
}) {
  const workspaces = useStoreSelector((state) => state.workspaces);
  const connectionClient = useLiveConnectionClient();
  const canReveal = useCanRevealInFileManager();
  const focusedWorkspace = workspaces.find((w) => w.focused);
  const workspace = workspaceId
    ? workspaces.find((w) => w.workspace_id === workspaceId)
    : focusedWorkspace;
  const cacheWorkspaceId = workspace?.workspace_id;
  const cacheResourceKey = resourceKey ?? cacheWorkspaceId;
  const showHiddenStorageKey = connectionStorageKey(
    connectionClient.connectionId,
    `${FILE_SHOW_HIDDEN_PREFIX}${cacheResourceKey ?? "focused"}`,
  );
  const [showHidden, setShowHidden] = useState(
    () => roamgateLocalStorage.getItem(showHiddenStorageKey) === "true",
  );
  const [cache, setCache] = useState<FileExplorerCache>(() =>
    readExplorerCache(
      connectionClient,
      cacheWorkspaceId,
      showHidden,
      cacheResourceKey,
    ),
  );
  // The tree names files relative to the root it lists. A file kept by its
  // absolute path (in a workspace without a checkout, or outside the
  // checkout) is found in the tree when it is under that root.
  const activePath = treeRelativePath(givenActivePath, cache.rootInfo?.root);
  const [loadingPaths, setLoadingPaths] = useState<Set<string>>(
    () => new Set(),
  );
  const directoryRequests = useRef(new Map<string, symbol>());
  const [uploadingPaths, setUploadingPaths] = useState<Set<string>>(
    () => new Set(),
  );
  const [deletingPaths, setDeletingPaths] = useState<Set<string>>(
    () => new Set(),
  );
  const [dropTargetPath, setDropTargetPath] = useState<string | null>(null);
  const [entryMenu, setEntryMenu] = useState<FileExplorerEntryMenuState | null>(
    null,
  );
  const [pendingDeleteEntry, setPendingDeleteEntry] =
    useState<FileExplorerEntry | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const [newFolderDirectory, setNewFolderDirectory] = useState<string | null>(
    null,
  );
  const creatingDirectoryRef = useRef(false);
  const [creatingDirectory, setCreatingDirectory] = useState(false);
  const [selectedPaths, setSelectedPaths] = useState<Set<string>>(
    () => new Set(),
  );
  const selectionAnchor = useRef<string | null>(null);
  const draggedEntries = useRef<{
    context: string;
    entries: FileExplorerEntry[];
  } | null>(null);
  const movingRef = useRef(false);
  const [moving, setMoving] = useState(false);
  const [previewEntry, setPreviewEntry] = useState<FileExplorerEntry | null>(
    null,
  );
  const previewEntryRef = useRef(previewEntry);
  previewEntryRef.current = previewEntry;
  const [preview, setPreview] = useState<FilePreview | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [previewFragment, setPreviewFragment] = useState<string>();
  const [previewLine, setPreviewLine] = useState<number>();
  const [previewSnippet, setPreviewSnippet] = useState<string>();
  const [searchMode, setSearchMode] = useState<"files" | "content" | "loaded">(
    "files",
  );
  const [searchRevision, setSearchRevision] = useState(0);
  const [projectSearch, setProjectSearch] = useState<{
    key: string;
    loading: boolean;
    error: string | null;
    response: FileSearchResponse | null;
  }>({ key: "", loading: false, error: null, response: null });
  const [focusedTreePath, setFocusedTreePath] = useState<string | null>(
    activePath ?? null,
  );
  const [treeHasFocus, setTreeHasFocus] = useState(false);
  const longPressTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const longPressStart = useRef<{ x: number; y: number } | null>(null);
  const longPressTriggered = useRef(false);
  const entryPointerType = useRef("");
  const previewRequestKeyRef = useRef<string | null>(null);
  const previewRequestSequenceRef = useRef(0);
  const navigationRequestRef = previewRequestRef ?? previewRequestSequenceRef;
  const previousCacheResourceKeyRef = useRef<string | undefined>(undefined);
  const fileTreeRef = useRef<HTMLDivElement | null>(null);
  const treeAutoFocusAppliedRef = useRef(false);
  const runtimeContext = explorerRuntimeContextKey(
    connectionClient,
    cacheWorkspaceId,
    cacheResourceKey,
  );
  const [filesystemContext, setFilesystemContext] = useState<string | null>(
    null,
  );
  const filesystem = filesystemContext === runtimeContext;
  useEffect(() => {
    setFilesystemContext(null);
    draggedEntries.current = null;
    movingRef.current = false;
    setMoving(false);
    creatingDirectoryRef.current = false;
    setCreatingDirectory(false);
  }, [runtimeContext]);
  const runtimeContextRef = useRef(runtimeContext);
  runtimeContextRef.current = runtimeContext;
  const { search, rootInfo, children, expanded, error } = cache;
  const gitSummaryState = useGitDiffSummaryState(
    connectionClient,
    cacheWorkspaceId,
    "working",
    cacheResourceKey,
  );
  const gitStatusMaps = useMemo(
    () => buildGitStatusMaps(gitSummaryState.summary, rootInfo?.root),
    [gitSummaryState.summary, rootInfo?.root],
  );
  /** The review's files by their path in the tree. */
  const reviewMarkByPath = useMemo(() => {
    const byPath = new Map<string, ReviewFileMark>();
    if (!reviewMarks?.root || !rootInfo?.root) return byPath;
    for (const [path, mark] of reviewMarks.marks) {
      const shown = mapGitPathToExplorerPath(
        reviewMarks.root,
        rootInfo.root,
        path,
      );
      if (shown) byPath.set(shown, mark);
    }
    return byPath;
  }, [reviewMarks, rootInfo?.root]);
  const activeDiffEntries = useMemo(
    () =>
      activePath
        ? (gitStatusMaps.fileStatuses.get(activePath)?.entries ?? [])
        : [],
    [activePath, gitStatusMaps],
  );
  const emitPreviewChange = (
    selection: ActiveFilePreviewSelection,
    meta?: FilePreviewSelectionMeta,
  ) => {
    onPreviewChange?.(selection, meta);
  };
  const runtimeContextIsCurrent = (context: string) =>
    connectionClient.isCurrent() && runtimeContextRef.current === context;

  useEffect(() => {
    roamgateLocalStorage.setItem(showHiddenStorageKey, String(showHidden));
  }, [showHidden, showHiddenStorageKey]);

  useEffect(() => {
    onActiveDiffEntriesChange?.(activeDiffEntries);
  }, [activeDiffEntries, onActiveDiffEntriesChange]);

  const updateCache = (patch: Partial<FileExplorerCache>) => {
    setCache((current) => {
      const next = {
        ...current,
        ...patch,
        children: patch.children
          ? { ...patch.children }
          : { ...current.children },
        expanded: patch.expanded
          ? new Set(patch.expanded)
          : new Set(current.expanded),
      };
      writeExplorerCache(
        connectionClient,
        cacheWorkspaceId,
        showHidden,
        next,
        cacheResourceKey,
      );
      return next;
    });
  };

  const clearLongPressTimer = () => {
    if (!longPressTimer.current) return;
    clearTimeout(longPressTimer.current);
    longPressTimer.current = null;
  };

  const loadDirectory = async (
    path: string,
    force = false,
    signal?: AbortSignal,
  ) => {
    if (!workspace?.workspace_id || !connectionClient.isCurrent()) return;
    const requestContext = runtimeContext;
    if (!force && children[path]) return;
    const request = Symbol();
    directoryRequests.current.set(path, request);
    const requestIsCurrent = () =>
      !signal?.aborted &&
      directoryRequests.current.get(path) === request &&
      runtimeContextIsCurrent(requestContext);
    setLoadingPaths((current) => new Set(current).add(path));
    updateCache({ error: null });
    try {
      const list = (await connectionClient.call("file.list", {
        workspace_id: workspace.workspace_id,
        path,
        show_hidden: showHidden,
      })) as FileExplorerList;
      if (!requestIsCurrent()) return;
      setCache((current) => {
        const next = {
          ...current,
          rootInfo: list,
          children: { ...current.children, [path]: list.entries },
          expanded: new Set(current.expanded),
          error: null,
        };
        writeExplorerCache(
          connectionClient,
          cacheWorkspaceId,
          showHidden,
          next,
          cacheResourceKey,
        );
        return next;
      });
    } catch (e) {
      if (requestIsCurrent()) {
        updateCache({ error: (e as Error).message });
      }
    } finally {
      if (requestIsCurrent()) {
        setLoadingPaths((current) => {
          const next = new Set(current);
          next.delete(path);
          return next;
        });
      }
      if (directoryRequests.current.get(path) === request) {
        directoryRequests.current.delete(path);
      }
    }
  };

  const loadGitStatus = async (afterCurrent = false) => {
    if (!connectionClient.isCurrent() || !workspace?.workspace_id) return;
    try {
      await refreshGitDiffSummary(
        connectionClient,
        workspace.workspace_id,
        "working",
        cacheResourceKey,
        { afterCurrent },
      );
    } catch {
      // Git status is supplementary; keep the file explorer usable on failure.
    }
  };

  const explorerRefreshKey = fileExplorerRefreshKey(
    connectionClient,
    cacheWorkspaceId ?? "",
  );
  const explorerRefreshVersion = useSyncExternalStore(
    (listener) => subscribeFileExplorerRefresh(explorerRefreshKey, listener),
    () => readFileExplorerRefresh(explorerRefreshKey),
    () => readFileExplorerRefresh(explorerRefreshKey),
  );
  const explorerRefreshRef = useRef({
    key: explorerRefreshKey,
    version: explorerRefreshVersion,
  });

  useEffect(() => {
    const previous = explorerRefreshRef.current;
    explorerRefreshRef.current = {
      key: explorerRefreshKey,
      version: explorerRefreshVersion,
    };
    if (
      !open ||
      (previous.key === explorerRefreshKey &&
        previous.version === explorerRefreshVersion)
    ) {
      return;
    }
    // A Git mutation landed elsewhere (e.g. the Changes panel): re-list the
    // visible directories so deleted files and ignored markers stay fresh.
    const pathsToRefresh = Array.from(expanded);
    if (!pathsToRefresh.includes("")) pathsToRefresh.unshift("");
    for (const path of pathsToRefresh) {
      void loadDirectory(path, true);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [explorerRefreshKey, explorerRefreshVersion]);

  const handleExplorerKeyDown = useEffectEvent((event: KeyboardEvent) => {
    if (
      event.key === "Escape" &&
      newFolderDirectory === null &&
      pendingDeleteEntry === null &&
      entryMenu === null &&
      !(
        event.target instanceof Element &&
        event.target.closest(".compact-modal, .context-menu")
      )
    )
      onClose();
  });

  useEffect(() => {
    if (!open) return;
    const resourceChanged =
      previousCacheResourceKeyRef.current !== cacheResourceKey;
    previousCacheResourceKeyRef.current = cacheResourceKey;
    advanceExplorerCacheRevision(
      explorerCacheKey(
        connectionClient,
        cacheWorkspaceId,
        showHidden,
        cacheResourceKey,
      ),
    );
    const cached = readExplorerCache(
      connectionClient,
      cacheWorkspaceId,
      showHidden,
      cacheResourceKey,
    );
    const initialPaths =
      initialDirectory && isWorkspaceRelativePath(initialDirectory)
        ? directoryPaths(initialDirectory)
        : [];
    const initialExpanded = new Set(cached.expanded);
    for (const path of initialPaths) initialExpanded.add(path);
    const initialCache = { ...cached, expanded: initialExpanded };
    writeExplorerCache(
      connectionClient,
      cacheWorkspaceId,
      showHidden,
      initialCache,
      cacheResourceKey,
    );
    setCache(initialCache);
    setLoadingPaths(new Set());
    setUploadingPaths(new Set());
    setDeletingPaths(new Set());
    setDropTargetPath(null);
    setEntryMenu(null);
    setPendingDeleteEntry(null);
    setNewFolderDirectory(null);
    setSelectedPaths(new Set(activePath ? [activePath] : []));
    selectionAnchor.current = null;
    draggedEntries.current = null;
    if (resourceChanged && !activePath) {
      setPreviewEntry(null);
      setPreview(null);
      setPreviewLoading(false);
      setPreviewError(null);
      emitPreviewChange({
        entry: null,
        preview: null,
        loading: false,
        error: null,
      });
    }
    previewRequestKeyRef.current = null;
    const pathsToRefresh = Array.from(initialCache.expanded);
    if (!pathsToRefresh.includes("")) pathsToRefresh.unshift("");
    for (const path of pathsToRefresh) {
      void loadDirectory(path, true);
    }
    void loadGitStatus();
    let removeKeyHandler = () => {};
    if (showCloseButton) {
      const onKey = (event: KeyboardEvent) => handleExplorerKeyDown(event);
      window.addEventListener("keydown", onKey);
      removeKeyHandler = () => window.removeEventListener("keydown", onKey);
    }
    return () => {
      clearLongPressTimer();
      removeKeyHandler();
    };
    // Reopen against a fresh workspace/show-hidden snapshot.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    cacheResourceKey,
    cacheWorkspaceId,
    connectionClient,
    initialDirectory,
    open,
    showHidden,
    showCloseButton,
  ]);

  useEffect(() => {
    if (activePath && !movingRef.current) {
      setSelectedPaths((current) =>
        current.size > 1 ? current : new Set([activePath]),
      );
    }
  }, [activePath]);

  useEffect(() => {
    if (
      !open ||
      !workspace?.workspace_id ||
      !activePath ||
      !isWorkspaceRelativePath(activePath)
    ) {
      return;
    }
    const controller = new AbortController();
    const workspaceId = workspace.workspace_id;
    const entryName = activePath.split("/").filter(Boolean).pop() ?? activePath;
    setPreviewEntry((current) =>
      current?.path === activePath
        ? current
        : {
            name: entryName,
            path: activePath,
            type: "file",
            size: 0,
            mtime_ms: 0,
            hidden: entryName.startsWith("."),
          },
    );

    const expandActivePath = async () => {
      const parentPaths = parentDirectoryPaths(activePath);
      let latest = readExplorerCache(
        connectionClient,
        workspaceId,
        showHidden,
        cacheResourceKey,
      );
      const nextExpanded = new Set(latest.expanded);
      for (const path of parentPaths) nextExpanded.add(path);
      writeExplorerCache(
        connectionClient,
        workspaceId,
        showHidden,
        { expanded: nextExpanded },
        cacheResourceKey,
      );
      if (!controller.signal.aborted) {
        setCache((current) => ({
          ...current,
          expanded: new Set(nextExpanded),
        }));
      }

      for (const path of parentPaths) {
        if (controller.signal.aborted || !connectionClient.isCurrent()) return;
        latest = readExplorerCache(
          connectionClient,
          workspaceId,
          showHidden,
          cacheResourceKey,
        );
        if (latest.children[path]) continue;
        await loadDirectory(path, true, controller.signal);
      }
    };

    void expandActivePath();
    return () => {
      controller.abort();
    };
    // Rehydrate only when the active path or explorer scope changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    activePath,
    cacheResourceKey,
    cacheWorkspaceId,
    connectionClient,
    open,
    showHidden,
    workspace?.workspace_id,
  ]);

  const query = search.trim();
  const loadedEntries = useMemo(
    () =>
      Array.from(
        new Map(
          Object.values(children)
            .flat()
            .map((entry) => [entry.path, entry]),
        ).values(),
      ),
    [children],
  );
  const loadedMatches = useMemo(
    () =>
      query && searchMode === "loaded"
        ? loadedEntries.filter(createFileSearchMatcher(query))
        : [],
    [loadedEntries, query, searchMode],
  );
  const searchKey = JSON.stringify([
    runtimeContext,
    initialWorkspacePath(workspace),
    query,
    searchMode,
    showHidden,
    searchRevision,
  ]);
  const searchState =
    projectSearch.key === searchKey
      ? projectSearch
      : { key: searchKey, loading: !!query, error: null, response: null };

  useEffect(() => {
    if (!query || searchMode === "loaded" || !workspace?.workspace_id) return;
    let cancelled = false;
    const timer = setTimeout(() => {
      setProjectSearch({
        key: searchKey,
        loading: true,
        error: null,
        response: null,
      });
      void connectionClient
        .call("file.search", {
          workspace_id: workspace.workspace_id,
          query,
          mode: searchMode,
          show_hidden: showHidden,
        })
        .then((response) => {
          if (!cancelled && connectionClient.isCurrent()) {
            setProjectSearch({
              key: searchKey,
              loading: false,
              error: null,
              response: response as FileSearchResponse,
            });
          }
        })
        .catch((error) => {
          if (!cancelled && connectionClient.isCurrent()) {
            setProjectSearch({
              key: searchKey,
              loading: false,
              error: (error as Error).message,
              response: null,
            });
          }
        });
    }, 180);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [
    connectionClient,
    query,
    searchKey,
    searchMode,
    showHidden,
    workspace?.workspace_id,
  ]);

  useEffect(() => {
    if (!activePath || !isWorkspaceRelativePath(activePath)) return;
    setFocusedTreePath(activePath);
  }, [activePath]);

  useEffect(() => {
    if (!activePath || !isWorkspaceRelativePath(activePath)) return;
    const tree = fileTreeRef.current;
    if (!tree) return;
    const row = Array.from(
      tree.querySelectorAll<HTMLElement>(".file-row[data-file-path]"),
    ).find((candidate) => candidate.dataset.filePath === activePath);
    row?.scrollIntoView({ block: "nearest" });
  }, [activePath, children, expanded, query]);

  useEffect(() => {
    const items = Array.from(
      fileTreeRef.current?.querySelectorAll<HTMLElement>(
        ".file-row[role='treeitem']",
      ) ?? [],
    );
    if (!items.length) {
      if (focusedTreePath !== null) setFocusedTreePath(null);
      return;
    }
    if (
      focusedTreePath &&
      items.some((item) => item.dataset.filePath === focusedTreePath)
    ) {
      return;
    }
    const next =
      items.find((item) => item.dataset.filePath === activePath) ?? items[0];
    setFocusedTreePath(next?.dataset.filePath ?? null);
  }, [activePath, children, expanded, focusedTreePath, query]);

  useEffect(() => {
    if (!keyboardActive) {
      treeAutoFocusAppliedRef.current = false;
      return;
    }
    if (treeAutoFocusAppliedRef.current) return;
    const tree = fileTreeRef.current;
    const items = Array.from(
      tree?.querySelectorAll<HTMLElement>(".file-row[role='treeitem']") ?? [],
    );
    if (!tree || !items.length) return;
    const focusedElement = document.activeElement as HTMLElement | null;
    const content = tree.closest(".file-explorer-content");
    if (
      focusedElement &&
      (content?.contains(focusedElement) ||
        focusedElement.closest("[role='tab']"))
    ) {
      treeAutoFocusAppliedRef.current = true;
      return;
    }
    const target =
      items.find((item) => item.dataset.filePath === focusedTreePath) ??
      items.find((item) => item.dataset.filePath === activePath) ??
      items[0];
    target?.focus({ preventScroll: true });
    target?.scrollIntoView({ block: "nearest" });
    treeAutoFocusAppliedRef.current = true;
  }, [activePath, children, focusedTreePath, keyboardActive]);

  const toggleDirectory = (path: string) => {
    const next = new Set(expanded);
    if (next.has(path)) {
      next.delete(path);
    } else {
      next.add(path);
      void loadDirectory(path);
    }
    updateCache({ expanded: next });
  };

  // A workspace without a checkout has its root follow its focused pane,
  // so a path relative to it names another file once another pane is
  // focused: its files are opened (and their tabs kept) by their absolute
  // path, from the root they were listed in.
  const openedEntry = (listed: FileExplorerEntry): FileExplorerEntry =>
    workspace &&
    rootInfo?.root &&
    checkoutKeyForWorkspace(workspace) === null &&
    isWorkspaceRelativePath(listed.path)
      ? { ...listed, path: absolutePath(rootInfo.root, listed) }
      : listed;
  /** A file's tab kept open by the path it is opened by. */
  const pinFile = (listed: FileExplorerEntry) =>
    onPinFileTab?.(openedEntry(listed).path);
  const loadPreview = async (
    listed: FileExplorerEntry,
    fragment?: string,
    refresh = false,
    line?: number,
    snippet?: string,
  ) => {
    if (!workspace?.workspace_id || listed.type === "directory") return;
    onActiveDiffEntriesChange?.(
      gitStatusMaps.fileStatuses.get(listed.path)?.entries ?? [],
    );
    const entry = openedEntry(listed);
    const workspaceId = workspace.workspace_id;
    const key = filePreviewCacheKey(connectionClient, workspaceId, entry.path);
    // Links, quick-open and tree selections must retire each other at start,
    // before either the cached preview or a deferred response can be published.
    const requestId = ++navigationRequestRef.current;
    const requestKey = `${key}:${requestId}`;
    previewRequestKeyRef.current = requestKey;
    const requestIsCurrent = () =>
      connectionClient.isCurrent() &&
      navigationRequestRef.current === requestId &&
      previewRequestKeyRef.current === requestKey;
    setPreviewEntry(entry);
    setPreviewFragment(fragment);
    setPreviewLine(line);
    setPreviewSnippet(snippet);
    setPreviewError(null);
    const cached = refresh ? null : readCachedPreview(key);
    if (cached) {
      setPreview(cached);
      setPreviewLoading(false);
      emitPreviewChange(
        {
          entry,
          fragment,
          line,
          snippet,
          preview: cached,
          loading: false,
          error: null,
        },
        { userInitiated: true },
      );
    } else {
      setPreview(null);
      setPreviewLoading(true);
      emitPreviewChange(
        {
          entry,
          fragment,
          line,
          snippet,
          preview: null,
          loading: true,
          error: null,
        },
        { userInitiated: true },
      );
    }
    try {
      const next = await requestFilePreview(workspaceId, entry.path, {
        refresh: refresh || Boolean(cached),
        client: connectionClient,
      });
      if (requestIsCurrent()) {
        setPreview(next);
        emitPreviewChange(
          {
            entry,
            fragment,
            line,
            snippet,
            preview: next,
            loading: false,
            error: null,
          },
          { userInitiated: true },
        );
      }
    } catch (e) {
      if (requestIsCurrent() && !cached) {
        const message = (e as Error).message;
        setPreviewError(message);
        emitPreviewChange(
          {
            entry,
            fragment,
            line,
            snippet,
            preview: null,
            loading: false,
            error: message,
          },
          { userInitiated: true },
        );
      }
    } finally {
      if (requestIsCurrent()) {
        setPreviewLoading(false);
      }
    }
  };

  const entryAbsolutePath = (entry: FileExplorerEntry) => {
    const root = rootInfo?.root || initialWorkspacePath(workspace);
    return root ? absolutePath(root, entry) : entry.path;
  };

  const copyEntryPath = async (entry: FileExplorerEntry) => {
    const value = entryAbsolutePath(entry);
    try {
      await copyTextFromUserGesture(value);
      if (!connectionClient.isCurrent()) return;
      store.notify({
        kind: "success",
        message: "Path copied",
        detail: value,
        autoDismissMs: 5000,
      });
    } catch (e) {
      if (!connectionClient.isCurrent()) return;
      store.notify({
        kind: "error",
        message: "Failed to copy path",
        detail: (e as Error).message,
      });
    }
  };

  const downloadEntry = (entry: FileExplorerEntry) => {
    if (!workspace?.workspace_id) return;
    if (!connectionClient.isCurrent()) return;
    const url = new URL(
      connectionHttpPath(
        connectionClient.connectionId,
        "/file/download",
        connectionClient.serverRuntimeGeneration,
      ),
      window.location.origin,
    );
    url.searchParams.set("workspace_id", workspace.workspace_id);
    url.searchParams.set("path", entry.path);
    if (!isWorkspaceRelativePath(entry.path))
      url.searchParams.set("scope", "filesystem");
    const filename =
      entry.type === "directory"
        ? `${entry.name || "download"}.tar.gz`
        : entry.name || "download";
    void downloadFileFromUrl({
      url: url.toString(),
      filename,
      ...(entry.type === "directory" ? {} : { size: entry.size }),
    }).then((result) => {
      const notice = fileDownloadNotice(result);
      if (!notice || !connectionClient.isCurrent()) return;
      store.notify({
        detail: entry.path,
        ...notice,
        ...(notice.kind === "info" ? { autoDismissMs: 5000 } : {}),
      });
    });
  };

  const markDeletePath = (path: string, deleting: boolean) => {
    setDeletingPaths((current) => {
      const next = new Set(current);
      if (deleting) next.add(path);
      else next.delete(path);
      return next;
    });
  };

  const removeEntryFromCache = (entry: FileExplorerEntry) => {
    setCache((current) => {
      const parent = parentDirectoryPath(entry.path);
      const nextChildren = { ...current.children };
      nextChildren[parent] = (nextChildren[parent] ?? []).filter(
        (candidate) => candidate.path !== entry.path,
      );
      if (entry.type === "directory") {
        for (const path of Object.keys(nextChildren)) {
          if (path === entry.path || path.startsWith(`${entry.path}/`)) {
            delete nextChildren[path];
          }
        }
      }
      const nextExpanded = new Set(current.expanded);
      for (const path of nextExpanded) {
        if (path === entry.path || path.startsWith(`${entry.path}/`)) {
          nextExpanded.delete(path);
        }
      }
      const next = {
        ...current,
        children: nextChildren,
        expanded: nextExpanded,
        error: null,
      };
      writeExplorerCache(
        connectionClient,
        cacheWorkspaceId,
        showHidden,
        next,
        cacheResourceKey,
      );
      return next;
    });
  };

  const clearDeletedPreview = (entry: FileExplorerEntry) => {
    if (!workspace?.workspace_id) return;
    const selectedPath = previewEntryRef.current?.path;
    const deletedSelection =
      selectedPath === entry.path ||
      (entry.type === "directory" &&
        selectedPath?.startsWith(`${entry.path}/`));
    invalidateFilePreviewCache(
      connectionClient,
      workspace.workspace_id,
      entry.path,
      entry.type === "directory",
    );
    if (deletedSelection) {
      navigationRequestRef.current += 1;
      setPreviewEntry(null);
      setPreview(null);
      setPreviewLoading(false);
      setPreviewError(null);
    }
    emitPreviewChange(
      { entry: null, preview: null, loading: false, error: null },
      { userInitiated: true, deletedEntry: entry },
    );
  };

  const deleteEntry = async (entry: FileExplorerEntry) => {
    if (!workspace?.workspace_id || !connectionClient.isCurrent()) return;
    const requestContext = runtimeContext;
    markDeletePath(entry.path, true);
    updateCache({ error: null });
    try {
      await deleteExplorerEntry(
        connectionClient,
        workspace.workspace_id,
        entry.path,
      );
      if (!runtimeContextIsCurrent(requestContext)) return;
      removeEntryFromCache(entry);
      setSelectedPaths(
        (current) =>
          new Set(
            [...current].filter(
              (path) =>
                path !== entry.path && !path.startsWith(`${entry.path}/`),
            ),
          ),
      );
      clearDeletedPreview(entry);
      await loadDirectory(parentDirectoryPath(entry.path), true);
      if (!runtimeContextIsCurrent(requestContext)) return;
      void loadGitStatus(true);
      store.notify({
        kind: "success",
        message:
          entry.type === "directory" ? "Directory deleted" : "File deleted",
        detail: entry.path,
        autoDismissMs: 5000,
      });
    } catch (e) {
      if (!runtimeContextIsCurrent(requestContext)) return;
      store.notify({
        kind: "error",
        message: "Delete failed",
        detail: (e as Error).message,
      });
    } finally {
      if (runtimeContextIsCurrent(requestContext)) {
        markDeletePath(entry.path, false);
      }
    }
  };

  const invalidateWrittenPreviews = (paths: string[]) => {
    if (!workspace?.workspace_id || !paths.length) return;
    for (const path of paths) {
      invalidateFilePreviewCache(
        connectionClient,
        workspace.workspace_id,
        path,
      );
    }
    if (previewEntry && paths.includes(previewEntry.path)) {
      void loadPreview(previewEntry);
    }
  };

  const isFileDrag = (event: DragEvent<HTMLElement>) =>
    Array.from(event.dataTransfer.types).includes("Files");

  const isMoveDrag = (event: DragEvent<HTMLElement>) =>
    !movingRef.current &&
    draggedEntries.current?.context === runtimeContext &&
    Array.from(event.dataTransfer.types).includes(FILE_MOVE_DRAG_TYPE);

  const createDirectory = async (name: string) => {
    if (
      !workspace?.workspace_id ||
      newFolderDirectory === null ||
      creatingDirectoryRef.current
    )
      return;
    const directory = newFolderDirectory;
    const requestContext = runtimeContext;
    creatingDirectoryRef.current = true;
    setCreatingDirectory(true);
    try {
      await connectionClient.call("file.mkdir", {
        workspace_id: workspace.workspace_id,
        directory,
        name,
      });
      if (!runtimeContextIsCurrent(requestContext)) return;
      setNewFolderDirectory(null);
      if (directory)
        updateCache({ expanded: new Set(expanded).add(directory) });
      await loadDirectory(directory, true);
      if (!runtimeContextIsCurrent(requestContext)) return;
      setSearchRevision((value) => value + 1);
      store.notify({
        kind: "success",
        message: "Folder created",
        detail: name,
        autoDismissMs: 5000,
      });
    } catch (error) {
      if (runtimeContextIsCurrent(requestContext))
        store.notify({
          kind: "error",
          message: "Create folder failed",
          detail: (error as Error).message,
        });
    } finally {
      if (runtimeContextIsCurrent(requestContext)) {
        creatingDirectoryRef.current = false;
        setCreatingDirectory(false);
      }
    }
  };

  const moveDroppedFiles = async (directory: string) => {
    const drag = draggedEntries.current;
    draggedEntries.current = null;
    setDropTargetPath(null);
    if (
      !workspace?.workspace_id ||
      movingRef.current ||
      drag?.context !== runtimeContext ||
      !connectionClient.isCurrent()
    )
      return;
    const entries = drag.entries.filter(
      (entry) => parentDirectoryPath(entry.path) !== directory,
    );
    if (!entries.length) return;
    const requestContext = runtimeContext;
    movingRef.current = true;
    setMoving(true);
    try {
      const results: PromiseSettledResult<unknown>[] = [];
      for (const entry of entries) {
        if (!runtimeContextIsCurrent(requestContext)) return;
        try {
          const value = await connectionClient.call("file.move", {
            workspace_id: workspace.workspace_id,
            path: entry.path,
            directory,
          });
          results.push({ status: "fulfilled", value });
        } catch (reason) {
          results.push({ status: "rejected", reason });
        }
      }
      if (!runtimeContextIsCurrent(requestContext)) return;
      const moved = entries.filter(
        (_, index) => results[index]?.status === "fulfilled",
      );
      for (const entry of moved) {
        removeEntryFromCache(entry);
        clearDeletedPreview(entry);
      }
      invalidateWrittenPreviews(
        moved.map((entry) =>
          directory ? `${directory}/${entry.name}` : entry.name,
        ),
      );
      setSelectedPaths(
        (current) =>
          new Set(
            [...current].filter(
              (path) => !moved.some((entry) => entry.path === path),
            ),
          ),
      );
      if (directory)
        updateCache({ expanded: new Set(expanded).add(directory) });
      const directories = new Set([
        directory,
        ...entries.map((entry) => parentDirectoryPath(entry.path)),
      ]);
      for (const path of directories) {
        if (!runtimeContextIsCurrent(requestContext)) return;
        await loadDirectory(path, true);
      }
      if (!runtimeContextIsCurrent(requestContext)) return;
      setSearchRevision((value) => value + 1);
      void loadGitStatus(true);
      const failed = results.find(
        (result): result is PromiseRejectedResult =>
          result.status === "rejected",
      );
      store.notify({
        kind: failed ? "error" : "success",
        message: failed ? "Some files could not be moved" : "Files moved",
        detail: `${moved.length} of ${entries.length} moved${failed ? `: ${String(failed.reason?.message ?? failed.reason)}` : ""}`,
        autoDismissMs: failed ? undefined : 5000,
      });
    } finally {
      if (runtimeContextIsCurrent(requestContext)) {
        movingRef.current = false;
        setMoving(false);
      }
    }
  };

  const markUploadPath = (path: string, uploading: boolean) => {
    setUploadingPaths((current) => {
      const next = new Set(current);
      if (uploading) next.add(path);
      else next.delete(path);
      return next;
    });
  };

  const uploadDroppedFiles = async (directory: string, files: FileList) => {
    if (!workspace?.workspace_id || !connectionClient.isCurrent()) return;
    const requestContext = runtimeContext;
    const uploadFiles = Array.from(files).filter((file) => file.name);
    if (!uploadFiles.length) return;
    markUploadPath(directory, true);
    updateCache({ error: null });
    try {
      const results = await Promise.allSettled(
        uploadFiles.map((file) =>
          uploadExplorerFile(
            connectionClient,
            workspace.workspace_id,
            directory,
            file,
          ),
        ),
      );
      if (!runtimeContextIsCurrent(requestContext)) return;
      const failed = results.find(
        (result): result is PromiseRejectedResult =>
          result.status === "rejected",
      );
      if (failed) throw failed.reason;
      if (directory) {
        updateCache({ expanded: new Set(expanded).add(directory) });
      }
      await loadDirectory(directory, true);
      if (!runtimeContextIsCurrent(requestContext)) return;
      invalidateWrittenPreviews(
        results.flatMap((result) =>
          result.status === "fulfilled" ? [result.value.path] : [],
        ),
      );
      void loadGitStatus(true);
      const uploaded = results.length;
      store.notify({
        kind: "success",
        message: uploaded === 1 ? "File uploaded" : "Files uploaded",
        detail:
          uploaded === 1
            ? uploadFiles[0]?.name
            : `${uploaded} files uploaded to ${directory || "/"}`,
        autoDismissMs: 5000,
      });
    } catch (e) {
      if (!runtimeContextIsCurrent(requestContext)) return;
      store.notify({
        kind: "error",
        message: "Upload failed",
        detail: (e as Error).message,
      });
    } finally {
      if (runtimeContextIsCurrent(requestContext)) {
        markUploadPath(directory, false);
        setDropTargetPath(null);
      }
    }
  };

  const handleDirectoryDragOver = (
    event: DragEvent<HTMLElement>,
    directory: string,
    isDirectory = true,
  ) => {
    const move = isMoveDrag(event);
    if (!move && !isFileDrag(event)) return;
    if (move && !isDirectory) {
      event.stopPropagation();
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    event.dataTransfer.dropEffect = move ? "move" : "copy";
    setDropTargetPath(directory);
  };

  const handleDirectoryDrop = (
    event: DragEvent<HTMLElement>,
    directory: string,
    isDirectory = true,
  ) => {
    const move = isMoveDrag(event);
    if (!move && !isFileDrag(event)) return;
    if (move && !isDirectory) {
      event.stopPropagation();
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (move) void moveDroppedFiles(directory);
    else void uploadDroppedFiles(directory, event.dataTransfer.files);
  };

  const handleRootDragOver = (event: DragEvent<HTMLDivElement>) => {
    if (!isFileDrag(event) && !isMoveDrag(event)) return;
    if ((event.target as HTMLElement | null)?.closest(".file-row")) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = isMoveDrag(event) ? "move" : "copy";
    setDropTargetPath("");
  };

  const handleRootDrop = (event: DragEvent<HTMLDivElement>) => {
    if (!isFileDrag(event) && !isMoveDrag(event)) return;
    if ((event.target as HTMLElement | null)?.closest(".file-row")) return;
    event.preventDefault();
    if (isMoveDrag(event)) void moveDroppedFiles("");
    else void uploadDroppedFiles("", event.dataTransfer.files);
  };

  const openEntryMenu = (entry: FileExplorerEntry, x: number, y: number) => {
    setEntryMenu({ entry, x, y });
  };

  const refreshFiles = () => {
    setSearchRevision((value) => value + 1);
    const paths = new Set(["", ...expanded]);
    for (const path of paths) void loadDirectory(path, true);
    void loadGitStatus(true);
  };

  const refreshAfterStep = useEffectEvent(refreshFiles);
  useEffect(() => {
    if (!open || !cacheWorkspaceId) return;
    return subscribeLastStepCompletion(
      lastStepCompletionKey(connectionClient.connectionId, cacheWorkspaceId),
      refreshAfterStep,
    );
  }, [open, connectionClient, cacheWorkspaceId]);

  const handleEntryPointerDown = (
    event: ReactPointerEvent<HTMLElement>,
    entry: FileExplorerEntry,
  ) => {
    entryPointerType.current = event.pointerType;
    if (event.pointerType === "mouse") return;
    longPressTriggered.current = false;
    longPressStart.current = { x: event.clientX, y: event.clientY };
    clearLongPressTimer();
    longPressTimer.current = setTimeout(() => {
      longPressTriggered.current = true;
      openEntryMenu(entry, event.clientX, event.clientY);
    }, LONG_PRESS_MS);
  };

  const handleEntryPointerMove = (event: ReactPointerEvent<HTMLElement>) => {
    const start = longPressStart.current;
    if (!start) return;
    const dx = Math.abs(event.clientX - start.x);
    const dy = Math.abs(event.clientY - start.y);
    if (dx > LONG_PRESS_MOVE_PX || dy > LONG_PRESS_MOVE_PX) {
      clearLongPressTimer();
      longPressStart.current = null;
    }
  };

  const handleEntryPointerEnd = () => {
    clearLongPressTimer();
    longPressStart.current = null;
  };

  const handleEntryDragStart = (
    event: DragEvent<HTMLElement>,
    entry: FileExplorerEntry,
  ) => {
    // Touch long-press opens the entry menu, so only mouse drags carry paths.
    if (entryPointerType.current !== "mouse") {
      event.preventDefault();
      return;
    }
    setWorkspacePathDragData(event.dataTransfer, entryAbsolutePath(entry));
    if (entry.type !== "directory")
      setWorkspaceFileDragData(event.dataTransfer, entry.path);
    if (entry.type === "directory" || movingRef.current) return;
    const entries = selectedPaths.has(entry.path)
      ? Object.values(children)
          .flat()
          .filter(
            (candidate) =>
              candidate.type !== "directory" &&
              selectedPaths.has(candidate.path),
          )
      : [entry];
    if (!selectedPaths.has(entry.path)) {
      setSelectedPaths(new Set([entry.path]));
      selectionAnchor.current = entry.path;
    }
    draggedEntries.current = { context: runtimeContext, entries };
    event.dataTransfer.effectAllowed = "copyMove";
    event.dataTransfer.setData(FILE_MOVE_DRAG_TYPE, runtimeContext);
  };

  const visibleFilePaths = () =>
    Array.from(
      fileTreeRef.current?.querySelectorAll<HTMLElement>(
        ".file-row[data-file-type]:not([data-file-type='directory'])",
      ) ?? [],
    ).map((row) => row.dataset.filePath!);

  const selectEntry = (
    entry: FileExplorerEntry,
    range = false,
    toggle = false,
  ) => {
    if (entry.type === "directory") {
      setSelectedPaths(new Set());
      selectionAnchor.current = null;
      return;
    }
    const anchor = selectionAnchor.current;
    const paths = visibleFilePaths();
    setSelectedPaths((current) =>
      selectFilePaths(current, entry.path, paths, anchor, range, toggle),
    );
    if (!range || anchor === null || !paths.includes(anchor))
      selectionAnchor.current = entry.path;
  };

  const activateEntry = (entry: FileExplorerEntry) => {
    if (entry.type === "directory") toggleDirectory(entry.path);
    else void loadPreview(entry);
  };

  const focusFirstChild = (current: HTMLElement) => {
    const items = Array.from(
      fileTreeRef.current?.querySelectorAll<HTMLElement>(
        ".file-row[role='treeitem']",
      ) ?? [],
    );
    const index = items.indexOf(current);
    const child = items[index + 1];
    if (
      !child ||
      Number(child.getAttribute("aria-level")) !==
        Number(current.getAttribute("aria-level")) + 1
    ) {
      return;
    }
    current.tabIndex = -1;
    child.tabIndex = 0;
    child.focus({ preventScroll: true });
    child.scrollIntoView({ block: "nearest" });
  };

  const handleEntryKeyDown = (
    event: ReactKeyboardEvent<HTMLDivElement>,
    entry: FileExplorerEntry,
    isDirectory: boolean,
    isExpanded: boolean,
  ) => {
    if (event.target !== event.currentTarget) return;
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "a") {
      event.preventDefault();
      event.stopPropagation();
      setSelectedPaths(new Set(visibleFilePaths()));
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      setSelectedPaths(new Set());
      return;
    }
    if (event.key === " " && !isDirectory) {
      event.preventDefault();
      event.stopPropagation();
      selectEntry(entry, event.shiftKey, event.metaKey || event.ctrlKey);
      return;
    }
    const action = treeKeyboardAction(event.key, event.shiftKey);
    if (!action) return;
    event.preventDefault();

    if (
      action === "next" ||
      action === "previous" ||
      action === "first" ||
      action === "last"
    ) {
      focusTreeItem(event.currentTarget, action);
      if (event.shiftKey) {
        const path = (document.activeElement as HTMLElement | null)?.dataset
          .filePath;
        const target = Object.values(children)
          .flat()
          .find(
            (candidate) =>
              candidate.path === path && candidate.type !== "directory",
          );
        if (target) {
          selectionAnchor.current ??= entry.path;
          selectEntry(target, true);
        }
      }
      return;
    }
    if (action === "expand") {
      if (isDirectory && !isExpanded) toggleDirectory(entry.path);
      else if (isDirectory) focusFirstChild(event.currentTarget);
      return;
    }
    if (action === "collapse") {
      if (isDirectory && isExpanded) {
        toggleDirectory(entry.path);
        return;
      }
      const parentPath = parentDirectoryPath(entry.path);
      const parent = Array.from(
        fileTreeRef.current?.querySelectorAll<HTMLElement>(
          ".file-row[role='treeitem']",
        ) ?? [],
      ).find((candidate) => candidate.dataset.filePath === parentPath);
      parent?.focus({ preventScroll: true });
      parent?.scrollIntoView({ block: "nearest" });
      return;
    }
    event.stopPropagation();
    if (action === "activate") {
      selectEntry(entry);
      activateEntry(entry);
    } else {
      const point = keyboardContextMenuPoint(event.currentTarget);
      openEntryMenu(entry, point.x, point.y);
    }
  };

  const renderEntry = (
    entry: FileExplorerEntry,
    depth: number,
    defaultTabStop = false,
  ) => {
    const isDirectory = entry.type === "directory";
    const uploadDirectory = isDirectory
      ? entry.path
      : parentDirectoryPath(entry.path);
    const isExpanded = expanded.has(entry.path);
    const loading = loadingPaths.has(entry.path);
    const uploading = isDirectory && uploadingPaths.has(entry.path);
    const deleting = deletingPaths.has(entry.path);
    const gitStatus = isDirectory
      ? gitStatusMaps.directoryStatuses.get(entry.path)
      : gitStatusMaps.fileStatuses.get(entry.path);
    const reviewMark = isDirectory
      ? undefined
      : reviewMarkByPath.get(entry.path);
    const meta = [entry.type === "symlink" ? "symlink" : "", displaySize(entry)]
      .filter(Boolean)
      .join(" · ");

    return (
      <div key={entry.path}>
        <div
          className={`file-row ${
            selectedPaths.has(entry.path) ? "is-selected" : ""
          } ${
            treeHasFocus && focusedTreePath === entry.path ? "is-focused" : ""
          } ${
            dropTargetPath === entry.path && isDirectory ? "is-drop-target" : ""
          } ${uploading && isDirectory ? "is-uploading" : ""} ${
            entry.ignored ? "is-ignored" : ""
          }`}
          data-file-path={entry.path}
          data-file-type={entry.type}
          data-parent-path={parentDirectoryPath(entry.path)}
          role="treeitem"
          tabIndex={
            focusedTreePath === entry.path ||
            (!focusedTreePath && defaultTabStop)
              ? 0
              : -1
          }
          aria-level={depth + 1}
          aria-selected={selectedPaths.has(entry.path)}
          aria-expanded={isDirectory ? isExpanded : undefined}
          style={{
            paddingLeft: FILE_TREE_BASE_INDENT + depth * FILE_TREE_INDENT,
          }}
          onFocus={() => setFocusedTreePath(entry.path)}
          onKeyDown={(event) =>
            handleEntryKeyDown(event, entry, isDirectory, isExpanded)
          }
          draggable
          onDragStart={(e) => handleEntryDragStart(e, entry)}
          onDragEnd={() => {
            draggedEntries.current = null;
            setDropTargetPath(null);
          }}
          onDragOver={(e) =>
            handleDirectoryDragOver(e, uploadDirectory, isDirectory)
          }
          onDragLeave={(e) => {
            if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
              setDropTargetPath(null);
            }
          }}
          onDrop={(e) => handleDirectoryDrop(e, uploadDirectory, isDirectory)}
          onContextMenu={(e) => {
            e.preventDefault();
            e.stopPropagation();
            openEntryMenu(entry, e.clientX, e.clientY);
          }}
          onPointerDown={(e) => handleEntryPointerDown(e, entry)}
          onPointerMove={handleEntryPointerMove}
          onPointerUp={handleEntryPointerEnd}
          onPointerCancel={handleEntryPointerEnd}
          onPointerLeave={handleEntryPointerEnd}
          onClick={(event) => {
            event.currentTarget.focus({ preventScroll: true });
            if (longPressTriggered.current) {
              longPressTriggered.current = false;
              return;
            }
            selectEntry(
              entry,
              !isDirectory && event.shiftKey,
              !isDirectory && (event.metaKey || event.ctrlKey),
            );
            if (!event.shiftKey && !event.metaKey && !event.ctrlKey)
              activateEntry(entry);
          }}
          onAuxClick={(event) => {
            // A middle click: the file on the split's other side.
            if (event.button !== 1 || isDirectory || !onOpenBeside) return;
            event.preventDefault();
            onOpenBeside(entry);
          }}
          onDoubleClick={(event) => {
            if (
              entry.type !== "directory" &&
              !(
                event.target instanceof Element &&
                event.target.closest("button")
              )
            )
              pinFile(entry);
          }}
        >
          <button
            type="button"
            className="file-twisty"
            tabIndex={-1}
            disabled={!isDirectory}
            onClick={(e) => {
              e.stopPropagation();
              e.currentTarget
                .closest<HTMLElement>(".file-row")
                ?.focus({ preventScroll: true });
              if (isDirectory) toggleDirectory(entry.path);
            }}
            aria-label={isExpanded ? "Collapse folder" : "Expand folder"}
          >
            {isDirectory ? (
              isExpanded ? (
                <ChevronDown size={14} />
              ) : (
                <ChevronRight size={14} />
              )
            ) : null}
          </button>
          <span className="file-icon">
            {isDirectory ? (
              isExpanded ? (
                <FolderOpen size={16} />
              ) : (
                <Folder size={16} />
              )
            ) : (
              <File size={16} />
            )}
          </span>
          <span
            className="file-name"
            title={
              entry.ignored ? `${entry.path} · Ignored by Git` : entry.path
            }
          >
            {entry.name}
          </span>
          {gitStatus ? (
            <span
              className="file-git-status"
              title={gitStatus.title}
              role="img"
              aria-label={gitStatus.title}
            >
              {gitStatus.codes.map((code) => (
                <span
                  className={`git-status-code git-status-${code.toLowerCase()}`}
                  key={code}
                  aria-hidden="true"
                >
                  {code}
                </span>
              ))}
            </span>
          ) : null}
          {reviewMark ? (
            <span
              className={`file-review-mark ${reviewMark.reviewed ? "is-reviewed" : ""} ${reviewMark.other ? "is-other" : ""}`}
              data-review-mark={
                reviewMark.reviewed
                  ? reviewMark.other
                    ? "other-reviewed"
                    : "reviewed"
                  : "other"
              }
              title={
                reviewMark.other
                  ? reviewMark.reviewed
                    ? "In the review, no change: reviewed"
                    : "In the review, no change: commented on"
                  : "Reviewed"
              }
            >
              {reviewMark.reviewed ? "\u2713" : "\u2022"}
            </span>
          ) : null}
          {meta ? <span className="file-meta">{meta}</span> : null}
          {loading || uploading || deleting ? (
            <span className="row-spinner" />
          ) : null}
          <span className="file-actions">
            <button
              type="button"
              className="ghost file-action"
              tabIndex={-1}
              title="File actions"
              aria-label="File actions"
              aria-haspopup="menu"
              onClick={(e) => {
                e.stopPropagation();
                e.currentTarget
                  .closest<HTMLElement>(".file-row")
                  ?.focus({ preventScroll: true });
                const rect = e.currentTarget.getBoundingClientRect();
                const below = rect.bottom + 4;
                const y =
                  below + ENTRY_MENU_HEIGHT <= window.innerHeight - 8
                    ? below
                    : Math.max(8, rect.top - 4 - ENTRY_MENU_HEIGHT);
                openEntryMenu(entry, rect.right - ENTRY_MENU_WIDTH, y);
              }}
            >
              <Ellipsis size={14} />
            </button>
          </span>
        </div>
        {!query && isDirectory && isExpanded
          ? renderDirectory(entry.path, depth + 1)
          : null}
      </div>
    );
  };

  const renderDirectory = (path: string, depth: number) => {
    const entries = children[path];
    if (!entries && loadingPaths.has(path)) {
      return (
        <div
          className="file-row file-row-loading"
          style={{
            paddingLeft: FILE_TREE_BASE_INDENT + depth * FILE_TREE_INDENT,
          }}
        >
          <span className="file-loading-spinner" />
          <span className="file-loading-text">Loading directory</span>
        </div>
      );
    }
    if (!entries) return null;
    if (entries.length === 0) {
      return (
        <div
          className="file-row file-row-muted"
          style={{
            paddingLeft: FILE_TREE_BASE_INDENT + depth * FILE_TREE_INDENT,
          }}
        >
          Empty
        </div>
      );
    }
    return entries.map((entry, index) =>
      renderEntry(entry, depth, path === "" && index === 0),
    );
  };

  const renderInitialLoading = () => (
    <div className="file-skeleton-list" aria-label="Loading files">
      {Array.from({ length: 5 }, (_, index) => (
        <div className="file-skeleton-row" key={index}>
          <span className="file-skeleton-icon" />
          <span className="file-skeleton-lines">
            <span className="file-skeleton-line file-skeleton-line-name" />
            <span className="file-skeleton-line file-skeleton-line-path" />
          </span>
        </div>
      ))}
    </div>
  );

  const toggleShowHidden = () => {
    writeExplorerCache(
      connectionClient,
      cacheWorkspaceId,
      !showHidden,
      { search },
      cacheResourceKey,
    );
    setShowHidden(!showHidden);
  };
  /*
   * The tree's `:` commands in the inspector's prompt, each its toolbar's
   * button or field (none while browsing the filesystem, which has its own).
   */
  const inInspector = !!useInspectorCommands(
    workspace && !filesystem
      ? {
          commands: [
            {
              name: "refresh",
              description: "refresh the file tree (the Refresh button)",
              run: refreshFiles,
            },
            {
              name: "hidden",
              usage: "[on | off]",
              description: showHidden
                ? "hide the hidden files (the eye button)"
                : "show the hidden files (the eye button)",
              complete: () => [
                ["on", "show them"],
                ["off", "hide them"],
              ],
              run: (argument) => {
                if (argument === "on" && showHidden) return;
                if (argument === "off" && !showHidden) return;
                toggleShowHidden();
              },
            },
            {
              name: "newfolder",
              aliases: ["mkdir"],
              description: "a new folder in the workspace root (New folder)",
              run: () => setNewFolderDirectory(""),
            },
            {
              name: "browse",
              description:
                "browse the filesystem, outside the workspace too (Browse filesystem)",
              run: () => {
                setEntryMenu(null);
                setPendingDeleteEntry(null);
                setFilesystemContext(runtimeContext);
              },
            },
            {
              name: "search",
              aliases: ["find"],
              usage: "[words]",
              description: `search the checkout: find a file (the search box, ${shortcutLabel("files.find")})`,
              run: (argument) => {
                if (argument) updateCache({ search: argument });
                searchInputRef.current?.focus({ preventScroll: true });
              },
            },
          ],
        }
      : null,
  );

  return (
    <>
      {showCloseButton ? (
        <>
          <div className="modal-head">
            <h2>File Explorer</h2>
            <CloseButton onClick={onClose} />
          </div>
          {workspace ? (
            <div className="file-explorer-summary">
              <span>{workspaceName(workspace)}</span>
              <code>
                {rootInfo?.root ??
                  (initialWorkspacePath(workspace) || "Loading path...")}
              </code>
            </div>
          ) : null}
        </>
      ) : null}

      {!workspace ? (
        <p className="modal-error">No workspace is focused.</p>
      ) : null}

      <div className="file-explorer-content">
        <div
          className="file-explorer-browser"
          onContextMenu={(event) => {
            if (
              filesystem ||
              !workspace ||
              (event.target as Element).closest(
                "[data-file-path], .file-explorer-toolbar, .file-search-result",
              )
            )
              return;
            event.preventDefault();
            event.stopPropagation();
            setEntryMenu({ entry: null, x: event.clientX, y: event.clientY });
          }}
        >
          {filesystem && workspace ? (
            <FilesystemBrowser
              key={runtimeContext}
              client={connectionClient}
              workspaceId={workspace.workspace_id}
              initialPath={rootInfo?.root || initialWorkspacePath(workspace)}
              showHidden={showHidden}
              onShowHiddenChange={setShowHidden}
              activePath={givenActivePath ?? previewEntry?.path}
              onSelect={(entry) => {
                void loadPreview(entry);
              }}
              onPinFile={pinFile}
              onMenu={openEntryMenu}
              onExit={() => {
                setEntryMenu(null);
                setFilesystemContext(null);
              }}
            />
          ) : (
            <>
              <div className="file-explorer-toolbar">
                <label className="file-search">
                  <Search size={14} />
                  <input
                    ref={searchInputRef}
                    value={search}
                    onChange={(e) =>
                      updateCache({ search: e.currentTarget.value })
                    }
                    placeholder="Search checkout"
                    aria-label="Search checkout"
                    maxLength={512}
                  />
                </label>
                <div className="file-explorer-controls">
                  <ThemedSelect
                    className="file-search-mode"
                    aria-label="Search type"
                    title="Loaded searches include only expanded directories and support globs"
                    value={searchMode}
                    options={[
                      { value: "files", label: "Files" },
                      { value: "content", label: "Content" },
                      { value: "loaded", label: "Loaded" },
                    ]}
                    onChange={(value) =>
                      setSearchMode(value as "files" | "content" | "loaded")
                    }
                  />
                  <button
                    type="button"
                    className="file-hidden-toggle file-toolbar-icon"
                    aria-label="Show hidden files"
                    aria-pressed={showHidden}
                    title="Show hidden files"
                    onClick={toggleShowHidden}
                  >
                    {showHidden ? <Eye size={15} /> : <EyeOff size={15} />}
                  </button>
                  <span className="file-toolbar-end">
                    <button
                      type="button"
                      className="file-toolbar-icon"
                      aria-label="New folder"
                      title={`New folder in workspace root${inInspector ? " (:newfolder)" : ""}`}
                      disabled={!workspace}
                      onClick={() => setNewFolderDirectory("")}
                    >
                      <FolderPlus size={15} />
                    </button>
                    <button
                      type="button"
                      className="file-toolbar-icon"
                      aria-label="Browse filesystem"
                      title="Browse filesystem: allow navigation outside this workspace"
                      disabled={!workspace}
                      onClick={() => {
                        setEntryMenu(null);
                        setPendingDeleteEntry(null);
                        setFilesystemContext(runtimeContext);
                      }}
                    >
                      <FolderOpen size={15} />
                    </button>
                    <button
                      type="button"
                      className="file-toolbar-icon"
                      aria-label="Refresh files"
                      title={inInspector ? "Refresh (:refresh)" : "Refresh"}
                      disabled={!workspace}
                      onClick={refreshFiles}
                    >
                      <RefreshCw
                        className={gitSummaryState.loading ? "is-spinning" : ""}
                        size={15}
                      />
                    </button>
                  </span>
                </div>
              </div>

              {error ? (
                <p className="modal-error">
                  {error}{" "}
                  <button
                    type="button"
                    className="btn ghost"
                    onClick={refreshFiles}
                  >
                    Retry
                  </button>
                </p>
              ) : null}
              {selectedPaths.size > 1 || moving ? (
                <div className="file-upload-status" role="status">
                  {moving
                    ? "Moving files..."
                    : `${selectedPaths.size} files selected`}
                </div>
              ) : null}
              {rootInfo?.truncated ? (
                <p className="modal-error">
                  This directory is truncated at 1000 entries.
                </p>
              ) : null}

              <div
                ref={fileTreeRef}
                className={`file-tree ${dropTargetPath === "" ? "is-drop-target" : ""}`}
                role={query && searchMode !== "loaded" ? undefined : "tree"}
                aria-label="Workspace files"
                aria-multiselectable={
                  query && searchMode !== "loaded" ? undefined : true
                }
                onFocusCapture={() => setTreeHasFocus(true)}
                onBlurCapture={(event) => {
                  if (
                    !event.currentTarget.contains(event.relatedTarget as Node)
                  ) {
                    setTreeHasFocus(false);
                  }
                }}
                onDragOver={handleRootDragOver}
                onDragLeave={(e) => {
                  if (
                    !e.currentTarget.contains(e.relatedTarget as Node | null)
                  ) {
                    setDropTargetPath(null);
                  }
                }}
                onDrop={handleRootDrop}
              >
                {uploadingPaths.has("") ? (
                  <div className="file-upload-status">
                    <span className="row-spinner" />
                    Uploading to workspace root
                  </div>
                ) : dropTargetPath === "" ? (
                  <div className="file-upload-status">
                    <Upload size={14} />
                    {draggedEntries.current
                      ? "Drop files to move to workspace root"
                      : "Drop files to upload to workspace root"}
                  </div>
                ) : null}
                {query && searchMode === "loaded" ? (
                  loadedMatches.length ? (
                    loadedMatches.map((entry, index) =>
                      renderEntry(entry, 0, index === 0),
                    )
                  ) : (
                    <div className="file-row file-row-muted">
                      No loaded files match.
                    </div>
                  )
                ) : query ? (
                  <div className="file-search-results">
                    {searchState.loading ? (
                      <div className="file-row file-row-muted" role="status">
                        Searching checkout...
                      </div>
                    ) : searchState.error ? (
                      <div className="file-row file-row-muted" role="alert">
                        Search failed: {searchState.error}
                      </div>
                    ) : searchState.response?.results.length ? (
                      <>
                        <div className="file-row file-row-muted" role="status">
                          {searchState.response.results.length} matches
                        </div>
                        {searchState.response.results.map((result, index) => (
                          <button
                            key={`${result.path}:${result.line ?? 0}:${index}`}
                            type="button"
                            className="file-search-result"
                            onClick={() =>
                              void loadPreview(
                                {
                                  name:
                                    result.path.split("/").pop() ?? result.path,
                                  path: result.path,
                                  type: "file",
                                  size: 0,
                                  mtime_ms: 0,
                                  hidden: false,
                                },
                                undefined,
                                false,
                                result.line,
                                result.snippet,
                              )
                            }
                          >
                            <span className="file-search-result-path">
                              {result.path}
                              {result.line ? `:${result.line}` : ""}
                            </span>
                            {result.snippet ? (
                              <span className="file-search-result-snippet">
                                {result.snippet}
                              </span>
                            ) : null}
                          </button>
                        ))}
                        {searchState.response.truncated ? (
                          <div
                            className="file-row file-row-muted"
                            role="status"
                          >
                            Results truncated at 100. Refine the search.
                          </div>
                        ) : null}
                      </>
                    ) : (
                      <div className="file-row file-row-muted" role="status">
                        No matches in this checkout.
                      </div>
                    )}
                  </div>
                ) : !children[""] && loadingPaths.has("") ? (
                  renderInitialLoading()
                ) : (
                  renderDirectory("", 0)
                )}
              </div>
            </>
          )}
        </div>
        {previewPlacement === "inline" ? (
          <Suspense fallback={<div role="status">Loading preview...</div>}>
            <FilePreviewContent
              entry={previewEntry}
              preview={preview}
              loading={previewLoading}
              error={previewError}
              onRefresh={() => {
                if (previewEntry)
                  void loadPreview(previewEntry, previewFragment, true);
              }}
              fragment={previewFragment}
              line={previewLine}
              snippet={previewSnippet}
              onOpenFile={(path, fragment) =>
                void loadPreview(
                  {
                    name: path.split("/").pop() ?? path,
                    path,
                    type: "file",
                    size: 0,
                    mtime_ms: 0,
                    hidden: false,
                  },
                  fragment,
                )
              }
            />
          </Suspense>
        ) : null}
      </div>
      <FileExplorerEntryMenu
        state={entryMenu}
        onClose={() => setEntryMenu(null)}
        onDownload={downloadEntry}
        onCopy={(entry) => {
          void copyEntryPath(entry);
        }}
        onReveal={
          canReveal && workspace?.workspace_id
            ? (entry) =>
                void revealInFileManager(
                  connectionClient,
                  workspace.workspace_id,
                  entry.path,
                )
            : undefined
        }
        onDelete={filesystem ? undefined : setPendingDeleteEntry}
        onCreateDirectory={filesystem ? undefined : setNewFolderDirectory}
        onRefresh={refreshFiles}
        onOpenBeside={onOpenBeside}
      />
      <TextInputDialog
        open={newFolderDirectory !== null}
        title="New folder"
        label="Folder name"
        placeholder="New folder"
        submitLabel="Create"
        submitting={creatingDirectory}
        onClose={() => setNewFolderDirectory(null)}
        onSubmit={(name) => void createDirectory(name)}
      />
      <ConfirmDialog
        open={!!pendingDeleteEntry}
        title={
          pendingDeleteEntry?.type === "directory"
            ? "Delete Directory"
            : "Delete File"
        }
        message={
          pendingDeleteEntry
            ? `Delete ${pendingDeleteEntry.type === "directory" ? "directory" : "file"} "${pendingDeleteEntry.path}"? This cannot be undone.`
            : "Delete this item?"
        }
        confirmLabel="Delete"
        danger
        onClose={() => setPendingDeleteEntry(null)}
        onConfirm={() => {
          if (pendingDeleteEntry) void deleteEntry(pendingDeleteEntry);
        }}
      />
    </>
  );
}

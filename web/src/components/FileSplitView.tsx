import {
  type ComponentProps,
  type DragEvent as ReactDragEvent,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { ArrowLeftRight, Columns2, Rows2, X } from "lucide-react";
import type { ConnectionClient } from "../api";
import { roamgateLocalStorage, subscribeLocalStorage } from "../browserStorage";
import {
  closeFileSplit,
  clampFileSplitRatio,
  DEFAULT_FILE_SPLIT_RATIO,
  type FileSplitOrientation,
  type FileSplitSide,
  type FileSplitState,
  fileSplitStorageKey,
  FILE_SPLIT_MAX_RATIO,
  FILE_SPLIT_MIN_RATIO,
  openFileSplit,
  otherFileSplitSide,
  readFileSplit,
  writeFileSplit,
} from "../fileSplit";
import { shortcutLabel } from "../shortcutPreferences";
import type { ResourceScope } from "../workspaceResource";
import {
  isWorkspaceFileDrag,
  workspaceFileFromDrag,
} from "../workspacePathDrag";
import { requestFilePreview } from "./fileExplorerResources";
import type {
  FileExplorerEntry,
  FileExplorerList,
  FilePreview,
} from "../types";
import { completeFilePath, type FilePathListing } from "../fileSplitCommands";
import { FilePreviewContent } from "./FilePreviewContent";
import { InspectorHeaderSlotContext } from "./inspectorHeaderSlot";
import { ResizeSeparator } from "./ResizeSeparator";
import "./FileSplitView.css";

/** A shortcut's keys, empty when unassigned. */
export function splitShortcut(id: "files.split" | "files.splitFocus"): string {
  const label = shortcutLabel(id);
  return label === "Unassigned" ? "" : label;
}

/** A file opened from a path alone (a link, a drop, `:vsplit PATH`). */
export function fileSplitEntry(path: string): FileExplorerEntry {
  const name = path.split("/").filter(Boolean).pop() ?? path;
  return {
    name,
    path,
    type: "file",
    size: 0,
    mtime_ms: 0,
    hidden: name.startsWith("."),
  };
}

function fileName(path: string | null | undefined): string {
  if (!path) return "No file";
  return path.split("/").filter(Boolean).pop() ?? path;
}

export type FileSplitController = {
  state: FileSplitState;
  /**
   * Opens the split (or moves its second side) on `path`; none: the file
   * the primary side shows, at its own place.
   */
  open: (target?: {
    path?: string | null;
    fragment?: string;
    line?: number;
    orientation?: FileSplitOrientation;
    focus?: FileSplitSide;
  }) => void;
  /** Opens the split, or closes it (the split button, its shortcut). */
  toggle: (orientation?: FileSplitOrientation) => void;
  /** Back to one side: `side` closed (the second one by default). */
  close: (side?: FileSplitSide) => void;
  setOrientation: (orientation: FileSplitOrientation) => void;
  setRatio: (ratio: number) => void;
  setFocus: (side: FileSplitSide) => void;
  /** Exchanges the two sides' files. */
  swap: () => void;
  /** Focuses the other side (or `side`). */
  focusSide: (side?: FileSplitSide) => void;
  /** Opens `path` on the side other than `from` (the split opened). */
  openOther: (path: string, fragment?: string, from?: FileSplitSide) => void;
  /** The split's element, once drawn: where the sides are focused. */
  rootRef: { current: HTMLDivElement | null };
};

/**
 * The split's state for a checkout or workspace (its scope), kept in this
 * browser so a reload shows it again; the primary side is the Files
 * view's own file (`primaryPath`), shown and opened by `openPrimary`.
 */
export function useFileSplit(
  scope: ResourceScope,
  primaryPath: string | null,
  openPrimary: (path: string, fragment?: string) => void,
): FileSplitController {
  const key = fileSplitStorageKey(scope);
  const [stored, setStored] = useState(() => ({
    key,
    value: readFileSplit(roamgateLocalStorage, scope),
  }));
  const state =
    stored.key === key
      ? stored.value
      : readFileSplit(roamgateLocalStorage, scope);
  const live = useRef({ state, scope, key, primaryPath, openPrimary });
  live.current = { state, scope, key, primaryPath, openPrimary };
  const rootRef = useRef<HTMLDivElement | null>(null);

  // Another tab of this browser changed it (another workspace's split is
  // read as it is shown: `state` above).
  useEffect(() => {
    return subscribeLocalStorage((changed) => {
      if (changed !== null && changed !== key) return;
      const value = readFileSplit(roamgateLocalStorage, live.current.scope);
      setStored({ key, value });
    });
  }, [key]);

  const update = useCallback(
    (change: (current: FileSplitState) => FileSplitState) => {
      const {
        state: current,
        scope: currentScope,
        key: currentKey,
      } = live.current;
      const next = change(current);
      if (next === current) return;
      live.current = { ...live.current, state: next };
      writeFileSplit(roamgateLocalStorage, currentScope, next);
      setStored({ key: currentKey, value: next });
    },
    [],
  );

  return useMemo((): FileSplitController => {
    /** The keys into a side, once drawn (a side just opened has no element yet). */
    const focusPane = (side: FileSplitSide, onlyIfLost = false) =>
      requestAnimationFrame(() => {
        const root = rootRef.current;
        if (onlyIfLost && root?.contains(document.activeElement)) return;
        const pane = root?.querySelector<HTMLElement>(
          `.file-split-pane[data-split-side="${side}"]`,
        );
        if (!pane) return;
        if (focusSplitEditor(pane)) return;
        // Its file is still loading: the keys wait in the side, and go to
        // its editor once drawn, unless they went elsewhere meanwhile.
        const waiting = focusFirst(splitFallbacks(pane));
        watchSplitEditor(pane, waiting);
      });
    const focusSide = (side?: FileSplitSide) => {
      const target = side ?? otherFileSplitSide(live.current.state.focus);
      update((current) =>
        current.focus === target ? current : { ...current, focus: target },
      );
      focusPane(target);
    };
    const open: FileSplitController["open"] = (target = {}) =>
      update((current) =>
        openFileSplit(current, {
          ...target,
          path:
            target.path !== undefined
              ? target.path
              : current.open
                ? current.path
                : live.current.primaryPath,
          ...(target.path === undefined && !current.open
            ? { fragment: undefined, line: undefined }
            : {}),
        }),
      );
    return {
      state,
      rootRef,
      open,
      toggle: (orientation) => {
        const current = live.current.state;
        if (
          current.open &&
          (!orientation || orientation === current.orientation)
        ) {
          update(closeFileSplit);
          focusPane("primary", true);
          return;
        }
        open({ ...(orientation ? { orientation } : {}) });
      },
      close: (side = "secondary") => {
        const current = live.current.state;
        if (!current.open) return;
        // The first side closed: the second one's file is the one shown.
        if (side === "primary" && current.path)
          live.current.openPrimary(current.path, current.fragment);
        update(closeFileSplit);
        // The keys stay in the file view, on the side left.
        focusPane("primary", true);
      },
      setOrientation: (orientation) =>
        update((current) =>
          current.orientation === orientation
            ? current
            : { ...current, orientation },
        ),
      setRatio: (ratio) =>
        update((current) => {
          const next = clampFileSplitRatio(ratio);
          return current.ratio === next ? current : { ...current, ratio: next };
        }),
      setFocus: (side) =>
        update((current) =>
          current.focus === side ? current : { ...current, focus: side },
        ),
      swap: () => {
        const { state: current, primaryPath: shown } = live.current;
        if (!current.open) return;
        const secondary = current.path;
        update((value) => ({
          ...value,
          path: shown,
          fragment: undefined,
          line: undefined,
        }));
        if (secondary && secondary !== shown)
          live.current.openPrimary(secondary, current.fragment);
      },
      focusSide,
      openOther: (path, fragment, from = "primary") => {
        if (from === "secondary") {
          live.current.openPrimary(path, fragment);
          focusSide("primary");
          return;
        }
        // The side it opens on takes the keys (on a phone, it is shown).
        open({ path, ...(fragment ? { fragment } : {}) });
        focusSide("secondary");
      },
    };
  }, [state, update]);
}

/** A side's own editor: the source's, the rendered Markdown's. */
const SPLIT_EDITOR = ".cm-content, .file-preview-markdown";

/** Focuses the first of `targets` that takes it; returns it. */
function focusFirst(targets: readonly HTMLElement[]): HTMLElement | null {
  for (const into of targets) {
    into.focus({ preventScroll: true });
    if (document.activeElement === into) return into;
  }
  return null;
}

/** The keys into a side's editor, when it has one drawn. */
function focusSplitEditor(pane: HTMLElement): boolean {
  return !!focusFirst([...pane.querySelectorAll<HTMLElement>(SPLIT_EDITOR)]);
}

/** Where the keys wait while a side's file loads. */
function splitFallbacks(pane: HTMLElement): HTMLElement[] {
  return [
    ...pane.querySelectorAll<HTMLElement>(
      ".file-preview-with-threads [tabindex], .file-preview",
    ),
    pane,
  ];
}

/** How long a side's editor is waited for before the keys stay put. */
export const SPLIT_EDITOR_WAIT_MS = 5000;

/*
 * Once a side's editor is drawn, the keys go to it, as long as they are
 * still where they waited (`waiting`, or nowhere): a click or a key
 * elsewhere meanwhile keeps its focus.
 */
function watchSplitEditor(pane: HTMLElement, waiting: HTMLElement | null) {
  const stillWaiting = () => {
    const active = document.activeElement;
    return (
      active === waiting ||
      active === null ||
      active === document.body ||
      (waiting === null && pane.contains(active))
    );
  };
  const observer = new MutationObserver(() => {
    if (!pane.isConnected || !stillWaiting()) return stop();
    if (focusSplitEditor(pane)) stop();
  });
  const timer = setTimeout(() => stop(), SPLIT_EDITOR_WAIT_MS);
  function stop() {
    observer.disconnect();
    clearTimeout(timer);
  }
  observer.observe(pane, { childList: true, subtree: true });
}

type SharedPreviewProps = Pick<
  ComponentProps<typeof FilePreviewContent>,
  | "annotations"
  | "onCreateAnnotation"
  | "onAddReviewImage"
  | "onShowInReview"
  | "reviewFiles"
  | "onReanchorAnnotations"
>;

type SecondaryPreview = {
  path: string | null;
  preview: FilePreview | null;
  loading: boolean;
  error: string | null;
};

/** The second side's file, read on its own (the primary side's is App's). */
function useSecondaryPreview(
  workspaceId: string,
  client: ConnectionClient,
  path: string | null,
  open: boolean,
): SecondaryPreview & { refresh: () => void } {
  const [loaded, setLoaded] = useState<SecondaryPreview>({
    path: null,
    preview: null,
    loading: false,
    error: null,
  });
  const [revision, setRevision] = useState(0);
  const request = useRef(0);
  useEffect(() => {
    if (!open || !path) {
      request.current += 1;
      return;
    }
    const id = request.current + 1;
    request.current = id;
    // A site's page is shown by the preview itself, no file to read.
    if (/^https?:\/\//i.test(path)) {
      setLoaded({ path, preview: null, loading: false, error: null });
      return;
    }
    // A reload keeps the file shown meanwhile (FilePreviewContent holds it).
    setLoaded({ path, preview: null, loading: true, error: null });
    void requestFilePreview(workspaceId, path, { client, refresh: true })
      .then((preview) => {
        if (request.current !== id || !client.isCurrent()) return;
        setLoaded({ path, preview, loading: false, error: null });
      })
      .catch((error) => {
        if (request.current !== id || !client.isCurrent()) return;
        setLoaded({
          path,
          preview: null,
          loading: false,
          error: error instanceof Error ? error.message : String(error),
        });
      });
  }, [client, open, path, revision, workspaceId]);
  return {
    ...(loaded.path === path
      ? loaded
      : { path, preview: null, loading: !!path, error: null }),
    refresh: () => setRevision((value) => value + 1),
  };
}

/**
 * Tab's file paths for `:split` and `:vsplit`: a directory's entries,
 * listed once asked for (the prompt is drawn again when they come).
 */
export function useFilePathCompletion(
  workspaceId: string | undefined,
  client: ConnectionClient,
): (typed: string) => [string, string][] {
  const listings = useRef(new Map<string, FilePathListing>());
  const pending = useRef(new Set<string>());
  const [, setListed] = useState(0);
  const scope = `${client.connectionId}:${workspaceId ?? ""}`;
  const scopeRef = useRef(scope);
  if (scopeRef.current !== scope) {
    scopeRef.current = scope;
    listings.current = new Map();
    pending.current = new Set();
  }
  return (typed) =>
    workspaceId
      ? completeFilePath(
          typed,
          (directory) => listings.current.get(directory),
          (directory) => {
            if (pending.current.has(directory) || !client.isCurrent()) return;
            pending.current.add(directory);
            const asked = listings.current;
            void client
              .call("file.list", {
                workspace_id: workspaceId,
                path: directory,
                show_hidden: true,
              })
              .then((list) => {
                if (listings.current !== asked) return;
                asked.set(directory, (list as FileExplorerList).entries);
                setListed((value) => value + 1);
              })
              .catch(() => {
                if (listings.current !== asked) return;
                asked.set(directory, []);
              })
              .finally(() => pending.current.delete(directory));
          },
        )
      : [];
}

/** The sides' share of the room with the pointer at `at` in the split. */
function ratioAt(
  at: number,
  separator: HTMLElement,
  orientation: FileSplitOrientation,
): number {
  const split = separator.parentElement;
  if (!split) return DEFAULT_FILE_SPLIT_RATIO;
  const bounds = split.getBoundingClientRect();
  const size = orientation === "rows" ? bounds.height : bounds.width;
  if (size <= 0) return DEFAULT_FILE_SPLIT_RATIO;
  const offset = at - (orientation === "rows" ? bounds.top : bounds.left);
  return clampFileSplitRatio(offset / size);
}

/**
 * The Files view's file, split in two when asked: the primary side (the
 * view's tabs and file, `primary`) and a second side with a file of its
 * own. Each side has its own place, selection and comments; a link
 * Ctrl/Cmd-clicked on a side opens on the other; a file dragged from the
 * tree onto a side opens there. On a phone one side is shown at a time,
 * with a switch between them.
 */
export function FileSplitView({
  split,
  compact,
  workspaceId,
  connectionClient,
  placeScope,
  primary,
  primaryPath,
  onOpenPrimary,
  previewProps,
}: {
  split: FileSplitController;
  compact: boolean;
  workspaceId: string;
  connectionClient: ConnectionClient;
  placeScope?: string;
  /**
   * The primary side, given how a link on it opens a file, and how it
   * opens one on the other side (a definition's Ctrl/Cmd+Alt-click).
   */
  primary: (
    onOpenFile: (path: string, fragment?: string) => void,
    onOpenBeside: (path: string, fragment?: string) => void,
  ) => ReactNode;
  primaryPath: string | null;
  onOpenPrimary: (path: string, fragment?: string) => void;
  previewProps: SharedPreviewProps;
}) {
  const { state } = split;
  const slot = useContext(InspectorHeaderSlotContext);
  const [dragRatio, setDragRatio] = useState<number | null>(null);
  const [dropSide, setDropSide] = useState<FileSplitSide | null>(null);
  /** The side a Ctrl/Cmd-click is going through, while it is. */
  const modifierClick = useRef<FileSplitSide | null>(null);
  const secondary = useSecondaryPreview(
    workspaceId,
    connectionClient,
    state.path,
    state.open,
  );
  const ratio = dragRatio ?? state.ratio;
  const orientation = state.orientation;

  const openFrom =
    (side: FileSplitSide) =>
    (path: string, fragment?: string): void => {
      if (modifierClick.current === side) {
        modifierClick.current = null;
        split.openOther(path, fragment, side);
        return;
      }
      if (side === "primary") onOpenPrimary(path, fragment);
      else split.open({ path, ...(fragment ? { fragment } : {}) });
    };

  const paneEvents = (side: FileSplitSide) => ({
    "data-split-side": side,
    onFocusCapture: () => {
      if (state.open && state.focus !== side) split.setFocus(side);
    },
    onPointerDownCapture: () => {
      if (state.open && state.focus !== side) split.setFocus(side);
    },
    onClickCapture: (event: React.MouseEvent) => {
      modifierClick.current =
        event.ctrlKey || event.metaKey ? side : modifierClick.current;
    },
    onClick: () => {
      modifierClick.current = null;
    },
    onDragOver: (event: ReactDragEvent<HTMLElement>) => {
      if (!isWorkspaceFileDrag(event.dataTransfer)) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = "copy";
      const target = dropTarget(event, side);
      if (dropSide !== target) setDropSide(target);
    },
    onDragLeave: (event: ReactDragEvent<HTMLElement>) => {
      if (!event.currentTarget.contains(event.relatedTarget as Node | null))
        setDropSide(null);
    },
    onDrop: (event: ReactDragEvent<HTMLElement>) => {
      if (!isWorkspaceFileDrag(event.dataTransfer)) return;
      const path = workspaceFileFromDrag(event.dataTransfer);
      const target = dropTarget(event, side);
      setDropSide(null);
      if (!path) return;
      event.preventDefault();
      if (target === "primary") onOpenPrimary(path);
      else split.open({ path, focus: "secondary" });
    },
  });

  /*
   * Where a dragged file goes: the side it is over; with one side, its
   * far half opens the split on it.
   */
  const dropTarget = (
    event: ReactDragEvent<HTMLElement>,
    side: FileSplitSide,
  ): FileSplitSide => {
    if (state.open || compact) return side;
    const bounds = event.currentTarget.getBoundingClientRect();
    const far =
      orientation === "rows"
        ? event.clientY > bounds.top + bounds.height / 2
        : event.clientX > bounds.left + bounds.width / 2;
    return far ? "secondary" : "primary";
  };

  const open = state.open;
  const shown: FileSplitSide = state.focus;
  const style = open
    ? ({
        "--file-split-primary": `${ratio * 100}%`,
      } as React.CSSProperties)
    : undefined;
  const splitKeys = splitShortcut("files.split");
  const otherKeys = splitShortcut("files.splitFocus");

  return (
    <div
      ref={(element) => {
        split.rootRef.current = element;
      }}
      className={`file-split is-${orientation} ${open ? "is-open" : ""} ${
        compact ? "is-compact" : ""
      } ${dropSide ? `is-dropping-${dropSide}` : ""}`}
      style={style}
    >
      {open && compact ? (
        <div className="file-split-switch" role="tablist" aria-label="Sides">
          {(["primary", "secondary"] as const).map((side) => (
            <button
              key={side}
              type="button"
              role="tab"
              aria-selected={shown === side}
              className={`file-split-switch-tab ${
                shown === side ? "is-active" : ""
              }`}
              title={
                side === "primary" ? (primaryPath ?? "") : (state.path ?? "")
              }
              onClick={() => split.setFocus(side)}
            >
              {fileName(side === "primary" ? primaryPath : state.path)}
            </button>
          ))}
          <button
            type="button"
            className="file-split-action"
            title="Close the split (:unsplit)"
            aria-label="Close the split"
            onClick={() => split.close(shown)}
          >
            <X size={14} aria-hidden="true" />
          </button>
        </div>
      ) : null}
      <div
        className={`file-split-pane is-primary ${
          open && state.focus === "primary" ? "is-focused" : ""
        } ${open && compact && shown !== "primary" ? "is-hidden" : ""}`}
        tabIndex={-1}
        {...paneEvents("primary")}
      >
        <InspectorHeaderSlotContext.Provider value={open ? null : slot}>
          {primary(openFrom("primary"), (path, fragment) =>
            split.openOther(path, fragment, "primary"),
          )}
        </InspectorHeaderSlotContext.Provider>
        {!open && dropSide === "secondary" ? (
          <div className="file-split-drop-hint" aria-hidden="true">
            Open beside
          </div>
        ) : null}
      </div>
      {open && !compact ? (
        <ResizeSeparator
          className="file-split-resizer"
          label="Resize the split"
          orientation={orientation === "rows" ? "horizontal" : "vertical"}
          value={ratio}
          valueMin={FILE_SPLIT_MIN_RATIO * 100}
          valueMax={FILE_SPLIT_MAX_RATIO * 100}
          valueNow={Math.round(ratio * 100)}
          at={(at, separator) => ratioAt(at, separator, orientation)}
          step={(key, current) =>
            clampFileSplitRatio(
              key === "Home"
                ? FILE_SPLIT_MIN_RATIO
                : key === "End"
                  ? FILE_SPLIT_MAX_RATIO
                  : current +
                    (key === "ArrowLeft" || key === "ArrowUp" ? -0.05 : 0.05),
            )
          }
          onChange={setDragRatio}
          onCommit={(value) => {
            setDragRatio(null);
            split.setRatio(value);
          }}
          onReset={() => {
            setDragRatio(null);
            split.setRatio(DEFAULT_FILE_SPLIT_RATIO);
          }}
        />
      ) : null}
      {open ? (
        <div
          className={`file-split-pane is-secondary ${
            state.focus === "secondary" ? "is-focused" : ""
          } ${compact && shown !== "secondary" ? "is-hidden" : ""}`}
          role="region"
          aria-label={`Split: ${fileName(state.path)}`}
          tabIndex={-1}
          {...paneEvents("secondary")}
        >
          {compact ? null : (
            <div className="file-split-bar">
              <span className="file-split-bar-name" title={state.path ?? ""}>
                {fileName(state.path)}
              </span>
              <button
                type="button"
                className="file-split-action"
                title="Swap the sides (:swap)"
                aria-label="Swap the sides"
                onClick={split.swap}
              >
                <ArrowLeftRight size={13} aria-hidden="true" />
              </button>
              <button
                type="button"
                className="file-split-action"
                title={
                  orientation === "columns"
                    ? "Split into rows (:split)"
                    : "Split into columns (:vsplit)"
                }
                aria-label={
                  orientation === "columns"
                    ? "Split into rows"
                    : "Split into columns"
                }
                onClick={() =>
                  split.setOrientation(
                    orientation === "columns" ? "rows" : "columns",
                  )
                }
              >
                {orientation === "columns" ? (
                  <Rows2 size={13} aria-hidden="true" />
                ) : (
                  <Columns2 size={13} aria-hidden="true" />
                )}
              </button>
              <button
                type="button"
                className="file-split-action"
                title={`Close this side (:q, :unsplit${
                  splitKeys ? `, ${splitKeys}` : ""
                })${otherKeys ? `; ${otherKeys} focuses the other side` : ""}`}
                aria-label="Close this side"
                onClick={() => split.close("secondary")}
              >
                <X size={13} aria-hidden="true" />
              </button>
            </div>
          )}
          <InspectorHeaderSlotContext.Provider value={null}>
            {state.path ? (
              <FilePreviewContent
                entry={fileSplitEntry(state.path)}
                preview={secondary.preview}
                loading={secondary.loading}
                error={secondary.error}
                fragment={state.fragment}
                line={state.line}
                placeScope={placeScope ? `${placeScope}:split` : undefined}
                onOpenFile={openFrom("secondary")}
                onOpenFileBeside={(path, fragment) =>
                  split.openOther(path, fragment, "secondary")
                }
                onRefresh={secondary.refresh}
                split={{ open: true }}
                {...previewProps}
              />
            ) : (
              <div className="file-split-empty">
                <Columns2 size={20} aria-hidden="true" />
                <p>Drop a file here from the tree.</p>
                <p>
                  Or choose <b>Open beside</b> on a file in the tree, or
                  Ctrl/Cmd-click a link.
                </p>
              </div>
            )}
          </InspectorHeaderSlotContext.Provider>
        </div>
      ) : null}
    </div>
  );
}

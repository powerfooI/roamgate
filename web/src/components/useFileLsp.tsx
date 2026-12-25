/*
 * A file's language server, for the Files viewer and the review's diff:
 * its state in the header (started when a code file shows, polled while
 * it starts or indexes, never in the way), the handlers of the view's keys
 * and hover (lspCodeMirror in the viewer, useReviewLsp in the diff), the
 * `:def`, `:refs`, `:symbol` and `:hover` commands, and the list of
 * references, definitions or symbols beside the file. The view gives its
 * cursor and hover as an LspEditor.
 */

import { shortcutLabel } from "../shortcutPreferences";
import {
  type MutableRefObject,
  type ReactNode,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { EditorView } from "@codemirror/view";
import { BookOpen, X } from "lucide-react";
import type { InspectorCommand } from "../inspectorCommands";
import {
  type DefinitionKind,
  type LspFile,
  type LspHover,
  type LspPosition,
  hasLanguageServer,
  isNotKnown,
  locationLabel,
  type LspLocation,
  type LspStatus,
  type LspSymbol,
  lspDefinition,
  lspHover,
  lspReferences,
  lspStatus,
  lspSymbols,
  statusDetails,
  statusLabel,
  statusSettling,
} from "../lsp";
import { store } from "../store";
import type { LspEditorHandlers } from "./lspHover";
import "./useFileLsp.css";

/** How often a starting or indexing server's state is read again. */
export const LSP_STATUS_POLL_MS = 1500;

type Caller = {
  call: (method: string, params?: Record<string, unknown>) => Promise<unknown>;
};

export type LspPanel =
  | {
      kind: "references" | "definitions";
      title: string;
      items: LspLocation[];
    }
  | {
      kind: "symbols";
      query: string;
      items: LspSymbol[];
      loading: boolean;
      error?: string;
    };

/**
 * Another file than the hook's (the review's line under the mouse, in
 * another file of its diff): its path, and its repository when not the
 * checkout.
 */
export type LspOtherFile = Omit<LspFile, "workspaceId">;

/**
 * The calls on a file of the same workspace, whatever the hook's file's
 * server state (the review asks on the line clicked, in any of its files).
 */
export type LspActions = {
  /** Rejected as the server refuses (a place not known to it). */
  hover: (at: LspPosition, file?: LspOtherFile) => Promise<LspHover | null>;
  definition: (
    at: LspPosition,
    how: { split: boolean; kind?: DefinitionKind },
    file?: LspOtherFile,
  ) => void;
  references: (at: LspPosition, file?: LspOtherFile) => void;
};

export type FileLsp = {
  /** The source view's handlers; null when the file has no server. */
  handlers: LspEditorHandlers | null;
  /** The calls, on this file or another; null without a workspace. */
  actions: LspActions | null;
  commands: InspectorCommand[];
  status: LspStatus | null;
  chip: ReactNode;
  panel: ReactNode;
};

/** What the view gives: its cursor, its hover at the cursor, its focus. */
export type LspEditor = {
  /**
   * The cursor as LSP counts; a string says why there is none to ask at
   * (a review's line the server does not have), null: no cursor.
   */
  cursor: () => LspPosition | string | null;
  /** Shows the hover at the cursor; false when there is none. */
  hoverAtCursor: (handlers: LspEditorHandlers) => Promise<boolean>;
  focus: () => void;
};

const NOTICE_MS = 3000;

function notice(message: string) {
  store.notify({ kind: "info", message, autoDismissMs: NOTICE_MS });
}

/** The cursor of a CodeMirror view, as LSP counts. */
function cursorOf(view: EditorView | null): LspPosition | null {
  if (!view) return null;
  const head = view.state.selection.main.head;
  const line = view.state.doc.lineAt(head);
  return { line: line.number - 1, character: head - line.from };
}

/** The Files viewer's source view (CodeMirror) as the hook's editor. */
export function codeMirrorLspEditor(
  editorViewRef: MutableRefObject<EditorView | null>,
): LspEditor {
  return {
    cursor: () => cursorOf(editorViewRef.current),
    hoverAtCursor: (handlers) => {
      const view = editorViewRef.current;
      if (!view) return Promise.resolve(false);
      return import("./lspCodeMirror").then(({ hoverAtCursor }) =>
        hoverAtCursor(view, handlers),
      );
    },
    focus: () => editorViewRef.current?.focus(),
  };
}

export function useFileLsp({
  client,
  workspaceId,
  root,
  path,
  enabled,
  editor,
  openAt,
  canOpenBeside = false,
  versionNote,
  head = false,
}: {
  client: Caller;
  workspaceId: string | undefined;
  /** The repository the file is of, when not the workspace's checkout. */
  root?: string;
  /** The file as file.read reads it (relative to `root` when given). */
  path: string;
  /** A source view of a file of the workspace is shown. */
  enabled: boolean;
  editor: LspEditor;
  /**
   * Opens a location in the viewer, after the place shown, kept at
   * `from` (the cursor), so Back returns there.
   */
  openAt: (
    location: LspLocation,
    from: LspPosition | null,
    beside?: boolean,
  ) => void;
  /** The view is split: a definition can open on the other side. */
  canOpenBeside?: boolean;
  /**
   * The version shown is not the working tree's (a review's): what the
   * server answers is the working tree's, said so.
   */
  versionNote?: string;
  /** Ask the checkout's HEAD with the state (the review compares it). */
  head?: boolean;
}): FileLsp {
  const active = enabled && !!workspaceId && hasLanguageServer(path);
  /** The hook's file, or another of the workspace. */
  const file = (other?: LspOtherFile): LspFile => {
    const at = other ?? { path, root };
    return {
      workspaceId: workspaceId ?? "",
      path: at.path,
      ...(at.root ? { root: at.root } : {}),
    };
  };
  const [status, setStatus] = useState<LspStatus | null>(null);
  const [panel, setPanel] = useState<LspPanel | null>(null);
  const symbolInput = useRef<HTMLInputElement | null>(null);

  // The server for the file: started as it opens, its state read again
  // while it starts or indexes.
  useEffect(() => {
    setStatus(null);
    if (!active || !workspaceId) return;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const read = (start: boolean) => {
      lspStatus(
        client,
        { workspaceId, path, ...(root ? { root } : {}) },
        start,
        start && head,
      )
        .then((next) => {
          if (cancelled) return;
          // The HEAD read with the first answer stays.
          setStatus((was) =>
            next.head || !was?.head ? next : { ...next, head: was.head },
          );
          if (statusSettling(next))
            timer = setTimeout(() => read(false), LSP_STATUS_POLL_MS);
        })
        .catch(() => {
          // A server without lsp.* (older node): no state, nothing asked.
          if (!cancelled) setStatus({ state: "unavailable" });
        });
    };
    read(true);
    return () => {
      cancelled = true;
      if (timer) clearTimeout(timer);
    };
  }, [active, client, workspaceId, root, path, head]);

  // Another file: its own lists.
  useEffect(() => {
    setPanel((open) => (open?.kind === "symbols" ? open : null));
  }, [path]);

  const usable =
    active &&
    !!workspaceId &&
    status !== null &&
    status.state !== "unavailable";

  const failed = (what: string) => (error: unknown) =>
    notice(
      isNotKnown(error)
        ? "This place is not known to the language server: its file differs from what is shown here"
        : `${what}: ${error instanceof Error ? error.message : String(error)}`,
    );

  const definition = (
    at: LspPosition,
    how: { split: boolean; kind?: DefinitionKind },
    other?: LspOtherFile,
  ) => {
    if (!workspaceId) return;
    void lspDefinition(client, file(other), at, how.kind)
      .then((found) => {
        if (found.length === 0) notice("No definition found here");
        else if (found.length === 1) openAt(found[0]!, at, how.split);
        else
          setPanel({
            kind: "definitions",
            title: `${found.length} definitions`,
            items: found,
          });
      })
      .catch(failed("Definition"));
  };
  const references = (at: LspPosition, other?: LspOtherFile) => {
    if (!workspaceId) return;
    void lspReferences(client, file(other), at)
      .then((found) => {
        if (found.length === 0) notice("No references found here");
        else
          setPanel({
            kind: "references",
            title: `${found.length} reference${found.length === 1 ? "" : "s"}`,
            items: found,
          });
      })
      .catch(failed("References"));
  };
  const searchSymbols = (query: string) => {
    if (!workspaceId) return;
    setPanel({ kind: "symbols", query, items: [], loading: true });
    void lspSymbols(client, file(), query)
      .then((items) =>
        setPanel((open) =>
          open?.kind === "symbols" && open.query === query
            ? { kind: "symbols", query, items, loading: false }
            : open,
        ),
      )
      .catch((error: unknown) =>
        setPanel((open) =>
          open?.kind === "symbols" && open.query === query
            ? {
                kind: "symbols",
                query,
                items: [],
                loading: false,
                error: error instanceof Error ? error.message : String(error),
              }
            : open,
        ),
      );
  };

  const hover = (at: LspPosition, other?: LspOtherFile) =>
    lspHover(client, file(other), at);
  const handlersRef = useRef<LspEditorHandlers | null>(null);
  handlersRef.current = usable
    ? {
        hover: (at) => hover(at).catch(() => null),
        definition,
        references,
      }
    : null;
  const actions: LspActions | null = workspaceId
    ? {
        hover,
        definition,
        references,
      }
    : null;

  // Symbol search as one types, a moment after the last key.
  const symbolTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (symbolTimer.current) clearTimeout(symbolTimer.current);
    },
    [],
  );

  const atCursor = (run: (at: LspPosition) => void) => () => {
    const at = editor.cursor();
    if (at && typeof at !== "string") run(at);
    else notice(at || "Put the cursor on a name in the source first");
  };

  const commands: InspectorCommand[] = usable
    ? [
        {
          name: "def",
          aliases: ["definition"],
          description: `go to the definition under the cursor (gd, ${shortcutLabel("files.definition")}, Ctrl/Cmd-click)`,
          run: atCursor((at) => definition(at, { split: false })),
        },
        ...(canOpenBeside
          ? [
              {
                name: "vdef",
                description: `the definition under the cursor on the split's other side (Ctrl/Cmd+Alt-click, ${shortcutLabel("files.definitionBeside")})`,
                run: atCursor((at) => definition(at, { split: true })),
              },
            ]
          : []),
        {
          name: "refs",
          aliases: ["references"],
          description: `list the references to the name under the cursor (gr, ${shortcutLabel("files.references")})`,
          run: atCursor(references),
        },
        {
          name: "symbol",
          aliases: ["sym"],
          usage: "[name]",
          description: `search the project's symbols (${shortcutLabel("files.symbols")})`,
          run: (argument) => {
            searchSymbols(argument);
            requestAnimationFrame(() => symbolInput.current?.focus());
          },
        },
        {
          name: "hover",
          description: `the type and docs of the name under the cursor (K, ${shortcutLabel("files.hover")})`,
          run: () => {
            const handlers = handlersRef.current;
            if (!handlers) return;
            void editor.hoverAtCursor(handlers).then((shown) => {
              if (!shown) notice("Nothing to show here");
            });
          },
        },
      ]
    : [];

  // The same node while the state is: a diff's file header is drawn
  // again only as it changes.
  const chip = useMemo(
    () =>
      active && status && status.state !== "unavailable" ? (
        <span
          className={`file-preview-lsp-status is-${status.state}`}
          role="status"
          title={[statusDetails(status), versionNote]
            .filter(Boolean)
            .join("\n")}
          data-overflow-priority="6"
        >
          <BookOpen size={12} aria-hidden="true" />
          <span>{statusLabel(status)}</span>
          {versionNote ? (
            <span className="file-preview-lsp-version">
              definitions from the working tree
            </span>
          ) : null}
        </span>
      ) : null,
    [active, status, versionNote],
  );

  const cursorNow = () => {
    const at = editor.cursor();
    return at && typeof at !== "string" ? at : null;
  };
  const open = (location: LspLocation) => openAt(location, cursorNow());
  const panelNode = panel ? (
    <aside
      className="file-preview-lsp-panel"
      aria-label={panel.kind === "symbols" ? "Symbols" : `${panel.kind} list`}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.stopPropagation();
          setPanel(null);
          editor.focus();
        }
      }}
    >
      <header className="file-preview-lsp-panel-header">
        <span>
          {panel.kind === "symbols"
            ? "Symbols"
            : panel.kind === "references"
              ? `References: ${panel.title}`
              : `Definitions: ${panel.title}`}
        </span>
        <button
          type="button"
          className="file-preview-refresh"
          aria-label="Close the list"
          title="Close (Esc)"
          onClick={() => setPanel(null)}
        >
          <X size={13} aria-hidden="true" />
        </button>
      </header>
      {versionNote ? (
        <p className="file-preview-lsp-note" role="note">
          Definitions from the working tree: {versionNote}
        </p>
      ) : null}
      {panel.kind === "symbols" ? (
        <input
          ref={symbolInput}
          className="file-preview-lsp-search"
          type="search"
          aria-label="Search symbols"
          placeholder="Search the project's symbols"
          defaultValue={panel.query}
          onChange={(event) => {
            const query = event.currentTarget.value;
            if (symbolTimer.current) clearTimeout(symbolTimer.current);
            symbolTimer.current = setTimeout(() => searchSymbols(query), 250);
          }}
          onKeyDown={(event) => {
            if (event.key === "Enter" && panel.items[0]) {
              event.preventDefault();
              open(panel.items[0]);
            }
          }}
        />
      ) : null}
      <ul className="file-preview-lsp-list">
        {panel.kind === "symbols" && panel.loading ? (
          <li className="file-preview-lsp-empty">Searching...</li>
        ) : null}
        {panel.kind === "symbols" && panel.error ? (
          <li className="file-preview-lsp-empty">{panel.error}</li>
        ) : null}
        {panel.kind === "symbols" &&
        !panel.loading &&
        !panel.error &&
        panel.items.length === 0 ? (
          <li className="file-preview-lsp-empty">
            {panel.query ? "No symbols match." : "Type to search."}
          </li>
        ) : null}
        {panel.items.map((item, index) => (
          <li key={`${item.path}:${item.line}:${item.character}:${index}`}>
            <button
              type="button"
              className="file-preview-lsp-item"
              onClick={(event) =>
                openAt(
                  item,
                  cursorNow(),
                  canOpenBeside &&
                    (event.altKey || event.ctrlKey || event.metaKey),
                )
              }
              title={item.inside ? undefined : "outside the checkout"}
            >
              {"name" in item ? (
                <span className="file-preview-lsp-symbol">
                  <span className="file-preview-lsp-kind">
                    {(item as LspSymbol).kind}
                  </span>{" "}
                  {(item as LspSymbol).name}
                  {(item as LspSymbol).container ? (
                    <span className="file-preview-lsp-container">
                      {" "}
                      {(item as LspSymbol).container}
                    </span>
                  ) : null}
                </span>
              ) : null}
              <span className="file-preview-lsp-where">
                {locationLabel(item)}
              </span>
              {item.text ? (
                <code className="file-preview-lsp-text">{item.text}</code>
              ) : null}
            </button>
          </li>
        ))}
      </ul>
    </aside>
  ) : null;

  return {
    handlers: handlersRef.current,
    actions,
    commands,
    status,
    chip,
    panel: panelNode,
  };
}

/** The handlers of the hook's latest render, for the editor's extension. */
export function useLatest<T>(value: T): MutableRefObject<T> {
  const ref = useRef(value);
  ref.current = value;
  return ref;
}

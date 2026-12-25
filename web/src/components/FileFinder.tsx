import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { ConnectionClient } from "../api";
import {
  type FinderOpen,
  type FinderRow,
  finderKey,
  rankFiles,
} from "../fileFinder";
import type { FileSearchResponse } from "../types";
import { connectionClientScopeKey } from "../useConnectionClient";
import { SearchHighlight } from "./SearchHighlight";
import "./FileFinder.css";

/*
 * The Files viewer's fuzzy finder over the checkout's files (`<leader>e`,
 * `:findfile`, Ctrl+P), and its switcher among the open files
 * (`<leader>b`, `:buffers`): a box over the viewer, as the shortcut help.
 */

/** A checkout's paths, kept a little to open the finder at once. */
const pathsCache = new Map<string, { at: number; paths: string[] }>();
const PATHS_FRESH_MS = 30_000;

/** Every file of the checkout (`file.search` paths: git ls-files). */
export function useCheckoutPaths(
  client: ConnectionClient,
  workspaceId: string | undefined,
  enabled: boolean,
): { paths: string[]; loading: boolean; error: string | null } {
  const key = workspaceId ? connectionClientScopeKey(client, workspaceId) : "";
  const cached = key ? pathsCache.get(key) : undefined;
  const [state, setState] = useState<{
    key: string;
    paths: string[];
    loading: boolean;
    error: string | null;
  }>(() => ({
    key,
    paths: cached?.paths ?? [],
    loading: !cached,
    error: null,
  }));
  useEffect(() => {
    if (!enabled || !workspaceId) return;
    const known = pathsCache.get(key);
    if (known)
      setState({ key, paths: known.paths, loading: false, error: null });
    if (known && Date.now() - known.at < PATHS_FRESH_MS) return;
    if (!known) setState({ key, paths: [], loading: true, error: null });
    let cancelled = false;
    void client
      .call("file.search", {
        workspace_id: workspaceId,
        mode: "paths",
        query: "",
      })
      .then((response) => {
        if (cancelled) return;
        const paths = (response as FileSearchResponse).results.map(
          (result) => result.path,
        );
        pathsCache.set(key, { at: Date.now(), paths });
        setState({ key, paths, loading: false, error: null });
      })
      .catch((error) => {
        if (cancelled) return;
        setState((current) => ({
          ...current,
          key,
          loading: false,
          error: (error as Error).message,
        }));
      });
    return () => {
      cancelled = true;
    };
  }, [client, enabled, key, workspaceId]);
  return state.key === key
    ? state
    : { paths: cached?.paths ?? [], loading: !cached, error: null };
}

/** The finder's row: the name, then its folder, matched letters marked. */
function FinderRowLabel({ row }: { row: FinderRow }) {
  const offset = row.directory ? row.directory.length + 1 : 0;
  const name = row.positions
    .filter((at) => at >= offset)
    .map((at) => at - offset);
  const directory = row.positions.filter((at) => at < row.directory.length);
  return (
    <>
      <span className="file-finder-name">
        <SearchHighlight text={row.name} positions={name} />
      </span>
      {row.directory ? (
        <span className="file-finder-directory">
          <SearchHighlight text={row.directory} positions={directory} />
        </span>
      ) : null}
    </>
  );
}

export function FileFinder({
  title,
  paths,
  first,
  loading = false,
  error = null,
  onOpen,
  onClose,
}: {
  title: string;
  /** The paths to choose from. */
  paths: readonly string[];
  /** The open and recent files, most recent first. */
  first: readonly string[];
  loading?: boolean;
  error?: string | null;
  onOpen: (path: string, where: FinderOpen) => void;
  onClose: () => void;
}) {
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState(0);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const listRef = useRef<HTMLUListElement | null>(null);
  const rows = useMemo(
    () => rankFiles(paths, query, first),
    [paths, query, first],
  );
  const at = Math.min(selected, Math.max(rows.length - 1, 0));
  useLayoutEffect(() => {
    inputRef.current?.focus({ preventScroll: true });
  }, []);
  useEffect(() => {
    listRef.current
      ?.querySelector<HTMLElement>(`[data-finder-index="${at}"]`)
      ?.scrollIntoView?.({ block: "nearest" });
  }, [at]);
  const open = (index: number, where: FinderOpen) => {
    const row = rows[index];
    if (!row) return;
    onOpen(row.path, where);
  };
  return (
    <div
      className="file-finder"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        className="file-finder-panel"
        role="dialog"
        aria-modal="true"
        aria-label={title}
      >
        <input
          ref={inputRef}
          className="file-finder-input"
          type="text"
          role="combobox"
          aria-expanded="true"
          aria-controls="file-finder-list"
          aria-activedescendant={rows[at] ? `file-finder-row-${at}` : undefined}
          aria-label={title}
          placeholder={`${title}...`}
          data-dictation="off"
          autoComplete="off"
          spellCheck={false}
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setSelected(0);
          }}
          onKeyDown={(event) => {
            const action = finderKey(event.nativeEvent);
            if (!action) return;
            event.preventDefault();
            event.stopPropagation();
            if (action === "close") onClose();
            else if ("open" in action) open(at, action.open);
            else if (action.move === "first") setSelected(0);
            else if (action.move === "last")
              setSelected(Math.max(rows.length - 1, 0));
            else
              setSelected(
                Math.min(
                  Math.max(at + action.move, 0),
                  Math.max(rows.length - 1, 0),
                ),
              );
          }}
        />
        <ul
          ref={listRef}
          id="file-finder-list"
          className="file-finder-list"
          role="listbox"
          aria-label={title}
        >
          {rows.map((row, index) => (
            <li
              key={row.path}
              id={`file-finder-row-${index}`}
              role="option"
              aria-selected={index === at}
              data-finder-index={index}
              data-path={row.path}
              className={`file-finder-row${index === at ? " is-selected" : ""}${
                row.open ? " is-open" : ""
              }`}
              onMouseMove={() => {
                if (index !== at) setSelected(index);
              }}
              onMouseDown={(event) => event.preventDefault()}
              onClick={(event) =>
                open(index, event.ctrlKey || event.metaKey ? "columns" : "here")
              }
            >
              <FinderRowLabel row={row} />
            </li>
          ))}
          {!rows.length ? (
            <li className="file-finder-empty" role="presentation">
              {error
                ? `Can't list the files: ${error}`
                : loading
                  ? "Listing the files..."
                  : query
                    ? "No file matches."
                    : "No file."}
            </li>
          ) : null}
        </ul>
        <p className="file-finder-foot">
          <kbd>Enter</kbd> open <kbd>Ctrl</kbd>+<kbd>V</kbd> beside{" "}
          <kbd>Ctrl</kbd>+<kbd>S</kbd> under <kbd>Ctrl</kbd>+<kbd>N</kbd>/
          <kbd>P</kbd> move <kbd>Esc</kbd> close
          {loading && rows.length ? " | listing..." : ""}
        </p>
      </div>
    </div>
  );
}

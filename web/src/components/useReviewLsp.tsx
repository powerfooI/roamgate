/*
 * The review's language server: the Files viewer's (useFileLsp: its
 * state, commands, lists and handlers) on the review's diff. The cursor's
 * file is the hook's file; a line of the diff is asked at its place in the
 * file the server reads (diffRowPosition: the new side's line, with its
 * text, which the server checks), in the repository the diff is of.
 * Ctrl/Cmd-click and F12 / gd / gD / gy / gi go to the definition (in the
 * review when it shows that line, else in the Files viewer), Shift+F12 /
 * :refs list the references beside the diff, hovering a name (or Alt+H,
 * :hover) shows its hover, :symbol searches the project's symbols, and
 * Ctrl+O / Ctrl+I go back and forward through the jumps.
 */

import {
  type MutableRefObject,
  type ReactNode,
  type RefObject,
  useEffect,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import {
  fileViewerShortcutRows,
  LSP_REVIEW_VIM_KEYS,
  pressedFileViewerCommand,
} from "../fileViewerShortcuts";
import type { InspectorCommand } from "../inspectorCommands";
import {
  hasLanguageServer,
  isNotKnown,
  type LspHover,
  type LspLocation,
  type LspPosition,
} from "../lsp";
import { rowAt } from "../diffCursor";
import {
  canStep,
  type PreviewHistory,
  pushPlace,
  stepHistory,
} from "../previewHistory";
import {
  diffRowPosition,
  type ReviewLine,
  reviewHistoryPlace,
  reviewLineOf,
  reviewLspNote,
  wordUnder,
} from "../reviewLsp";
import {
  getShortcutSnapshot,
  shortcutLabel,
  shortcutMatches,
} from "../shortcutPreferences";
import type { GitDiffEntry, GitDiffFile } from "../types";
import type { ShortcutRow } from "./ShortcutHelp";
import { hoverElement, LSP_G_KEYS } from "./lspHover";
import {
  columnAtPoint,
  cursorLineCell,
  type DiffPoint,
  diffPointOf,
  spanRect,
} from "./reviewLspDom";
import type { DiffCursor } from "./useDiffCursor";
import { type LspEditor, useFileLsp } from "./useFileLsp";

type Caller = {
  call: (method: string, params?: Record<string, unknown>) => Promise<unknown>;
};

/** How long the pointer rests on a name before its hover is asked. */
export const REVIEW_HOVER_MS = 400;

export type ReviewLsp = {
  /** The server's state, for the header of the cursor's file (`chipKey`). */
  chip: ReactNode;
  chipKey: string | null;
  /** The list of references, definitions or symbols, beside the diff. */
  panel: ReactNode;
  /** The hover shown, over the diff. */
  hoverCard: ReactNode;
  /** `:def`, `:refs`, `:symbol`, `:hover`, `:back`, `:forward`. */
  commands: InspectorCommand[];
  /** gd, gD, gy, gi at the cursor; true when taken. */
  lspKey: (key: string) => boolean;
  /** F12, Shift+F12, Alt+H, Ctrl+O...: true when it ran. */
  onShortcut: (event: KeyboardEvent) => boolean;
  /** The rows of the review's shortcut list (`?`). */
  shortcutRows: readonly ShortcutRow[];
};

type ShownHover = {
  hover: LspHover;
  rect: { left: number; top: number; bottom: number };
  /** Asked by the pointer (hidden as it leaves), or by a key. */
  pointer: boolean;
};

const NO_ROWS: readonly ShortcutRow[] = [];

export function useReviewLsp({
  enabled,
  client,
  cursor,
  fileOf,
  entries,
  shown,
  sectionRef,
  openInFiles,
  notify,
}: {
  /** The review's cursor is on (the review in Changes). */
  enabled: boolean;
  client: Caller;
  cursor: DiffCursor;
  /** A section's file, as read. */
  fileOf: (key: string) => GitDiffFile | undefined;
  /** The files listed (a staged file with unstaged changes too). */
  entries: readonly GitDiffEntry[];
  /** The commit the diff's new side is, when known. */
  shown?: string | null;
  sectionRef: RefObject<HTMLElement | null>;
  /** A place outside the diff: in the Files viewer. */
  openInFiles: (location: LspLocation) => void;
  notify: (message: string) => void;
}): ReviewLsp {
  const cursorRef: MutableRefObject<DiffCursor> = useRef(cursor);
  cursorRef.current = cursor;
  const where = enabled ? cursor.where() : null;
  const file = where ? fileOf(where.key) : undefined;
  const path = file ? where!.path : "";
  const [hover, setHover] = useState<ShownHover | null>(null);
  const [head, setHead] = useState<string | undefined>(undefined);
  const history = useRef<PreviewHistory | null>(null);

  /** The cursor's line, as the jump list keeps it. */
  const here = (): ReviewLine | null => {
    const at = cursorRef.current.where();
    const line = at ? (at.side === "old" ? at.old : at.new) : null;
    return at && line ? { key: at.key, side: at.side, line } : null;
  };
  /** Gone from the cursor's line to another: Back comes to it. */
  const remember = (from: ReviewLine | null, to: ReviewLine) => {
    const start = from ?? to;
    let next: PreviewHistory = history.current ?? {
      places: [{ ...reviewHistoryPlace(start), scroll: 0 }],
      at: 0,
    };
    if (from) next = pushPlace(next, reviewHistoryPlace(from));
    history.current = pushPlace(next, reviewHistoryPlace(to));
  };
  /** Puts the cursor on a line of the review; false when it is not shown. */
  const goToLine = (to: ReviewLine, character = 0): boolean => {
    const model = cursorRef.current.model;
    const row = rowAt(
      model,
      to.key,
      to.line,
      to.side === "old" ? "deletions" : "additions",
    );
    if (row < 0) return false;
    cursorRef.current.place(row, character, true);
    return true;
  };
  /** Back (-1) or Forward (1) through the jumps. */
  const step = (direction: -1 | 1) => {
    const current = history.current;
    if (!current || !canStep(current, direction)) {
      notify(
        direction < 0 ? "No jump to go back to" : "No jump to go forward to",
      );
      return;
    }
    // Where the cursor is now is the place it comes back to.
    const now = here();
    const places = current.places.slice();
    if (now) places[current.at] = { ...reviewHistoryPlace(now), scroll: 0 };
    const moved = stepHistory({ ...current, places }, direction);
    if (!moved) return;
    history.current = moved.history;
    const to = reviewLineOf(moved.place);
    if (!to || !goToLine(to)) notify("That place is no longer in the diff");
  };

  /** A place a server answered: in the review when it shows that line. */
  const openAt = (location: LspLocation) => {
    const model = cursorRef.current.model;
    const line = location.line + 1;
    const section = location.inside
      ? model.files.find(
          (each) =>
            each.path === location.path &&
            rowAt(model, each.key, line, "additions") >= 0,
        )
      : undefined;
    if (section) {
      const to: ReviewLine = { key: section.key, side: "new", line };
      remember(here(), to);
      goToLine(to, location.character);
      return;
    }
    openInFiles(location);
  };

  /** The cursor's place in the server's file, or why there is none. */
  const cursorPlace = (): LspPosition | string | null => {
    const now = cursorRef.current;
    return diffRowPosition(now.model, now.rowIndex(), now.column());
  };
  const showHover = (
    found: LspHover,
    rect: DOMRect | null,
    pointer: boolean,
  ) => {
    if (!rect) return;
    setHover({
      hover: found,
      rect: { left: rect.left, top: rect.top, bottom: rect.bottom },
      pointer,
    });
  };
  const fileRef = useRef(file);
  fileRef.current = file;
  const editor: LspEditor = {
    cursor: cursorPlace,
    hoverAtCursor: async () => {
      const at = cursorPlace();
      if (typeof at === "string") {
        notify(at);
        return true;
      }
      const now = here();
      if (!at || !fileRef.current || !now) return false;
      let found: LspHover | null;
      try {
        found = (await actionsRef.current?.hover(at)) ?? null;
      } catch (error) {
        if (!isNotKnown(error)) return false;
        notify(
          "This place is not known to the language server: its file differs from what is shown here",
        );
        return true;
      }
      if (!found) return false;
      const cell = cursorLineCell(sectionRef.current, now.key);
      const word = wordUnder(at.text ?? "", at.character);
      const rect = cell
        ? word
          ? (spanRect(cell, word.start, word.end) ??
            cell.getBoundingClientRect())
          : cell.getBoundingClientRect()
        : null;
      showHover(found, rect, false);
      return true;
    },
    focus: () => sectionRef.current?.focus({ preventScroll: true }),
  };

  const kind = file?.kind;
  const versionNote = kind
    ? reviewLspNote({ kind, path, entries, shown, head })
    : undefined;
  const lsp = useFileLsp({
    client,
    workspaceId: file?.workspace_id,
    ...(file?.root ? { root: file.root } : {}),
    path,
    enabled: enabled && !!file,
    editor,
    openAt: (location) => openAt(location),
    versionNote,
    head: true,
  });
  const actionsRef = useRef(lsp.actions);
  actionsRef.current = lsp.actions;
  const statusHead = lsp.status?.head;
  useEffect(() => {
    if (statusHead) setHead(statusHead);
  }, [statusHead]);

  // ---- The pointer: hover a name, Ctrl/Cmd-click it ---------------------

  const modelRef = useRef(cursor.model);
  modelRef.current = cursor.model;
  const hoverRef = useRef(hover);
  hoverRef.current = hover;
  const leaving = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => {
    const section = sectionRef.current;
    if (!enabled || !section) return;
    let timer: ReturnType<typeof setTimeout> | null = null;
    let swallowClick = false;
    /** A point of the diff as the server's place, with its file. */
    const resolve = (point: DiffPoint, x: number, y: number) => {
      const target = fileOf(point.key);
      const model = modelRef.current;
      const row = rowAt(model, point.key, point.line, point.side);
      if (!target || row < 0) return null;
      const { path: rowPath, text } = model.rows[row]!;
      if (!hasLanguageServer(rowPath)) return null;
      const column = columnAtPoint(point.cell, x, y);
      if (column === null) return null;
      const word = wordUnder(text, column);
      if (!word) return null;
      return {
        row,
        column,
        word,
        at: diffRowPosition(model, row, column),
        file: {
          path: rowPath,
          ...(target.root ? { root: target.root } : {}),
        },
      };
    };
    const cancel = () => {
      if (timer) clearTimeout(timer);
      timer = null;
    };
    const onMove = (event: PointerEvent) => {
      cancel();
      if (leaving.current) {
        clearTimeout(leaving.current);
        leaving.current = null;
      }
      if (event.buttons) return;
      const point = diffPointOf(event);
      const shownNow = hoverRef.current;
      if (
        shownNow?.pointer &&
        !(
          event.clientY >= shownNow.rect.top &&
          event.clientY <= shownNow.rect.bottom
        )
      )
        setHover(null);
      if (!point) return;
      const { clientX: x, clientY: y } = event;
      timer = setTimeout(() => {
        const place = resolve(point, x, y);
        const actions = actionsRef.current;
        if (!place || !actions || typeof place.at !== "object" || !place.at)
          return;
        const at = place.at;
        void actions.hover(at, place.file).then(
          (found) => {
            if (!found || !point.cell.isConnected) return;
            showHover(
              found,
              spanRect(point.cell, place.word.start, place.word.end),
              true,
            );
          },
          () => {},
        );
      }, REVIEW_HOVER_MS);
    };
    const onLeave = () => {
      cancel();
      if (!hoverRef.current?.pointer) return;
      leaving.current = setTimeout(() => setHover(null), 300);
    };
    const onDown = (event: PointerEvent) => {
      setHover(null);
      if (event.button !== 0) return;
      if (!(event.ctrlKey || event.metaKey)) {
        // A plain click puts the cursor on the line (Pierre's click): at
        // the column clicked too, for the keys that ask at the cursor.
        if (event.shiftKey || event.altKey) return;
        const point = diffPointOf(event);
        if (!point) return;
        const row = rowAt(modelRef.current, point.key, point.line, point.side);
        const column = columnAtPoint(point.cell, event.clientX, event.clientY);
        if (row < 0 || column === null) return;
        setTimeout(() => {
          if (cursorRef.current.rowIndex() === row)
            cursorRef.current.place(row, column, false);
        }, 0);
        return;
      }
      const point = diffPointOf(event);
      if (!point) return;
      const place = resolve(point, event.clientX, event.clientY);
      const actions = actionsRef.current;
      if (!place || !actions) return;
      event.preventDefault();
      event.stopPropagation();
      swallowClick = true;
      cursorRef.current.place(place.row, place.word.start, false);
      if (typeof place.at === "string") notify(place.at);
      else if (place.at)
        actions.definition(place.at, { split: false }, place.file);
    };
    const onClick = (event: MouseEvent) => {
      if (!swallowClick) return;
      swallowClick = false;
      event.preventDefault();
      event.stopPropagation();
    };
    const onKey = (event: KeyboardEvent) => {
      if (!["Control", "Meta", "Alt", "Shift"].includes(event.key))
        setHover(null);
    };
    const onScroll = () => setHover(null);
    section.addEventListener("pointermove", onMove);
    section.addEventListener("pointerleave", onLeave);
    section.addEventListener("pointerdown", onDown, true);
    section.addEventListener("click", onClick, true);
    section.addEventListener("keydown", onKey, true);
    section.addEventListener("scroll", onScroll, true);
    return () => {
      cancel();
      section.removeEventListener("pointermove", onMove);
      section.removeEventListener("pointerleave", onLeave);
      section.removeEventListener("pointerdown", onDown, true);
      section.removeEventListener("click", onClick, true);
      section.removeEventListener("keydown", onKey, true);
      section.removeEventListener("scroll", onScroll, true);
    };
    // The callbacks read refs; the files' lookup follows the files read.
  }, [enabled, sectionRef, fileOf, notify]);

  // ---- Keys and commands ---------------------------------------------------

  const commands: InspectorCommand[] = enabled
    ? [
        ...lsp.commands,
        {
          name: "back",
          description: `back to where you jumped from (${shortcutLabel("files.back")})`,
          run: () => step(-1),
        },
        {
          name: "forward",
          description: `forward to where you jumped to (${shortcutLabel("files.forward")})`,
          run: () => step(1),
        },
      ]
    : [];
  const commandsRef = useRef(commands);
  commandsRef.current = commands;

  const lspKey = (key: string): boolean => {
    const kind = LSP_G_KEYS[key[1] ?? ""];
    if (!enabled || !kind || kind === "references") return false;
    const handlers = lsp.handlers;
    if (!handlers) {
      notify(
        path && hasLanguageServer(path)
          ? "The language server is not ready for this file"
          : "No language server for this file",
      );
      return true;
    }
    const at = cursorPlace();
    if (typeof at === "string") notify(at);
    else if (at) handlers.definition(at, { split: false, kind });
    return true;
  };

  const onShortcut = (event: KeyboardEvent): boolean => {
    if (!enabled) return false;
    const names = new Set(commandsRef.current.map((each) => each.name));
    const command = pressedFileViewerCommand(
      (id) => shortcutMatches(event, id),
      (name) => names.has(name),
    );
    const found = commandsRef.current.find((each) => each.name === command);
    if (!found) return false;
    found.run("", { say: notify, unknown: () => {} });
    return true;
  };

  const shortcutRows = enabled ? reviewLspShortcutRows() : NO_ROWS;

  const card = hover ? (
    <div
      className="lsp-hover-card"
      role="tooltip"
      style={
        hover.rect.bottom + 340 > window.innerHeight
          ? {
              left: hover.rect.left,
              bottom: window.innerHeight - hover.rect.top + 4,
            }
          : { left: hover.rect.left, top: hover.rect.bottom + 4 }
      }
      ref={(element) => {
        element?.replaceChildren(hoverElement(hover.hover));
      }}
      onPointerEnter={() => {
        if (leaving.current) clearTimeout(leaving.current);
        leaving.current = null;
      }}
      onPointerLeave={() => {
        if (hover.pointer) setHover(null);
      }}
    />
  ) : null;

  return {
    chip: lsp.chip,
    chipKey: file ? (where?.key ?? null) : null,
    panel: lsp.panel ? <div className="diff-lsp-panel">{lsp.panel}</div> : null,
    hoverCard: card ? createPortal(card, document.body) : null,
    commands,
    lspKey,
    onShortcut,
    shortcutRows,
  };
}

/**
 * The review's language server rows of its shortcut list: the viewer's
 * rebindable ones it runs, with their keys now, and its Vim-style keys.
 */
export function reviewLspShortcutRows(): ShortcutRow[] {
  const { preset, platform } = getShortcutSnapshot();
  const runs = new Set(["def", "refs", "hover", "symbol", "back", "forward"]);
  return [
    ...fileViewerShortcutRows(preset.bindings, platform, (command) =>
      runs.has(command),
    ).filter(
      ([, , , action]) =>
        action !== "files.split" && action !== "files.splitFocus",
    ),
    ...LSP_REVIEW_VIM_KEYS,
  ];
}

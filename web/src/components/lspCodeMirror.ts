/*
 * The file viewer's language server hover and Vim keys, as CodeMirror
 * extensions (loaded with the source view): hover tooltips, Ctrl/Cmd-click
 * to the definition (Alt with it: the other pane), and in Vim keys gd, gD,
 * gy, gr and K. The rebindable keys (F12, Shift+F12, Back and Forward...)
 * are the viewer's shortcuts (fileViewerShortcuts.ts), run as its
 * commands. Each editor's handlers are its own: nothing here is a global
 * Vim mapping, so other Vim editors keep their keys.
 */

import {
  Prec,
  StateEffect,
  StateField,
  type Extension,
} from "@codemirror/state";
import {
  EditorView,
  hoverTooltip,
  showTooltip,
  type Tooltip,
} from "@codemirror/view";
import { getCM, Vim } from "@replit/codemirror-vim";
import type { LspPosition } from "../lsp";
import { hoverElement, LSP_G_KEYS, type LspEditorHandlers } from "./lspHover";

export { hoverElement };

export type { LspEditorHandlers };

/** A document offset as an LSP position (UTF-16 columns, as JS counts). */
export function positionAt(view: EditorView, offset: number): LspPosition {
  const line = view.state.doc.lineAt(offset);
  return { line: line.number - 1, character: offset - line.from };
}

export function cursorPosition(view: EditorView): LspPosition {
  return positionAt(view, view.state.selection.main.head);
}

const showCursorHover = StateEffect.define<Tooltip | null>();

/** The hover asked from the keyboard (K, :hover), at the cursor. */
const cursorHover = StateField.define<Tooltip | null>({
  create: () => null,
  update(value, transaction) {
    for (const effect of transaction.effects)
      if (effect.is(showCursorHover)) return effect.value;
    return transaction.selection || transaction.docChanged ? null : value;
  },
  provide: (field) => showTooltip.from(field),
});

/** Shows the hover at the cursor; false when there is none. */
export async function hoverAtCursor(
  view: EditorView,
  handlers: LspEditorHandlers,
): Promise<boolean> {
  const head = view.state.selection.main.head;
  const hover = await handlers.hover(positionAt(view, head));
  if (!view.dom.isConnected || view.state.selection.main.head !== head)
    return false;
  view.dispatch({
    effects: showCursorHover.of(
      hover
        ? {
            pos: head,
            above: true,
            create: () => ({ dom: hoverElement(hover) }),
          }
        : null,
    ),
  });
  return !!hover;
}

/** What Vim holds for the editor: its mode and the keys typed so far. */
function vimState(view: EditorView) {
  const cm = getCM(view);
  const vim = cm?.state.vim as
    | {
        insertMode?: boolean;
        visualMode?: boolean;
        inputState?: { keyBuffer?: string[] };
      }
    | undefined;
  if (!cm || !vim) return null;
  return {
    normal: !vim.insertMode && !vim.visualMode,
    pending: (vim.inputState?.keyBuffer ?? []).join(""),
    clear: () => Vim.handleKey(cm, "<Esc>", "user"),
  };
}

const plain = (event: KeyboardEvent | MouseEvent) =>
  !event.ctrlKey && !event.metaKey && !event.altKey;

/**
 * The extensions for one editor. `handlers` is read at each use, so the
 * viewer's latest is always the one called.
 */
export function lspExtensions(
  handlers: () => LspEditorHandlers | null,
): Extension {
  const linkClass = "cm-lsp-link-mode";
  const setLinkMode = (view: EditorView, on: boolean) =>
    view.dom.classList.toggle(linkClass, on);
  return [
    cursorHover,
    hoverTooltip(
      async (view, pos) => {
        const current = handlers();
        if (!current) return null;
        const word = view.state.wordAt(pos);
        if (!word) return null;
        const hover = await current.hover(positionAt(view, pos));
        if (!hover) return null;
        return {
          pos: word.from,
          end: word.to,
          above: true,
          create: () => ({ dom: hoverElement(hover) }),
        };
      },
      { hoverTime: 400 },
    ),
    Prec.highest(
      EditorView.domEventHandlers({
        mousedown(event, view) {
          const current = handlers();
          if (!current || event.button !== 0) return false;
          if (!(event.ctrlKey || event.metaKey)) return false;
          const pos = view.posAtCoords({ x: event.clientX, y: event.clientY });
          if (pos === null) return false;
          event.preventDefault();
          view.dispatch({ selection: { anchor: pos } });
          current.definition(positionAt(view, pos), { split: event.altKey });
          return true;
        },
        keyup(event, view) {
          if (event.key === "Control" || event.key === "Meta")
            setLinkMode(view, false);
          return false;
        },
        blur(_event, view) {
          setLinkMode(view, false);
          return false;
        },
        keydown(event, view) {
          if (event.key === "Control" || event.key === "Meta") {
            setLinkMode(view, true);
            return false;
          }
          const current = handlers();
          if (!current) return false;
          const take = (run: () => void) => {
            event.preventDefault();
            event.stopPropagation();
            run();
            return true;
          };
          const at = () => cursorPosition(view);
          const vim = vimState(view);
          if (!vim?.normal || !plain(event)) return false;
          if (vim.pending === "" && event.key === "K")
            return take(() => void hoverAtCursor(view, current));
          if (vim.pending !== "g") return false;
          const kind = LSP_G_KEYS[event.key];
          if (!kind) return false;
          return take(() => {
            vim.clear();
            if (kind === "references") current.references(at());
            else current.definition(at(), { split: false, kind });
          });
        },
      }),
    ),
    EditorView.theme({
      [`&.${linkClass} .cm-content`]: { cursor: "pointer" },
    }),
  ];
}

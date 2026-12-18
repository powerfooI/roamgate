import type { ShortcutRow } from "./components/ShortcutHelp";
import type { VimAccess } from "./components/sourceThreads";
import {
  formatShortcut,
  type ShortcutBindings,
  type ShortcutId,
  type ShortcutPlatform,
} from "./shortcutBindings";
import { SHORTCUT_CATALOG } from "./shortcutCatalog";

/*
 * The Files viewer's shortcuts as data: each rebindable action is a `:`
 * command of the viewer (its file, its tabs, its tree), so a key, the
 * prompt and the shortcut list run the same thing. Pure: testable without
 * a DOM.
 */

/** A rebindable action and the `:` command it runs (with its argument). */
export type FileViewerShortcut = { id: ShortcutId; command: string };

export const FILE_VIEWER_SHORTCUTS: readonly FileViewerShortcut[] = [
  { id: "files.definition", command: "def" },
  { id: "files.definitionBeside", command: "vdef" },
  { id: "files.references", command: "refs" },
  { id: "files.hover", command: "hover" },
  { id: "files.symbols", command: "symbol" },
  { id: "files.back", command: "back" },
  { id: "files.forward", command: "forward" },
  { id: "files.find", command: "search" },
  { id: "files.finder", command: "findfile" },
  { id: "files.buffers", command: "buffers" },
  { id: "files.tree", command: "tree" },
  { id: "files.previousTab", command: "tabprevious" },
  { id: "files.nextTab", command: "tabnext" },
  { id: "files.closeTab", command: "q" },
  { id: "files.source", command: "togglesource" },
  { id: "files.review", command: "review" },
  { id: "files.reviewed", command: "reviewed" },
];

/** The command a shortcut runs, or null when it is none of the viewer's. */
export function fileViewerCommandOf(id: ShortcutId): string | null {
  return (
    FILE_VIEWER_SHORTCUTS.find((entry) => entry.id === id)?.command ?? null
  );
}

/**
 * The first of the viewer's shortcuts `matches` says was pressed whose
 * command the view has now (`has`): its command, else null.
 */
export function pressedFileViewerCommand(
  matches: (id: ShortcutId) => boolean,
  has: (command: string) => boolean,
): string | null {
  for (const { id, command } of FILE_VIEWER_SHORTCUTS)
    if (matches(id) && has(command)) return command;
  return null;
}

/** A binding as the shortcut list draws it: alternatives apart by spaces. */
export function bindingKeys(
  bindings: ShortcutBindings,
  id: ShortcutId,
  platform: ShortcutPlatform,
): string {
  return bindings[id].map((key) => formatShortcut(key, platform)).join(" ");
}

/**
 * The viewer's rebindable shortcuts as rows of the shortcut list: the
 * current keys, what they do, the command that runs them, and the action
 * (to change its keys there).
 */
export function fileViewerShortcutRows(
  bindings: ShortcutBindings,
  platform: ShortcutPlatform,
  has: (command: string) => boolean = () => true,
): ShortcutRow[] {
  const labels = new Map(SHORTCUT_CATALOG.map((item) => [item.id, item.label]));
  return [
    ...(["files.split", "files.splitFocus"] as const).map(
      (id): ShortcutRow => [
        bindingKeys(bindings, id, platform) || "Unassigned",
        labels.get(id) ?? id,
        false,
        id,
      ],
    ),
    ...FILE_VIEWER_SHORTCUTS.filter(({ command }) => has(command)).map(
      ({ id, command }): ShortcutRow => [
        bindingKeys(bindings, id, platform) || "Unassigned",
        labels.get(id) ?? id,
        `:${command}`,
        id,
      ],
    ),
  ];
}

/**
 * The viewer's Vim-style keys (its source with Vim keys on, its rendered
 * view): they follow Vim, so they are listed, not rebound.
 */
/** The language server's definition keys, the viewer's and the review's. */
const LSP_DEFINITION_KEYS: ShortcutRow = [
  "gd",
  "go to the definition (gD declaration, gy type, gi implementation)",
];

/**
 * The review's language server keys beside the viewer's rebindable ones:
 * its gd, gD, gy, gi; its gr reloads and its K moves up (Shift+F12 lists
 * the references, Alt+H shows the hover), and Ctrl/Cmd-click or a pointer
 * resting on a name work as in the viewer.
 */
export const LSP_REVIEW_VIM_KEYS: readonly ShortcutRow[] = [
  LSP_DEFINITION_KEYS,
  [
    "Ctrl/Cmd-click",
    "the definition of the name clicked; a name pointed at shows its type and docs",
    false,
  ],
];

export const FILE_VIEWER_VIM_KEYS: readonly ShortcutRow[] = [
  [":", "command line: every command, filtered as you type", false],
  [
    "Leader e",
    "find a file by fuzzy name (Leader: Space, changed in Preferences)",
    false,
  ],
  ["Leader b", "switch among the open files", false],
  ["?", "this list (:help WORD opens it filtered, :map to change keys)", false],
  LSP_DEFINITION_KEYS,
  ["gr", "list the references"],
  ["K", "the type and docs of the name at the cursor"],
  ["Ctrl-o", "back to where you jumped from", false],
  ["Ctrl-i", "forward to where you jumped to", false],
  ["o", "Review only: the file alone, no chrome (o or Esc brings it back)"],
  ["R", "read the file again (Changed on disk)"],
  ["c", "comment on the line or block, or answer its thread"],
  [
    "s",
    "comment with a suggestion of the line, selected lines or block (:suggest)",
  ],
  ["T", "the Comments panel"],
  [
    "n",
    "next comment thread (N previous); while a search is highlighted, its next match",
  ],
  ["gn", "next unresolved thread (gN previous)"],
  ["gH", "only the unresolved threads, or all again"],
  ["za", "fold or unfold the thread on the line"],
  ["g;", "the comment written last (:latest)"],
  ["gl", "the last message of the thread"],
  ["r", "resolve or reopen the thread on the line"],
  ["dd", "delete your lone comment on the line"],
  ["/", "search the file (n / N its matches until Esc)", false],
  ["j k", "line down / up (counts: 5j)", false],
  ["gg G", "first / last line (12G: line 12)", false],
  ["Ctrl-d Ctrl-u", "half a page down / up", false],
  ["Esc", "leave Review only, a panel or a prompt", false],
];

/**
 * `:` or `?` pressed in the source view where it opens the viewer's prompt
 * or its shortcut list: not while Vim types, waits for the rest of a
 * command (`f:`, `t?`, `d/`), or counts.
 */
export function sourcePromptKey(
  event: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey">,
  vim: Pick<VimAccess, "insertMode" | "pending" | "operator" | "count"> | null,
): ":" | "?" | null {
  if (event.key !== ":" && event.key !== "?") return null;
  if (event.ctrlKey || event.metaKey || event.altKey) return null;
  if (vim && (vim.insertMode || vim.pending || vim.operator || vim.count))
    return null;
  return event.key;
}

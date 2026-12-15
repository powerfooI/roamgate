import { expect, test } from "bun:test";
import {
  FILE_VIEWER_SHORTCUTS,
  FILE_VIEWER_VIM_KEYS,
  fileViewerCommandOf,
  fileViewerShortcutRows,
  pressedFileViewerCommand,
  sourcePromptKey,
} from "./fileViewerShortcuts";
import {
  defaultShortcutBindings,
  matchesShortcut,
  shortcutConflicts,
  shortcutScope,
  type ShortcutEvent,
  type ShortcutId,
} from "./shortcutBindings";
import { SHORTCUT_CATALOG } from "./shortcutCatalog";
import { INSPECTOR_COMMAND_WORDS } from "./inspectorCommands";

const key = (overrides: Partial<ShortcutEvent>): ShortcutEvent => ({
  key: "",
  ctrlKey: false,
  altKey: false,
  metaKey: false,
  shiftKey: false,
  ...overrides,
});

test("each viewer shortcut is an action of the catalog, with keys on every platform", () => {
  const catalog = new Set(SHORTCUT_CATALOG.map((item) => item.id));
  for (const platform of ["mac", "linux", "windows"] as const) {
    const bindings = defaultShortcutBindings(platform);
    for (const { id } of FILE_VIEWER_SHORTCUTS) {
      expect(catalog.has(id)).toBe(true);
      expect(bindings[id].length).toBeGreaterThan(0);
      // The viewer's keys answer with the preview's (Ctrl+F), not globally.
      expect(shortcutScope(id)).toBe("preview");
      expect(shortcutConflicts(id, bindings[id], bindings)).toEqual([]);
    }
  }
});

test("each viewer shortcut runs one `:` command", () => {
  // The frame's (tabs, tree) are the inspector's words.
  for (const word of ["tabnext", "tabprevious", "tree", "search"])
    expect(INSPECTOR_COMMAND_WORDS).toContain(word);
  const commands = FILE_VIEWER_SHORTCUTS.map((entry) => entry.command);
  expect(new Set(commands).size).toBe(commands.length);
  expect(fileViewerCommandOf("files.definition")).toBe("def");
  expect(fileViewerCommandOf("files.toggle")).toBeNull();
});

test("the keys pressed run their command, only where the view has it", () => {
  const bindings = defaultShortcutBindings("linux");
  const pressed = (event: ShortcutEvent, has: (word: string) => boolean) =>
    pressedFileViewerCommand(
      (id: ShortcutId) => matchesShortcut(event, id, bindings, "linux"),
      has,
    );
  const all = () => true;
  expect(pressed(key({ key: "F12" }), all)).toBe("def");
  expect(pressed(key({ key: "F12", shiftKey: true }), all)).toBe("refs");
  expect(pressed(key({ key: "F12", altKey: true }), all)).toBe("vdef");
  expect(pressed(key({ key: "o", code: "KeyO", ctrlKey: true }), all)).toBe(
    "back",
  );
  expect(
    pressed(
      key({ key: "]", code: "BracketRight", ctrlKey: true, altKey: true }),
      all,
    ),
  ).toBe("tabnext");
  expect(pressed(key({ key: "v", code: "KeyV", altKey: true }), all)).toBe(
    "reviewed",
  );
  // Without a language server, F12 is nobody's: the key goes on.
  expect(pressed(key({ key: "F12" }), (word) => word !== "def")).toBeNull();
  expect(pressed(key({ key: "x", code: "KeyX" }), all)).toBeNull();
});

test("the viewer's rows show the keys as bound now and change the action", () => {
  const bindings = defaultShortcutBindings("linux");
  bindings["files.definition"] = ["Alt+D"];
  const rows = fileViewerShortcutRows(bindings, "linux", (word) =>
    ["def", "refs"].includes(word),
  );
  const definition = rows.find((row) => row[3] === "files.definition");
  expect(definition?.slice(0, 3)).toEqual([
    "Alt+D",
    "Go to the definition of the name at the cursor",
    ":def",
  ]);
  // Not there now: not listed.
  expect(rows.some((row) => row[3] === "files.hover")).toBe(false);
  // The split's keys are the app's: listed, changed there, run by keys.
  expect(rows.find((row) => row[3] === "files.split")?.[2]).toBe(false);
  bindings["files.references"] = [];
  expect(
    fileViewerShortcutRows(bindings, "linux").find(
      (row) => row[3] === "files.references",
    )?.[0],
  ).toBe("Unassigned");
});

test("the Vim keys are listed, never rebound", () => {
  expect(FILE_VIEWER_VIM_KEYS.every((row) => row[3] === undefined)).toBe(true);
  expect(FILE_VIEWER_VIM_KEYS.map((row) => row[0])).toContain(":");
});

test("`:` and `?` in the source open the viewer's prompt and list, not mid-command", () => {
  const press = (key: string, init: Partial<KeyboardEvent> = {}) => ({
    key,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    ...init,
  });
  const vim = (
    state: Partial<Parameters<typeof sourcePromptKey>[1] & object>,
  ) => ({
    insertMode: false,
    pending: "",
    operator: null,
    count: false,
    ...state,
  });
  expect(sourcePromptKey(press(":"), vim({}))).toBe(":");
  expect(sourcePromptKey(press("?"), vim({}))).toBe("?");
  // Without Vim keys the source is read-only: both are the viewer's.
  expect(sourcePromptKey(press(":"), null)).toBe(":");
  // f: and t? wait for their character, d? for its motion, 3: counts.
  expect(sourcePromptKey(press(":"), vim({ pending: "f" }))).toBeNull();
  expect(sourcePromptKey(press("?"), vim({ operator: "d" }))).toBeNull();
  expect(sourcePromptKey(press(":"), vim({ count: true }))).toBeNull();
  expect(sourcePromptKey(press(":"), vim({ insertMode: true }))).toBeNull();
  expect(sourcePromptKey(press(":", { ctrlKey: true }), vim({}))).toBeNull();
  expect(sourcePromptKey(press("/"), vim({}))).toBeNull();
});

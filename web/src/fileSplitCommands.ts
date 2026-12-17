import type { InspectorCommand } from "./inspectorCommands";

/*
 * The Files view's split, Vim's way: `:split` and `:vsplit` open the file
 * shown (or the one named) on a second side, under it or beside it;
 * `:only` keeps the focused side, `:close` closes it. One table: each name
 * with the other words run as it, what Tab says of it, what it does and
 * whether it is there with one side only. Pure: testable without a DOM.
 */

export type FileSplitActions = {
  /** Rows (`:split`) or columns (`:vsplit`); `path` empty: the file shown. */
  split: (orientation: "rows" | "columns", path: string) => void;
  only: () => void;
  close: () => void;
  swap: () => void;
  /** Focuses the other side (`:wincmd w`, `h`, `l`, ...). */
  other: () => void;
};

type Row = {
  name: string;
  aliases: string[];
  description: string;
  /** Run with two sides only (else the words are other commands'). */
  open: boolean;
  run: (act: FileSplitActions, argument: string) => void;
};

const TABLE: Row[] = [
  {
    name: "split",
    aliases: ["sp"],
    description:
      "split in rows: the file shown, or FILE, under it (:sp FILE, Tab completes)",
    open: false,
    run: (act, argument) => act.split("rows", argument),
  },
  {
    name: "vsplit",
    aliases: ["vs"],
    description:
      "split in columns: the file shown, or FILE, beside it (:vs FILE, Tab completes)",
    open: false,
    run: (act, argument) => act.split("columns", argument),
  },
  {
    name: "only",
    aliases: ["on"],
    description: "keep the focused side only",
    open: true,
    run: (act) => act.only(),
  },
  {
    name: "close",
    aliases: ["clo"],
    description: "close the focused side",
    open: true,
    run: (act) => act.close(),
  },
  {
    name: "swap",
    aliases: [],
    description: "exchange the two sides' files",
    open: true,
    run: (act) => act.swap(),
  },
  {
    name: "wincmd",
    aliases: ["winc"],
    description: "focus the other side (:wincmd w)",
    open: true,
    run: (act) => act.other(),
  },
];

/** Every word of the split's commands (the source view's Vim `:` too). */
export const FILE_SPLIT_COMMAND_WORDS: readonly string[] = TABLE.flatMap(
  (row) => [row.name, ...row.aliases],
);

/**
 * The split's commands for the prompt: `:split` and `:vsplit` always,
 * the others while there are two sides. `complete` gives the file paths
 * for Tab after `:split` and `:vsplit`.
 */
export function fileSplitCommands(
  act: FileSplitActions,
  open: boolean,
  complete?: (typed: string) => readonly (readonly [string, string])[],
): InspectorCommand[] {
  return TABLE.filter((row) => open || !row.open).map((row) => ({
    name: row.name,
    ...(row.aliases.length ? { aliases: row.aliases } : {}),
    description: row.description,
    ...(row.open ? {} : { usage: "[file]" }),
    ...(complete && !row.open ? { complete } : {}),
    run: (argument) => row.run(act, argument),
  }));
}

/** A directory's entries, as the Files tree lists them. */
export type FilePathListing = readonly {
  name: string;
  type: string;
}[];

/**
 * The paths Tab completes for `typed`: the entries of its directory (the
 * part up to its last `/`) whose names start with the rest, directories
 * with a `/` after them. `list` gives a directory's entries when known;
 * undefined asks for them (`request`), for the next Tab.
 */
export function completeFilePath(
  typed: string,
  list: (directory: string) => FilePathListing | undefined,
  request?: (directory: string) => void,
): [string, string][] {
  const slash = typed.lastIndexOf("/");
  const directory = slash < 0 ? "" : typed.slice(0, slash);
  const prefix = slash < 0 ? "" : typed.slice(0, slash + 1);
  const start = typed.slice(slash + 1);
  const entries = list(directory);
  if (!entries) {
    request?.(directory);
    return [];
  }
  return entries
    .filter(
      (entry) =>
        entry.name.startsWith(start) &&
        (start.startsWith(".") || !entry.name.startsWith(".")),
    )
    .sort((left, right) => {
      const leftDirectory = left.type === "directory" ? 0 : 1;
      const rightDirectory = right.type === "directory" ? 0 : 1;
      return (
        leftDirectory - rightDirectory || left.name.localeCompare(right.name)
      );
    })
    .map((entry): [string, string] =>
      entry.type === "directory"
        ? [`${prefix}${entry.name}/`, "directory"]
        : [`${prefix}${entry.name}`, "file"],
    );
}

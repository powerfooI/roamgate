import { describe, expect, test } from "bun:test";
import { runInspectorCommand } from "./inspectorCommands";
import {
  completeFilePath,
  FILE_SPLIT_COMMAND_WORDS,
  type FileSplitActions,
  fileSplitCommands,
} from "./fileSplitCommands";

function recorder() {
  const ran: string[] = [];
  const act: FileSplitActions = {
    split: (orientation, path) =>
      ran.push(`${orientation}${path ? ` ${path}` : ""}`),
    only: () => ran.push("only"),
    close: () => ran.push("close"),
    swap: () => ran.push("swap"),
    other: () => ran.push("other"),
  };
  return { ran, act };
}

describe("the split's `:` commands", () => {
  test("split and vsplit, with their short words, open rows and columns", () => {
    const { ran, act } = recorder();
    const commands = fileSplitCommands(act, false);
    for (const input of ["split", "sp b.md", "vsplit", "vs docs/a.md"])
      expect(runInspectorCommand(commands, input)).toBeNull();
    expect(ran).toEqual(["rows", "rows b.md", "columns", "columns docs/a.md"]);
  });

  test("only, close, swap and wincmd are there with two sides only", () => {
    const { ran, act } = recorder();
    expect(
      runInspectorCommand(fileSplitCommands(act, false), "only"),
    ).toStartWith("Not a command here");
    const commands = fileSplitCommands(act, true);
    for (const input of ["only", "on", "close", "clo", "swap", "wincmd w"])
      runInspectorCommand(commands, input);
    expect(ran).toEqual(["only", "only", "close", "close", "swap", "other"]);
  });

  test("every word reaches the source view's Vim `:`", () => {
    expect(FILE_SPLIT_COMMAND_WORDS).toEqual([
      "split",
      "sp",
      "vsplit",
      "vs",
      "only",
      "on",
      "close",
      "clo",
      "swap",
      "wincmd",
      "winc",
    ]);
  });
});

describe("a path's completion", () => {
  const tree: Record<string, { name: string; type: string }[]> = {
    "": [
      { name: "src", type: "directory" },
      { name: "README.md", type: "file" },
      { name: ".env", type: "file" },
      { name: "docs", type: "directory" },
    ],
    src: [
      { name: "main.ts", type: "file" },
      { name: "lib", type: "directory" },
    ],
  };
  const list = (directory: string) => tree[directory];

  test("lists a directory's entries, directories first, hidden ones on `.`", () => {
    expect(completeFilePath("", list)).toEqual([
      ["docs/", "directory"],
      ["src/", "directory"],
      ["README.md", "file"],
    ]);
    expect(completeFilePath(".", list)).toEqual([[".env", "file"]]);
    expect(completeFilePath("src/m", list)).toEqual([["src/main.ts", "file"]]);
  });

  test("asks for a directory not listed yet", () => {
    const asked: string[] = [];
    expect(completeFilePath("docs/x", list, (d) => asked.push(d))).toEqual([]);
    expect(asked).toEqual(["docs"]);
  });
});

import { expect, test } from "bun:test";
import {
  fileLinesOf,
  suggestedLines,
  suggestionBlock,
} from "./reviewSuggestion";
import { withoutUnchangedSuggestions } from "./reviewSave";

test("a one-line suggestion replaces the line it is on", () => {
  expect(suggestionBlock("    let a = 1;")).toBe(
    "```suggestion:-0+0\n    let a = 1;\n```\n",
  );
});

test("a suggestion of several lines counts back from the last one", () => {
  expect(suggestionBlock("    x * 2\n}")).toBe(
    "```suggestion:-1+0\n    x * 2\n}\n```\n",
  );
  expect(suggestionBlock("a\nb\nc")).toMatch(/^```suggestion:-2\+0\n/);
});

test("a file's lines by number, CRLF read as LF", () => {
  const lines = fileLinesOf("one\r\ntwo\nthree");
  expect([...lines]).toEqual([
    [1, "one"],
    [2, "two"],
    [3, "three"],
  ]);
});

test("the lines of a range, or nothing when it runs past the end", () => {
  const lines = fileLinesOf("a\nb\nc");
  expect(suggestedLines(lines, 2)).toBe("b");
  expect(suggestedLines(lines, 1, 3)).toBe("a\nb\nc");
  expect(suggestedLines(lines, 3, 4)).toBeUndefined();
});

test("a suggestion left as its lines read is empty; an edited one stays", () => {
  const lines = "    x * 2\n}";
  const block = suggestionBlock(lines);
  expect(withoutUnchangedSuggestions(block, lines)).toBe("");
  expect(withoutUnchangedSuggestions(`Why?\n${block}`, lines)).toBe("Why?");
  const edited = suggestionBlock("    x << 1\n}");
  expect(withoutUnchangedSuggestions(edited, lines)).toBe(edited.trim());
});

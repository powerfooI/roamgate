import { expect, test } from "bun:test";
import {
  fileLinesOf,
  suggestedLines,
  suggestionBlock,
  suggestionFor,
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

test("a suggestion of lines after the thread's line counts them after it", () => {
  expect(suggestionBlock("a\nb\nc\nd", 1)).toBe(
    "```suggestion:-2+1\na\nb\nc\nd\n```\n",
  );
});

test("a rendered part's suggestion takes the part's whole lines around the comment's", () => {
  const lines = fileLinesOf("# T\n\nOne\ntwo\nthree\n");
  // The comment's own lines alone.
  expect(suggestionFor(lines, { line: 3, endLine: 4 })).toBe(
    "```suggestion:-1+0\nOne\ntwo\n```\n",
  );
  // Words selected on line 4 of the paragraph of lines 3 to 5.
  expect(suggestionFor(lines, { line: 4 }, { line: 3, endLine: 5 })).toBe(
    "```suggestion:-1+1\nOne\ntwo\nthree\n```\n",
  );
  // A one-line part.
  expect(suggestionFor(lines, { line: 1 }, { line: 1 })).toBe(
    "```suggestion:-0+0\n# T\n```\n",
  );
  // Past the file's end: nothing to suggest.
  expect(suggestionFor(lines, { line: 9 })).toBeUndefined();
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

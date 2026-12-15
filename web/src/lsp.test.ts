import { expect, test } from "bun:test";
import {
  fragmentPosition,
  hasLanguageServer,
  hoverBlocks,
  inlineCode,
  locationFragment,
  locationLabel,
  statusDetails,
  statusLabel,
  statusSettling,
} from "./lsp";

test("only source files of a known language ask for a language server", () => {
  expect(hasLanguageServer("crates/a/src/lib.rs")).toBe(true);
  expect(hasLanguageServer("gst/gstpad.C")).toBe(true);
  expect(hasLanguageServer("web/src/App.tsx")).toBe(true);
  expect(hasLanguageServer("README.md")).toBe(false);
  expect(hasLanguageServer("Makefile")).toBe(false);
  expect(hasLanguageServer(".rs")).toBe(false);
  expect(hasLanguageServer("https://example.org/a.rs")).toBe(false);
});

test("a position is a line fragment, with its column past the first", () => {
  expect(locationFragment({ line: 0, character: 0 })).toBe("L1");
  expect(locationFragment({ line: 11, character: 4 })).toBe("L12C5");
  expect(fragmentPosition("L12C5")).toEqual({ line: 12, column: 5 });
  expect(fragmentPosition("#L3")).toEqual({ line: 3 });
  expect(fragmentPosition("L0")).toBeUndefined();
  expect(fragmentPosition("intro")).toBeUndefined();
  expect(fragmentPosition(undefined)).toBeUndefined();
  expect(
    locationLabel({
      path: "src/b.rs",
      line: 6,
      character: 0,
      end_line: 6,
      end_character: 3,
      inside: true,
    }),
  ).toBe("src/b.rs:7");
});

test("the state reads as the server and what it is doing", () => {
  const indexing = {
    state: "indexing" as const,
    server: "rust-analyzer",
    root: "",
    via: "lspmux" as const,
    progress: [{ title: "Indexing", message: "3/10", percentage: 30 }],
  };
  expect(statusLabel(indexing)).toBe("rust-analyzer: indexing 30%");
  expect(statusDetails(indexing)).toBe(
    "Indexing 3/10 30%\nproject: the checkout\nshared through lspmux",
  );
  expect(statusSettling(indexing)).toBe(true);
  expect(statusLabel({ state: "ready", server: "clangd" })).toBe("clangd");
  expect(statusSettling({ state: "ready", server: "clangd" })).toBe(false);
  expect(
    statusDetails({ state: "unavailable", reason: "no clangd on PATH" }),
  ).toBe("no clangd on PATH");
  expect(statusLabel({ state: "unavailable" })).toBe("no language server");
});

test("a hover's Markdown splits into code, headings and paragraphs", () => {
  expect(
    hoverBlocks({
      kind: "markdown",
      value:
        "```rust\npub fn start(root: &Path)\n```\n\n---\n# Errors\nStarts  \nthe `server`.\n\nMore.",
    }),
  ).toEqual([
    { kind: "code", language: "rust", text: "pub fn start(root: &Path)" },
    { kind: "heading", text: "Errors" },
    { kind: "text", text: "Starts\nthe `server`." },
    { kind: "text", text: "More." },
  ]);
  expect(hoverBlocks({ kind: "plaintext", value: " int x \n" })).toEqual([
    { kind: "text", text: "int x" },
  ]);
  expect(inlineCode("the `server` runs `here`")).toEqual([
    ["the ", false],
    ["server", true],
    [" runs ", false],
    ["here", true],
  ]);
});

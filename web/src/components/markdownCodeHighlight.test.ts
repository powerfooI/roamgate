import { describe, expect, test } from "bun:test";
import { fenceLanguage } from "./markdownCodeHighlight";
import { highlightSnippetTokens } from "./syntaxHighlighting";

describe("fenceLanguage", () => {
  test("the language a fence names, lowercased", () => {
    expect(fenceLanguage("language-rust")).toBe("rust");
    expect(fenceLanguage("language-C")).toBe("c");
    expect(fenceLanguage("other language-c++")).toBe("c++");
  });

  test("no language, plain text and diagrams stay as they are", () => {
    expect(fenceLanguage("")).toBeNull();
    expect(fenceLanguage("language-text")).toBeNull();
    expect(fenceLanguage("language-plaintext")).toBeNull();
    expect(fenceLanguage("language-mermaid")).toBeNull();
    expect(fenceLanguage("language-svg")).toBeNull();
  });
});

describe("fence aliases reach their grammar", () => {
  const keywordOf = async (code: string, language: string) =>
    (await highlightSnippetTokens(code, language))
      .filter((token) => token.className === "hljs-keyword")
      .map((token) => code.slice(token.from, token.to));

  test.each([
    ["rust", "fn main() {}", "fn"],
    ["rs", "fn main() {}", "fn"],
    ["c", "return 0;", "return"],
    ["c++", "return 0;", "return"],
    ["cpp", "return 0;", "return"],
    ["sh", "if true; then :; fi", "if"],
    ["bash", "if true; then :; fi", "if"],
    ["js", "const a = 1;", "const"],
    ["ts", "const a = 1;", "const"],
    ["py", "def f(): pass", "def"],
    ["python", "def f(): pass", "def"],
  ])("%s", async (language, code, keyword) => {
    expect(await keywordOf(code, language)).toContain(keyword);
  });

  test("yaml and unknown languages", async () => {
    expect(
      (await highlightSnippetTokens("a: 1", "yaml")).length,
    ).toBeGreaterThan(0);
    expect(await highlightSnippetTokens("a: 1", "no-such-language")).toEqual(
      [],
    );
  });
});

import { expect, test } from "bun:test";
import { inIsolatedChild } from "../testIsolated";

if (
  inIsolatedChild(
    import.meta.path,
    "rendered Markdown's fenced code in its colors, in an isolated DOM runtime",
    "ROAMGATE_MARKDOWN_CODE_DOM_TEST",
    30_000,
  )
) {
  const { JSDOM } = await import("jsdom");
  const dom = new JSDOM("<!doctype html><html><body></body></html>", {
    url: "http://localhost/",
    pretendToBeVisual: true,
  });
  const browser = dom.window;
  for (const [key, value] of Object.entries({
    window: browser,
    document: browser.document,
    navigator: browser.navigator,
    localStorage: browser.localStorage,
    sessionStorage: browser.sessionStorage,
    HTMLElement: browser.HTMLElement,
    Element: browser.Element,
    Node: browser.Node,
    Text: browser.Text,
    DOMParser: browser.DOMParser,
    XMLSerializer: browser.XMLSerializer,
    NodeFilter: browser.NodeFilter,
    MutationObserver: browser.MutationObserver,
    getComputedStyle: browser.getComputedStyle.bind(browser),
    getSelection: browser.getSelection.bind(browser),
    Event: browser.Event,
    MouseEvent: browser.MouseEvent,
    requestAnimationFrame: (callback: () => void) => setTimeout(callback, 0),
    cancelAnimationFrame: (id: ReturnType<typeof setTimeout>) =>
      clearTimeout(id),
    IS_REACT_ACT_ENVIRONMENT: true,
  }))
    Object.defineProperty(globalThis, key, {
      value,
      configurable: true,
      writable: true,
    });

  const { act } = await import("react");
  const { createRoot } = await import("react-dom/client");
  const { MarkdownPreview } = await import("./markdown");
  const { paintCodeTokens } = await import("./markdownCodeHighlight");

  async function until(check: () => boolean, what: string) {
    for (let attempt = 0; attempt < 400; attempt++) {
      if (check()) return;
      await act(() => new Promise((resolve) => setTimeout(resolve, 10)));
    }
    throw new Error(`Timed out waiting for ${what}`);
  }

  const RUST = 'fn main() {\n    let x = "a<b"; // note\n}';
  const markdown = [
    "Text",
    "",
    "```rust",
    RUST,
    "```",
    "",
    "```",
    "plain <b>",
    "```",
    "",
    "```text",
    "fn not colored",
    "```",
  ].join("\n");

  for (const sourceBlocks of [false, true])
    test(`a \`\`\`rust block is colored, the others stay plain${sourceBlocks ? " (Files preview)" : ""}`, async () => {
      const container = document.createElement("div");
      document.body.append(container);
      const root = createRoot(container);
      await act(async () => {
        root.render(
          <MarkdownPreview
            text={markdown}
            threadsFor={sourceBlocks ? () => null : undefined}
          />,
        );
      });
      const codes = () => [...container.querySelectorAll("pre > code")];
      await until(
        () => !!codes()[0]?.querySelector(".hljs-keyword"),
        "the rust block's keywords",
      );
      const [rust, plain, text] = codes() as HTMLElement[];
      expect(rust!.classList.contains("syntax-highlighted")).toBe(true);
      // The same text, drawn as text: never the code as HTML.
      expect(rust!.textContent).toBe(`${RUST}\n`);
      expect(rust!.querySelector("b")).toBeNull();
      expect(
        [...rust!.querySelectorAll(".hljs-keyword")].map((k) => k.textContent),
      ).toContain("fn");
      expect(rust!.querySelector(".hljs-string")?.textContent).toBe('"a<b"');
      expect(rust!.querySelector(".hljs-comment")?.textContent).toBe("// note");
      expect(plain!.children.length).toBe(0);
      expect(plain!.textContent).toBe("plain <b>\n");
      expect(text!.children.length).toBe(0);

      // Drawn again (a new message, the same code): colored at once.
      await act(async () => {
        root.render(
          <MarkdownPreview
            text={`${markdown}\n`}
            threadsFor={sourceBlocks ? () => null : undefined}
          />,
        );
      });
      expect(codes()[0]!.querySelector(".hljs-keyword")).not.toBeNull();
      await act(async () => root.unmount());
      container.remove();
    });

  test("nested tokens nest; text changed since leaves the block alone", () => {
    const code = document.createElement("code");
    code.textContent = "abcdef";
    paintCodeTokens(code, "abcdef", [
      { from: 0, to: 6, className: "outer" },
      { from: 1, to: 3, className: "inner" },
    ]);
    expect(code.innerHTML).toBe(
      '<span class="outer">a<span class="inner">bc</span>def</span>',
    );
    const changed = document.createElement("code");
    changed.textContent = "abcdefg";
    paintCodeTokens(changed, "abcdef", [{ from: 0, to: 1, className: "x" }]);
    expect(changed.innerHTML).toBe("abcdefg");
  });
}

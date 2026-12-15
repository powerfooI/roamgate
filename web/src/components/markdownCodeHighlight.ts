import { type RefObject, useLayoutEffect } from "react";
import { diagramLanguage } from "../diagramSource";
import {
  highlightSnippetTokens,
  type SyntaxTokenRange,
} from "./syntaxHighlighting";

/**
 * Rendered Markdown's fenced code in its language's colors: the source
 * view's highlighter (`highlightSnippetTokens`), its tokens drawn as spans
 * of text nodes (never HTML), under `.syntax-highlighted` for the theme's
 * syntax palette. Diagrams and fences with no language stay as they are.
 */

/** The language a fenced block names in its class, if any worth coloring. */
export function fenceLanguage(className: string): string | null {
  const language = /(?:^|\s)language-(\S+)/.exec(className)?.[1];
  if (!language) return null;
  const name = language.toLowerCase();
  if (diagramLanguage(name)) return null;
  if (PLAIN_LANGUAGES.has(name)) return null;
  return name;
}

const PLAIN_LANGUAGES = new Set(["text", "txt", "plain", "plaintext"]);

/** Tokens already found, by language and code: a redrawn message's blocks
 * (a streamed reply, a preview drawn again) take their colors at once. */
const cache = new Map<string, readonly SyntaxTokenRange[]>();
const CACHE_LIMIT = 200;

function remember(key: string, tokens: readonly SyntaxTokenRange[]) {
  if (cache.size >= CACHE_LIMIT) {
    const oldest = cache.keys().next().value;
    if (oldest !== undefined) cache.delete(oldest);
  }
  cache.set(key, tokens);
}

/**
 * Draws `tokens` over `code`'s text: nested spans with the tokens' classes.
 * Leaves the element alone unless its text is still `text`.
 */
export function paintCodeTokens(
  code: HTMLElement,
  text: string,
  tokens: readonly SyntaxTokenRange[],
) {
  if (code.textContent !== text) return;
  code.classList.add("syntax-highlighted");
  if (!tokens.length) return;
  const doc = code.ownerDocument;
  // highlight.js's tokens nest: outer first, longest first at one start.
  const sorted = [...tokens].sort((a, b) => a.from - b.from || b.to - a.to);
  const fragment = doc.createDocumentFragment();
  const stack: { node: Node; to: number }[] = [
    { node: fragment, to: text.length },
  ];
  let at = 0;
  const textUntil = (end: number) => {
    if (end > at) {
      stack[stack.length - 1]!.node.appendChild(
        doc.createTextNode(text.slice(at, end)),
      );
      at = end;
    }
  };
  const closeUntil = (position: number) => {
    while (stack.length > 1 && stack[stack.length - 1]!.to <= position) {
      textUntil(stack[stack.length - 1]!.to);
      stack.pop();
    }
  };
  for (const token of sorted) {
    closeUntil(token.from);
    // A token crossing its parent's end is not nested: drawn plain.
    if (token.to > stack[stack.length - 1]!.to || token.from < at) continue;
    textUntil(token.from);
    const span = doc.createElement("span");
    span.className = token.className;
    stack[stack.length - 1]!.node.appendChild(span);
    stack.push({ node: span, to: token.to });
  }
  closeUntil(text.length);
  textUntil(text.length);
  code.replaceChildren(fragment);
}

/**
 * Colors the fenced code blocks under `root` each time its HTML (`html`)
 * is drawn again: at once for code seen before, else once the highlighter
 * answers; a block's text is checked again before it is painted (a
 * streamed reply's last block grows).
 */
export function useCodeHighlight(
  rootRef: RefObject<HTMLElement | null>,
  html: string,
) {
  useLayoutEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    let cancelled = false;
    for (const code of root.querySelectorAll<HTMLElement>("pre > code")) {
      if (code.closest(".md-thread-slot, .markdown-diagram-slot")) continue;
      if (code.classList.contains("syntax-highlighted")) continue;
      const language = fenceLanguage(code.className);
      if (!language) continue;
      const text = code.textContent ?? "";
      if (!text.trim()) continue;
      const key = `${language}\n${text}`;
      const known = cache.get(key);
      if (known) {
        paintCodeTokens(code, text, known);
        continue;
      }
      highlightSnippetTokens(text, language)
        .then((tokens) => {
          remember(key, tokens);
          if (!cancelled && code.isConnected)
            paintCodeTokens(code, text, tokens);
        })
        .catch(() => {
          // Colors are progressive: the plain block stays readable.
        });
    }
    return () => {
      cancelled = true;
    };
    // Redrawn when the HTML changes; the ref is stable.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [html]);
}

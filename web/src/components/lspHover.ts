/*
 * A language server's hover as elements, and the handlers a view gives the
 * hover and the definition keys: shared by the Files viewer's source view
 * (lspCodeMirror) and the review's diff (useReviewLsp). No editor here.
 */

import {
  type DefinitionKind,
  hoverBlocks,
  inlineCode,
  type LspHover,
  type LspPosition,
} from "../lsp";
import "./useFileLsp.css";

export type LspEditorHandlers = {
  hover: (at: LspPosition) => Promise<LspHover | null>;
  /** `split`: in the other pane, when there is one. */
  definition: (
    at: LspPosition,
    how: { split: boolean; kind?: DefinitionKind },
  ) => void;
  references: (at: LspPosition) => void;
};

/**
 * What the second key after `g` asks (gd, gD, gy, gi, gr), in the viewer's
 * Vim keys and the review's.
 */
export const LSP_G_KEYS: Readonly<
  Record<string, DefinitionKind | "references">
> = {
  d: "definition",
  D: "declaration",
  y: "type_definition",
  i: "implementation",
  r: "references",
};

/** A hover's contents as elements: code blocks and paragraphs. */
export function hoverElement(hover: LspHover): HTMLElement {
  const dom = document.createElement("div");
  dom.className = "cm-lsp-hover";
  for (const block of hoverBlocks(hover)) {
    if (block.kind === "heading") {
      const heading = document.createElement("p");
      heading.className = "cm-lsp-hover-heading";
      heading.textContent = block.text.replace(/`/g, "");
      dom.append(heading);
      continue;
    }
    if (block.kind === "code") {
      const pre = document.createElement("pre");
      pre.className = "cm-lsp-hover-code";
      if (block.language) pre.dataset.language = block.language;
      pre.textContent = block.text;
      dom.append(pre);
      continue;
    }
    const paragraph = document.createElement("p");
    for (const [text, code] of inlineCode(block.text)) {
      if (code) {
        const element = document.createElement("code");
        element.textContent = text;
        paragraph.append(element);
      } else paragraph.append(text);
    }
    dom.append(paragraph);
  }
  return dom;
}

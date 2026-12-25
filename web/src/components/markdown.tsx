import {
  type ReactNode,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { diagramMarkdown, endsInOpenFence } from "../diagramSource";
import { useCommentIdLinks } from "../commentIdLinks";
import { useForgeSlots } from "../forgeSlots";
import { useDiagramSlots } from "./DiagramSlots";
import { useCodeHighlight } from "./markdownCodeHighlight";
import {
  markdownBlocks,
  quoteOffset,
  type SlotColumn,
  type SourceStop,
  sourceStopOf,
} from "../renderedSource";
import {
  type MarkdownSelectionTarget,
  markdownSelectionTarget,
  renderMarkdown,
  type SlotWhere,
  slotColumns,
  sourceStopElements,
} from "../markdownRender";
import type { FileLinkScope } from "../reviewFileLinks";
import "./markdown.css";

export * from "../markdownRender";

export function MarkdownPreview({
  text,
  className = "",
  breaks = false,
  imageUrlResolver,
  documentPath,
  linkUrlResolver,
  onOpenDocument,
  fragment,
  onSelectionChange,
  threadsFor,
  htmlBlock,
  htmlDocument = false,
  lead,
  fileLinks,
  onFileLinkClick,
}: {
  text: string;
  className?: string;
  breaks?: boolean;
  imageUrlResolver?: (source: string) => string | null;
  documentPath?: string;
  linkUrlResolver?: (path: string) => string;
  onOpenDocument?: (path: string, fragment: string) => void;
  fragment?: string;
  onSelectionChange?: (target: MarkdownSelectionTarget | null) => void;
  /**
   * Draws each block with its lines, and each list item and table cell
   * with its own; under each, this, given the stops a slot holds and
   * which stop a thread on a line and quote goes to (the file's threads),
   * with where quotes are in them and a table row's columns.
   */
  threadsFor?: (
    stops: readonly string[],
    stopOf: (line: number, quote?: string) => string | undefined,
    where: SlotWhere,
  ) => ReactNode;
  /** With scripts on: draws a raw HTML block itself. */
  htmlBlock?: (html: string) => ReactNode;
  /** A project's markdown file: its raw HTML is meant as HTML. */
  htmlDocument?: boolean;
  /**
   * Drawn first in the document, in its scroll (the Files preview's
   * threads on no line): out of the way once read, as a thread under a
   * block is, rather than a box of its own above it.
   */
  lead?: ReactNode;
  /**
   * Its links to files (and plain `path:line` references) as file links,
   * relative paths in the scope's root (a chat's: the workspace's).
   */
  fileLinks?: FileLinkScope;
  /** A click in it: true when it opened a file link (the click is done). */
  onFileLinkClick?: (event: React.MouseEvent<HTMLElement>) => boolean;
}) {
  // SVG markup alone is drawn as an ```svg block.
  const source = useMemo(() => diagramMarkdown(text), [text]);
  const sourceBlocks = threadsFor !== undefined;
  const htmlFrames = htmlBlock !== undefined;
  const html = useMemo(
    () =>
      renderMarkdown(source, {
        breaks,
        imageUrlResolver,
        documentPath,
        linkUrlResolver,
        sourceBlocks,
        htmlFrames,
        htmlDocument,
        ...(fileLinks ? { fileLinks } : {}),
      }),
    [
      fileLinks,
      htmlDocument,
      htmlFrames,
      source,
      breaks,
      imageUrlResolver,
      documentPath,
      linkUrlResolver,
      sourceBlocks,
    ],
  );
  const sourceLines = useMemo(
    () =>
      sourceBlocks ? source.replace(/\r\n?/g, "\n").split("\n") : undefined,
    [source, sourceBlocks],
  );
  const [slots, setSlots] = useState<{
    list: { element: HTMLElement; stops: string[] }[];
    stops: SourceStop[];
  }>({ list: [], stops: [] });
  const articleRef = useRef<HTMLElement | null>(null);
  // One element for the lead, kept across renders (its state, a fold, with
  // it) and put back first whenever the document's HTML replaces it. A
  // thread slot to the document's rules (none of them), not to threadsFor.
  const [leadHost] = useState(() => {
    if (typeof document === "undefined") return null;
    const host = document.createElement("div");
    host.className = "md-thread-slot md-lead-slot";
    return host;
  });
  const hasLead = lead !== undefined && lead !== null && lead !== false;
  useLayoutEffect(() => {
    const root = articleRef.current;
    if (!hasLead || !root || !leadHost) return;
    if (root.firstChild !== leadHost) root.prepend(leadHost);
    return () => leadHost.remove();
  }, [html, hasLead, leadHost]);
  useEffect(() => {
    if (fragment) scrollToMarkdownHeading(articleRef.current, fragment);
  }, [html, fragment]);
  useLayoutEffect(() => {
    const root = articleRef.current;
    setSlots(
      sourceBlocks && root
        ? {
            list: [
              ...root.querySelectorAll<HTMLElement>(
                ".md-thread-slot:not(.md-lead-slot)",
              ),
            ].map((element) => ({
              element,
              stops: (element.dataset.stops ?? "").split(" ").filter(Boolean),
            })),
            stops: sourceStopElements(root).map((stop) => ({
              key: stop.dataset.stop ?? `b:${stop.dataset.line}`,
              line: Number(stop.dataset.line),
              end: Number(stop.dataset.end),
              text: stop.textContent ?? "",
            })),
          }
        : { list: [], stops: [] },
    );
  }, [html, sourceBlocks]);
  const stopOf = useCallback(
    (line: number, quote?: string) => sourceStopOf(slots.stops, line, quote),
    [slots.stops],
  );
  const quoteAt = useCallback(
    (stop: string, quote: string) => {
      const text = slots.stops.find((each) => each.key === stop)?.text;
      return text === undefined ? -1 : quoteOffset(text, quote);
    },
    [slots.stops],
  );
  // A table's rows as drawn, for their threads to sit in their cells'
  // columns: measured again as the preview or a table changes size.
  const [columns, setColumns] = useState<
    readonly (readonly SlotColumn[] | undefined)[]
  >([]);
  useLayoutEffect(() => {
    const root = articleRef.current;
    if (!root) return;
    let frame = 0;
    const measure = () => {
      const next = slots.list.map(({ element }) => slotColumns(element));
      setColumns((current) =>
        JSON.stringify(current) === JSON.stringify(next) ? current : next,
      );
    };
    measure();
    const tables = root.querySelectorAll("table");
    if (!tables.length || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(measure);
    });
    observer.observe(root);
    for (const table of tables) observer.observe(table);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  }, [slots.list]);
  const [htmlSlots, setHtmlSlots] = useState<
    { element: HTMLElement; html: string }[]
  >([]);
  useLayoutEffect(() => {
    if (!htmlFrames) {
      setHtmlSlots([]);
      return;
    }
    const blocks = markdownBlocks(source);
    setHtmlSlots(
      [
        ...(articleRef.current?.querySelectorAll<HTMLElement>(
          ".md-html-slot",
        ) ?? []),
      ].map((element) => ({
        element,
        html: blocks[Number(element.dataset.htmlIndex)]?.tokens[0]?.raw ?? "",
      })),
    );
  }, [html, htmlFrames, source]);

  const openLink = (event: React.MouseEvent<HTMLElement>) => {
    if (onFileLinkClick?.(event)) return;
    const target =
      event.target instanceof Element ? event.target.closest("a") : null;
    if (!target || !event.currentTarget.contains(target)) return;
    const path = target.getAttribute("data-document-path");
    if (path && onOpenDocument) {
      event.preventDefault();
      const anchor = target.getAttribute("data-document-fragment") ?? "";
      if (path === documentPath) {
        if (anchor) scrollToMarkdownHeading(articleRef.current, anchor);
        else articleRef.current?.scrollIntoView({ block: "start" });
      } else onOpenDocument(path, anchor);
    } else if (target.getAttribute("href")?.startsWith("#")) {
      event.preventDefault();
      const hash = target.getAttribute("href")!.slice(1);
      let anchor = hash;
      try {
        anchor = decodeURIComponent(hash);
      } catch {
        /* Keep malformed fragments literal. */
      }
      scrollToMarkdownHeading(articleRef.current, anchor);
    }
  };

  // Its ```mermaid and ```svg blocks, as diagrams; a block still being
  // streamed stays code until it is closed.
  const openAtEnd = useMemo(() => endsInOpenFence(source), [source]);
  const diagrams = useDiagramSlots(articleRef, html, openAtEnd);
  // The other code blocks, in their language's colors.
  useCodeHighlight(articleRef, html);

  // A chat's merge and pull request references, as chips.
  const forgeChips = useForgeSlots(articleRef, html);
  // Thread and comment ids written in it, linked (not in a file preview).
  useCommentIdLinks(articleRef, html, documentPath === undefined);

  useEffect(() => {
    if (!onSelectionChange) return;
    let frame = 0;
    const updateSelection = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const root = articleRef.current;
        onSelectionChange(
          root ? markdownSelectionTarget(root, undefined, sourceLines) : null,
        );
      });
    };
    document.addEventListener("selectionchange", updateSelection);
    return () => {
      cancelAnimationFrame(frame);
      document.removeEventListener("selectionchange", updateSelection);
    };
  }, [onSelectionChange, sourceLines]);

  return (
    <>
      <article
        ref={articleRef}
        onClick={openLink}
        onAuxClick={(event) => {
          if (event.button === 1) openLink(event);
        }}
        className={`file-preview-markdown ${className}`.trim()}
        data-forge-scan=""
        onPointerDown={() => onSelectionChange?.(null)}
        onPointerUp={() => {
          requestAnimationFrame(() => {
            const root = articleRef.current;
            onSelectionChange?.(
              root
                ? markdownSelectionTarget(root, undefined, sourceLines)
                : null,
            );
          });
        }}
        onKeyUp={() => {
          const root = articleRef.current;
          onSelectionChange?.(
            root ? markdownSelectionTarget(root, undefined, sourceLines) : null,
          );
        }}
        dangerouslySetInnerHTML={{ __html: html }}
      />
      {hasLead && leadHost ? createPortal(lead, leadHost, "lead") : null}
      {diagrams}
      {forgeChips}
      {htmlBlock
        ? htmlSlots.map(({ element, html: raw }, index) =>
            createPortal(htmlBlock(raw), element, `html-${index}`),
          )
        : null}
      {threadsFor
        ? slots.list.map(({ element, stops }, index) =>
            createPortal(
              threadsFor(stops, stopOf, {
                stopOf,
                quoteAt,
                ...(columns[index] ? { columns: columns[index] } : {}),
              }),
              element,
              `slot-${index}`,
            ),
          )
        : null}
    </>
  );
}

function scrollToMarkdownHeading(root: HTMLElement | null, fragment: string) {
  const heading = Array.from(
    root?.querySelectorAll<HTMLElement>("h1, h2, h3, h4, h5, h6") ?? [],
  ).find((element) => element.id === fragment);
  heading?.scrollIntoView({ block: "start" });
}

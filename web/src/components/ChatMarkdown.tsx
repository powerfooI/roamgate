import { type ComponentProps, useContext } from "react";
import { MarkdownPreview } from "./markdown";
import {
  FileLinksContext,
  openFileLinkClick,
  useFileLinkScope,
} from "./ReviewNoteBody";

/**
 * A chat's Markdown (an agent's reply, a message of the user's, what a step
 * wrote): drawn as MarkdownPreview, its links to files and `path:line`
 * references opened in Files through the view's FileLinksContext, as a
 * comment's are, never as a browser tab.
 */
export function ChatMarkdown(
  props: Omit<
    ComponentProps<typeof MarkdownPreview>,
    "fileLinks" | "onFileLinkClick"
  >,
) {
  const links = useContext(FileLinksContext);
  const scope = useFileLinkScope();
  return (
    <MarkdownPreview
      {...props}
      {...(scope ? { fileLinks: scope } : {})}
      onFileLinkClick={(event) => openFileLinkClick(event, links)}
    />
  );
}

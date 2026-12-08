import { isHtmlPath } from "../../shared/filePreview";
import type { ConnectionClient } from "./api";
import { connectionHttpPath } from "./connectionHttp";
import { relativePathWithinCheckout } from "./workspaceResource";
import {
  resolveWorkspaceMarkdownLink,
  resolveWorkspaceMarkdownPath,
} from "./markdownPaths";

export { resolveWorkspaceMarkdownLink, resolveWorkspaceMarkdownPath };

type FileUrlClient = Pick<
  ConnectionClient,
  "connectionId" | "serverRuntimeGeneration"
>;

export function workspaceFileUrl(
  client: FileUrlClient,
  workspaceId: string,
  path: string,
  options: { inline?: boolean; revision?: number } = {},
) {
  const url = new URL(
    connectionHttpPath(
      client.connectionId,
      "/file/download",
      client.serverRuntimeGeneration,
    ),
    "http://herdr.local",
  );
  url.searchParams.set("workspace_id", workspaceId);
  url.searchParams.set("path", path);
  if (/^(?:\/|~(?:\/|$)|[a-z]:[\\/])/i.test(path))
    url.searchParams.set("scope", "filesystem");
  if (options.inline) url.searchParams.set("inline", "1");
  if (options.revision !== undefined) {
    url.searchParams.set("resource_revision", String(options.revision));
  }
  return `${url.pathname}${url.search}`;
}

/**
 * The absolute path an HTML file of the Files preview is framed from, on
 * its connection's host (local or SSH alike), or null when it cannot be: a
 * path of the checkout, or any absolute path the Files view opened, such as
 * a built site outside the checkout. Rendered pages are served from POSIX
 * paths, so a Windows path is framed only inside its checkout, as before.
 */
export function renderedPageFile(path: string, root: string): string | null {
  if (!path || path.includes("\0")) return null;
  if (path.startsWith("/")) return path;
  if (/^[a-z]:[\\/]/i.test(path)) {
    const inside = relativePathWithinCheckout(root, path);
    return inside ? `${root.replace(/[\\/]+$/, "")}/${inside}` : null;
  }
  if (!root) return null;
  return `${root.replace(/\/+$/, "")}/${path}`;
}

/**
 * Whether the Files preview shows this file as a page (RenderedFrame). Its
 * size and the text preview's cut (`truncated`) do not count: the rendered
 * pages read the file themselves, and refuse what is over their own limits.
 */
export function framesHtmlPreview(
  preview: {
    path: string;
    root: string;
    type?: string;
    text: string | null;
    binary: boolean;
  } | null,
): boolean {
  return (
    !!preview &&
    preview.text !== null &&
    !preview.binary &&
    preview.type !== "directory" &&
    isHtmlPath(preview.path) &&
    renderedPageFile(preview.path, preview.root) !== null
  );
}

export function workspaceMarkdownDocumentPath(path: string, root: string) {
  // In-workspace absolute previews follow workspace-root link semantics. Keep
  // external preview bases absolute so their relative links still open siblings.
  return relativePathWithinCheckout(root, path) ?? path;
}

export function resolveWorkspaceMarkdownImageUrl(
  source: string,
  markdownPath: string,
  client: FileUrlClient,
  workspaceId: string,
  revision?: number,
) {
  const path = resolveWorkspaceMarkdownPath(source, markdownPath);
  if (path === undefined) return source;
  if (path === null) return null;
  return workspaceFileUrl(client, workspaceId, path, {
    inline: true,
    revision,
  });
}

// Kept for callers resolving image references.
export const resolveWorkspaceMarkdownImagePath = resolveWorkspaceMarkdownPath;

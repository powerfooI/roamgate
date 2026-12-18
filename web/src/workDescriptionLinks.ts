import type { WorkRoot } from "../../shared/work";
import type { FileLink } from "./reviewFileLinks";

/**
 * Where a Work item's text links to files lead. A path written relative
 * (`core/gst/src/property.rs:72`, `gst2-gst-launch/core/...`) is relative
 * to a checkout the writer had in mind, not necessarily the one the board
 * is read in: it is looked for in the viewing workspace's checkout first,
 * then in each of the item's project roots on this connection, and opens
 * from the first one that holds it. A path none of them holds is said so,
 * never opened as a file that does not exist.
 */

function trimmed(root: string): string {
  return root.length > 1 ? root.replace(/[\\/]+$/, "") : root;
}

/** Whether a `file.stat` answer (`{ type, size, mtime_ms }`) is a file. */
export function isFileStat(stat: unknown): boolean {
  return (
    !!stat &&
    typeof stat === "object" &&
    (stat as { type?: unknown }).type === "file"
  );
}

/** The roots a relative link is looked for in, in order, each once. */
export function descriptionLinkRoots(
  viewRoot: string | undefined,
  roots: readonly WorkRoot[],
  connectionId: string | null | undefined,
): string[] {
  const out: string[] = [];
  const put = (root: string | undefined) => {
    if (!root) return;
    const each = trimmed(root);
    if (!out.includes(each)) out.push(each);
  };
  put(viewRoot);
  for (const root of roots)
    if (!connectionId || root.connectionId === connectionId) put(root.path);
  return out;
}

/** The item's project roots on other connections than this one. */
export function remoteLinkRoots(
  roots: readonly WorkRoot[],
  connectionId: string | null | undefined,
): WorkRoot[] {
  return connectionId
    ? roots.filter((root) => root.connectionId !== connectionId)
    : [];
}

export type DescriptionLinkOpen = {
  /** The link as the view resolved it (relative ones: in `viewRoot`). */
  link: FileLink;
  /** The view's root relative links were resolved in. */
  viewRoot: string | undefined;
  roots: readonly WorkRoot[];
  connectionId: string | null | undefined;
  /** Whether the absolute path is a file (false: missing or unreadable). */
  isFile: (absolute: string) => Promise<boolean>;
  /** Opens the link from `root` in Files. */
  open: (link: FileLink) => void;
  /** The server's own search of the project's roots, on any connection. */
  openElsewhere: (path: string, line?: number) => Promise<string | null>;
};

/**
 * Opens a link of an item's text from the first root that holds its file.
 * Answers why it could not, or null when it opened (or asked the server).
 */
export async function openDescriptionLink({
  link,
  viewRoot,
  roots,
  connectionId,
  isFile,
  open,
  openElsewhere,
}: DescriptionLinkOpen): Promise<string | null> {
  // An absolute path, `~/`, or a link the view resolved elsewhere: as is.
  if (!viewRoot || trimmed(link.root) !== trimmed(viewRoot)) {
    open(link);
    return null;
  }
  const candidates = descriptionLinkRoots(viewRoot, roots, connectionId);
  for (const root of candidates) {
    if (await isFile(`${root}/${link.path}`)) {
      open({ ...link, root });
      return null;
    }
  }
  if (remoteLinkRoots(roots, connectionId).length)
    return openElsewhere(link.path, link.line);
  return `${link.path} is in none of ${candidates.join(", ")}`;
}

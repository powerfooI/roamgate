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
 * The roots a chat's relative link is looked for in: the view's root, the
 * other folders the chat knows (the agent's own), then the view root's two
 * nearest parents (agents name a sibling worktree, `gst2-pad-lists/core/..`,
 * from the folder that holds them), each once, never `/` or a top folder.
 */
export function chatLinkRoots(
  viewRoot: string | undefined,
  others: readonly (string | undefined)[],
): string[] {
  const out: string[] = [];
  const put = (root: string | undefined) => {
    if (!root) return;
    const each = trimmed(root);
    if (!out.includes(each)) out.push(each);
  };
  put(viewRoot);
  for (const other of others) put(other);
  let parent = viewRoot ? trimmed(viewRoot) : "";
  for (let depth = 0; depth < 2; depth++) {
    const cut = parent.lastIndexOf("/");
    if (cut <= 0) break;
    parent = parent.slice(0, cut);
    // `/var/home/user` and shallower: too wide to guess a file in.
    if (parent.split("/").filter(Boolean).length < 4) break;
    put(parent);
  }
  return out;
}

export type RootsLinkOpen = {
  /** The link as the view resolved it (relative ones: in `viewRoot`). */
  link: FileLink;
  /** The view's root relative links were resolved in. */
  viewRoot: string | undefined;
  /** Where a relative link is looked for, in order. */
  candidates: readonly string[];
  /** Whether the absolute path is a file (false: missing or unreadable). */
  isFile: (absolute: string) => Promise<boolean>;
  /** Opens the link, from the root that holds it. */
  open: (link: FileLink) => void;
  /** None holds it: the next place to ask, else null to say so. */
  elsewhere?: (path: string, line?: number) => Promise<string | null> | null;
};

/**
 * Opens a relative link from the first candidate root that holds its file
 * (shared by Work items, chats and their threads). Answers why it could
 * not, or null when it opened (or asked further).
 */
export async function openLinkFromRoots({
  link,
  viewRoot,
  candidates,
  isFile,
  open,
  elsewhere,
}: RootsLinkOpen): Promise<string | null> {
  // An absolute path, `~/`, or a link the view resolved elsewhere: as is.
  if (!viewRoot || trimmed(link.root) !== trimmed(viewRoot)) {
    open(link);
    return null;
  }
  for (const root of candidates) {
    if (await isFile(`${root}/${link.path}`)) {
      open({ ...link, root });
      return null;
    }
  }
  const further = elsewhere?.(link.path, link.line);
  if (further) return further;
  return `${link.path} is in none of ${candidates.join(", ")}`;
}

/**
 * Opens a link of an item's text from the first root that holds its file.
 * Answers why it could not, or null when it opened (or asked the server).
 */
export function openDescriptionLink({
  link,
  viewRoot,
  roots,
  connectionId,
  isFile,
  open,
  openElsewhere,
}: DescriptionLinkOpen): Promise<string | null> {
  return openLinkFromRoots({
    link,
    viewRoot,
    candidates: descriptionLinkRoots(viewRoot, roots, connectionId),
    isFile,
    open,
    elsewhere: (path, line) =>
      remoteLinkRoots(roots, connectionId).length
        ? openElsewhere(path, line)
        : null,
  });
}

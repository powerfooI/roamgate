import type { FileLink } from "./reviewFileLinks";

/**
 * A file a comment links to, asked open in a workspace's Files preview by a
 * view outside the inspector (an agent chat in its pane, a Work item): App
 * opens it, at the link's line or rendered, in a new tab when asked.
 */
export type FileLinkOpenRequest = {
  connectionId: string;
  workspaceId: string;
  link: FileLink;
  newTab: boolean;
};

/** Answers whether it took the request (false: another connection's). */
type FileLinkOpenListener = (request: FileLinkOpenRequest) => boolean | void;

const listeners = new Set<FileLinkOpenListener>();

/** How long a request no listener took waits for one (a connection switch). */
export const FILE_LINK_OPEN_WAIT_MS = 15_000;

/** The last request no listener took, while it waits. */
let pending: { request: FileLinkOpenRequest; until: number } | null = null;

function offer(
  request: FileLinkOpenRequest,
  to: Iterable<FileLinkOpenListener>,
) {
  let taken = false;
  for (const listener of [...to]) if (listener(request) !== false) taken = true;
  return taken;
}

/**
 * Asks App to open the file; false when no App is listening. A request no
 * App takes yet (its connection being switched to) waits for the App of
 * that connection, FILE_LINK_OPEN_WAIT_MS at most.
 */
export function requestFileLinkOpen(request: FileLinkOpenRequest): boolean {
  if (!listeners.size) return false;
  pending = offer(request, listeners)
    ? null
    : { request, until: Date.now() + FILE_LINK_OPEN_WAIT_MS };
  return true;
}

export function onFileLinkOpen(listener: FileLinkOpenListener): () => void {
  listeners.add(listener);
  if (pending) {
    const waiting = pending;
    if (waiting.until < Date.now()) pending = null;
    else if (offer(waiting.request, [listener]) && pending === waiting)
      pending = null;
  }
  return () => {
    listeners.delete(listener);
  };
}

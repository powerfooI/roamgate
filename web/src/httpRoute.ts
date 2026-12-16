/**
 * Where the page sends an HTTP path. A page served by the desktop or the
 * phone sends every path to its own origin, unchanged; a page a Roamgate node
 * served sends the home's routes to the home (routedBridge.ts installs the
 * router once the node's hello names its home).
 */
let router: ((path: string) => string) | null = null;
let routedOrigins: () => readonly string[] = () => [];

/**
 * Installs the router, with the origins it may send a path to besides the
 * page's own (a node page's home).
 */
export function setHttpRouter(
  next: ((path: string) => string) | null,
  origins: () => readonly string[] = () => [],
): void {
  router = next;
  routedOrigins = next ? origins : () => [];
}

/** The URL the page uses for `path`: the path itself unless routed. */
export function routeHttpUrl(path: string): string {
  return router ? router(path) : path;
}

/**
 * Whether the page may send a connection's request (an upload, a file
 * deletion) to `origin`: its own, or one its router sends paths to.
 */
export function isPageHttpOrigin(origin: string): boolean {
  const page = globalThis as { window?: { location?: Location } };
  const own =
    page.window?.location?.origin ??
    (typeof location === "undefined" ? null : location.origin);
  return origin === own || routedOrigins().includes(origin);
}

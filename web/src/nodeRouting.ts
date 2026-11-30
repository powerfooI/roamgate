/**
 * What a page served by a Roamgate node (the Mac) takes from the node's own
 * socket for the node's connection, and what keeps going to the home (the
 * desktop). The one place the split is decided: the routed bridge
 * (routedBridge.ts) asks these functions and nothing else.
 *
 * Only the latency-critical families of the node's connection are served by
 * the node: its terminals, its Herdr topology and actions, its files, the
 * git reads Changes and Files make, and its agent session reads. Everything
 * else on that connection (git writes, worktrees, conversations, reviews,
 * profiles, forwards, settings) and everything shared stays on the home,
 * which remains the single writer of shared state.
 */

/** A node's advertisement, in its socket's hello (`hello.node`). */
export interface NodeAdvertisement {
  /** The home's origin, `https://host`, without a path. */
  home: string;
  /** The id the node's own connection has on the home and on the node. */
  connection_id: string;
  version: string;
  /**
   * The node's own origin on the home's site (its tailnet name), when the
   * node was given one: where a page opened at another address belongs.
   */
  public_origin?: string;
}

/** Method prefixes the node answers for its own connection. */
const NODE_METHOD_PREFIXES = [
  // Terminals: attach, input, resize, scroll, links, popups.
  "terminal.",
  // Herdr topology and actions.
  "workspace.",
  "tab.",
  "pane.",
  // Files.
  "file.",
  // Agent session reads, and the history subscription whose pushes follow.
  "agent_history.",
];

/** Single methods the node answers for its own connection. */
const NODE_METHODS = new Set([
  "popup.close",
  "plugin.action.invoke",
  "agent.list",
  "agent.get",
  "agent_session.get",
  "agent_task.get",
  "agent_tasks.get",
  "agent_commands.get",
  "agent_artifacts.get",
  // Git reads used by Changes and Files (not reviews).
  "git.commit_file",
  "git.commit_preview",
  "git.commits",
  "git.diff_file",
  "git.diff_files",
  "git.diff_summary",
  "git.refs",
  "worktree.list",
]);

/**
 * Methods under a node prefix that stay on the home: they run the home's
 * worktree steps and settings rather than reading or driving Herdr.
 */
const HOME_METHODS_UNDER_NODE_PREFIX = new Set<string>();

/** Whether the node answers `method` for its own connection. */
export function nodeServesMethod(method: string): boolean {
  if (HOME_METHODS_UNDER_NODE_PREFIX.has(method)) return false;
  if (NODE_METHODS.has(method)) return true;
  return NODE_METHOD_PREFIXES.some((prefix) => method.startsWith(prefix));
}

/**
 * Event prefixes of the node's connection that come from the home even while
 * the node's socket is up: what the home alone does for that connection
 * (conversations, notifications and limit pauses, settings, the worktree
 * steps of `worktree.open`).
 */
const HOME_EVENT_PREFIXES = [
  "agent_chat.",
  "roamgate.",
  "settings.",
  "worktree.",
  "workspace.last_step_completed",
];

/** Whether the node's socket delivers the event `name` of its connection. */
export function nodeServesEvent(name: string): boolean {
  return !HOME_EVENT_PREFIXES.some((prefix) => name.startsWith(prefix));
}

/**
 * Global methods a node answers while the home is unreachable: enough to
 * list its own connection and keep its socket alive. The rest (Work,
 * reviews, settings, every write) is the home's and is not attempted.
 */
const NODE_GLOBAL_METHODS = new Set([
  "connections.list",
  "bridge.ping",
  "bridge.status",
]);

export function nodeServesGlobalMethod(method: string): boolean {
  return NODE_GLOBAL_METHODS.has(method);
}

/** A node's advertisement, when the hello carries a valid one. */
export function parseNodeAdvertisement(
  hello: unknown,
  pageOrigin: string,
): NodeAdvertisement | null {
  if (!hello || typeof hello !== "object") return null;
  const node = (hello as { node?: unknown }).node;
  if (!node || typeof node !== "object" || Array.isArray(node)) return null;
  const { home, connection_id, version, public_origin } = node as Record<
    string,
    unknown
  >;
  if (
    typeof home !== "string" ||
    typeof connection_id !== "string" ||
    connection_id.length === 0 ||
    typeof version !== "string"
  )
    return null;
  let url: URL;
  try {
    url = new URL(home);
  } catch {
    return null;
  }
  if (
    (url.protocol !== "https:" && url.protocol !== "http:") ||
    url.origin !== home ||
    url.origin === pageOrigin
  )
    return null;
  const advertisement: NodeAdvertisement = {
    home: url.origin,
    connection_id,
    version,
  };
  const ownOrigin = originOf(public_origin);
  if (ownOrigin) advertisement.public_origin = ownOrigin;
  return advertisement;
}

function originOf(value: unknown): string | null {
  if (typeof value !== "string" || value.length === 0) return null;
  try {
    const url = new URL(value);
    if (url.protocol !== "https:" && url.protocol !== "http:") return null;
    return url.origin === value ? url.origin : null;
  } catch {
    return null;
  }
}

/** An address or localhost itself: a site of its own. */
function isAddressOrLocal(host: string): boolean {
  return (
    host === "localhost" || host.startsWith("[") || /^\d+(\.\d+){3}$/.test(host)
  );
}

/**
 * Whether a page at `pageOrigin` is on the home's site, so the browser sends
 * it the home's cookie (SameSite) on the home's socket and requests. A page
 * at an address (`http://127.0.0.1:8787`, a LAN IP) or at localhost never
 * is; two names are when they share their parent domain
 * (`mac-roamgate.x.ts.net` and `roamgate.x.ts.net`). Browsers expose no
 * public suffix list: this is the shape a node and its home have.
 */
export function sharesSiteWithHome(pageOrigin: string, home: string): boolean {
  let page: URL;
  let target: URL;
  try {
    page = new URL(pageOrigin);
    target = new URL(home);
  } catch {
    return false;
  }
  if (page.protocol !== target.protocol) return false;
  if (page.hostname === target.hostname) return true;
  if (isAddressOrLocal(page.hostname) || isAddressOrLocal(target.hostname))
    return false;
  const parent = (host: string) => host.slice(host.indexOf(".") + 1);
  const shared = parent(page.hostname);
  return shared.includes(".") && shared === parent(target.hostname);
}

/** The home's socket URL. */
export function homeSocketUrl(home: string): string {
  const url = new URL("/ws", home);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  return url.href;
}

/**
 * HTTP routes a node page fetches from its own origin: its connection's
 * scoped routes and the page's own shell. Every other `/api/` route is the
 * home's.
 */
export function nodeServesHttpPath(
  path: string,
  connectionId: string,
): boolean {
  const scoped = `/api/connections/${encodeURIComponent(connectionId)}/`;
  return (
    path.startsWith(scoped) ||
    path === "/api/logout" ||
    path === "/api/node" ||
    path.startsWith("/api/health")
  );
}

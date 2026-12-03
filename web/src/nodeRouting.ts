/**
 * What a page served by a Roamgate node (the Mac) takes from the node's own
 * socket for the node's connection, and what keeps going to the home (the
 * desktop). The one place the split is decided: the routed bridge
 * (routedBridge.ts) asks these functions and nothing else.
 *
 * Only the latency-critical families of the node's connection are served by
 * the node: its terminals, its Herdr topology and actions, its files, the
 * git reads Changes and Files make, and its agent session reads (but those
 * of a pane conversation mode holds, whose session the home knows and its
 * Herdr does not). Everything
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
 * A pane's agent session reads. The node answers them from its Herdr, which
 * knows nothing of a pane conversation mode holds: that session is the
 * home's (its conversation leases), so the home answers them for such a
 * pane (paneAgentRead, conversationHolds, missesSession).
 */
const PANE_AGENT_READS = new Set([
  "agent.get",
  "agent_session.get",
  "agent_task.get",
  "agent_tasks.get",
  "agent_commands.get",
  "agent_artifacts.get",
]);

/** The pane an agent session read of `method` is about, or null. */
export function paneAgentRead(
  method: string,
  params: Record<string, unknown> | undefined,
): string | null {
  if (!PANE_AGENT_READS.has(method) && !method.startsWith("agent_history."))
    return null;
  const pane = params?.pane_id ?? params?.target;
  return typeof pane === "string" && pane.length > 0 ? pane : null;
}

/** Whether an agent session read's answer found no session for the pane. */
export function missesSession(answer: unknown): boolean {
  return (
    !!answer &&
    typeof answer === "object" &&
    (answer as { status?: unknown }).status === "missing_session"
  );
}

/**
 * Whether conversation mode holds the pane, as the home's chat state
 * (`agent_chat.state`) or lease event (`agent_chat.lease`) says it; null
 * when it does not say.
 */
export function conversationHolds(state: unknown): boolean | null {
  if (!state || typeof state !== "object") return null;
  const owner = (state as { owner?: unknown }).owner;
  if (owner === "conversation") return true;
  if (owner === "terminal") return false;
  return null;
}

/** The session source the home gives a pane conversation mode holds. */
const HELD_SESSION_SOURCE = "roamgate:headless";

type Entry = Record<string, unknown>;

function entriesOf(answer: unknown, key: string): Entry[] | null {
  if (!answer || typeof answer !== "object") return null;
  const list = (answer as Record<string, unknown>)[key];
  return Array.isArray(list) ? (list as Entry[]) : null;
}

function paneOf(entry: unknown): string | null {
  if (!entry || typeof entry !== "object") return null;
  const pane = (entry as Entry).pane_id;
  return typeof pane === "string" ? pane : null;
}

/** The panes the home's agent list shows conversation mode holding. */
export function heldInAgentList(answer: unknown): string[] {
  return (entriesOf(answer, "agents") ?? []).flatMap((entry) => {
    const session = entry.agent_session as Entry | undefined;
    const pane = paneOf(entry);
    return pane && session?.source === HELD_SESSION_SOURCE ? [pane] : [];
  });
}

/** The home's entries of the held panes, by list. */
export interface HeldEntries {
  /** From the home's `agent.list`. */
  agents: ReadonlyMap<string, Entry>;
  /** From the home's `pane.list`. */
  panes: ReadonlyMap<string, Entry>;
}

/** The home's entries of `held` in its agent and pane lists. */
export function heldEntries(
  held: ReadonlySet<string>,
  agentList: unknown,
  paneList: unknown,
): HeldEntries {
  const pick = (list: Entry[] | null) =>
    new Map(
      (list ?? []).flatMap((entry) => {
        const pane = paneOf(entry);
        return pane && held.has(pane) ? [[pane, entry] as const] : [];
      }),
    );
  return {
    agents: pick(entriesOf(agentList, "agents")),
    panes: pick(entriesOf(paneList, "panes")),
  };
}

/**
 * A node's list answer (`agent.list`, `pane.list`, `pane.get`) with the
 * panes conversation mode holds as the home shows them: the home's entry in
 * place of the node's, and in `agent.list` the held panes the node's Herdr
 * does not list as agents. Other answers, and panes the home did not list,
 * are the node's.
 */
export function withHeldEntries(
  method: string,
  answer: unknown,
  home: HeldEntries,
): unknown {
  if (!answer || typeof answer !== "object") return answer;
  const record = answer as Entry;
  const over = (entries: ReadonlyMap<string, Entry>) => (entry: Entry) => {
    const pane = paneOf(entry);
    return (pane && entries.get(pane)) || entry;
  };
  if (method === "agent.list") {
    const agents = entriesOf(answer, "agents");
    if (!agents || home.agents.size === 0) return answer;
    const listed = new Set(agents.map(paneOf));
    const missing = [...home.agents].flatMap(([pane, entry]) =>
      listed.has(pane) ? [] : [entry],
    );
    return {
      ...record,
      agents: [...agents.map(over(home.agents)), ...missing],
    };
  }
  if (method === "pane.list") {
    const panes = entriesOf(answer, "panes");
    if (!panes || home.panes.size === 0) return answer;
    return { ...record, panes: panes.map(over(home.panes)) };
  }
  if (method === "pane.get") {
    const pane = record.pane;
    if (!pane || typeof pane !== "object") return answer;
    const shown = over(home.panes)(pane as Entry);
    return shown === pane ? answer : { ...record, pane: shown };
  }
  return answer;
}

/** Whether `method` is a list a node page shows held panes in. */
export function heldListMethod(method: string): boolean {
  return (
    method === "agent.list" || method === "pane.list" || method === "pane.get"
  );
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

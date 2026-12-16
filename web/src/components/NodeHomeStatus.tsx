import { useEffect, useState } from "react";
import { Monitor } from "lucide-react";
import { bridge } from "../api";
import { desktopPageUrl } from "../nodeRedirect";
import type { OutboxEntry } from "../nodeOffline";
import type { NodeHomeState } from "../routedBridge";
import { formatUiDateTime } from "../uiLocale";
import { queuedWriteActions, useNodeOutbox } from "../useNodeOutbox";
import "./NodeHomeStatus.css";

/** On a page a Roamgate node served: how it reaches its home; else null. */
export function useNodeHome(): NodeHomeState | null {
  const [state, setState] = useState<NodeHomeState | null>(
    () => bridge.nodeHome,
  );
  useEffect(() => bridge.onNodeHome(setState), []);
  return state;
}

/**
 * The node's page at its own address on the home's site, the page's path
 * kept: where a page opened elsewhere (`http://127.0.0.1:8787`) gets the
 * home's sign-in.
 */
export function nodePageOnHomeSite(
  publicOrigin: string,
  here: Pick<Location, "pathname" | "search" | "hash">,
): string {
  return `${publicOrigin}${here.pathname}${here.search}${here.hash}`;
}

/**
 * On a page a Roamgate node served: why the home (the desktop) is not
 * there. Without a session on the home it offers its sign-in, in a new tab
 * (the page's socket to the home retries by itself once signed in); on a
 * page opened at an address the home's sign-in never reaches (not its
 * site), it offers the node's own address on the home's site; when the
 * home does not answer, it says the page shows this machine only. While
 * the home is there, it offers the same page on the home ("Open on the
 * desktop", which keeps that browser there: the home would send it back
 * here otherwise). Nothing on any other page.
 */
export function NodeHomeStatus() {
  const state = useNodeHome();
  if (!state) return null;
  if (state.reach === "signin")
    return (
      <button
        type="button"
        className="topbar-button node-home-status is-signin"
        title="The desktop has no session for this browser: sign in there, then come back"
        onClick={() => window.open(`${state.home}/login`, "_blank", "noopener")}
      >
        Sign in to the desktop
      </button>
    );
  if (state.reach === "elsewhere") {
    const { publicOrigin } = state;
    if (publicOrigin)
      return (
        <a
          className="topbar-button node-home-status is-signin"
          href={nodePageOnHomeSite(publicOrigin, window.location)}
          title={`The desktop's sign-in does not reach ${window.location.host}: open this machine at ${publicOrigin} to have the desktop too`}
        >
          Open at {new URL(publicOrigin).host} for the desktop
        </a>
      );
    return (
      <span
        className="node-home-status is-unreachable"
        role="status"
        title={`The desktop's sign-in does not reach ${window.location.host}: open this machine at its address on the desktop's site (its tailnet name), or start the node with --public-origin to offer it here`}
      >
        Desktop not linked at this address: this Mac only
      </span>
    );
  }
  return (
    <>
      <NodeOfflineStatus state={state} />
      {state.reach === "ok" && !state.offline ? (
        <a
          className="topbar-button node-home-status is-desktop"
          href={desktopPageUrl(state.home, window.location)}
          title="Open this page on the desktop, and stay there in this browser until it closes"
          aria-label="Open on the desktop"
        >
          <Monitor size={14} aria-hidden="true" />
          <span className="node-home-status-label">Open on the desktop</span>
        </a>
      ) : null}
    </>
  );
}

/** How long ago `at` was, in words: "just now", "12 min ago", "3 h ago". */
export function copyAge(at: number, now: number): string {
  const minutes = Math.max(0, Math.round((now - at) / 60000));
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 48) return `${hours} h ago`;
  return `${Math.round(hours / 24)} days ago`;
}

/** What the status says while the desktop is away, or writes wait for it. */
export function offlineStatusText(state: NodeHomeState, now: number): string {
  const { copyAt, queued, attention } = state.copy;
  const parts: string[] = [];
  if (state.offline)
    parts.push(
      copyAt === null
        ? "Desktop unreachable: this Mac only"
        : `Desktop unreachable: its data as of ${formatUiDateTime(new Date(copyAt).toISOString(), new Date(now))} (${copyAge(copyAt, now)}), read-only`,
    );
  if (queued)
    parts.push(
      state.offline
        ? `${queued} queued`
        : `Sending ${queued} queued write${queued === 1 ? "" : "s"}`,
    );
  if (attention) parts.push(`${attention} not sent`);
  return parts.join(" \u00b7 ");
}

/**
 * On a node page while the desktop is away: the age of the desktop's data
 * it shows (a read-only copy kept on this machine) and the writes queued
 * for the desktop; and once it is back, those still on their way or
 * refused. Its panel lists them, with Send anyway and Discard.
 */
function NodeOfflineStatus({ state }: { state: NodeHomeState }) {
  const entries = useNodeOutbox();
  const [open, setOpen] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  const shown =
    state.offline || state.copy.queued > 0 || state.copy.attention > 0;
  useEffect(() => {
    if (!shown) return;
    const timer = setInterval(() => setNow(Date.now()), 30000);
    return () => clearInterval(timer);
  }, [shown]);
  if (!shown) return null;
  const text = offlineStatusText(state, now);
  return (
    <span className="node-offline">
      <button
        type="button"
        className={`node-home-status is-unreachable${state.copy.attention ? " is-attention" : ""}`}
        aria-expanded={open}
        title="Work, reviews and the other connections are the desktop's: shown as last seen, and what you write waits on this Mac until the desktop is back"
        onClick={() => setOpen((value) => !value)}
      >
        {text}
      </button>
      {open ? <OutboxPanel entries={entries} /> : null}
    </span>
  );
}

function OutboxPanel({ entries }: { entries: readonly OutboxEntry[] }) {
  const act = (action: Promise<unknown>) => void action.catch(() => {});
  return (
    <div
      className="node-outbox"
      role="dialog"
      aria-label="Writes for the desktop"
    >
      {entries.length === 0 ? (
        <p className="node-outbox-empty">Nothing waits for the desktop.</p>
      ) : (
        <ol>
          {entries.map((entry) => (
            <li
              key={entry.id}
              className={`node-outbox-entry is-${entry.state}`}
            >
              <span className="node-outbox-label">
                {entry.label || entry.method}
              </span>
              <span className="node-outbox-state">
                {entry.state === "queued"
                  ? "Queued: sent when the desktop is back"
                  : (entry.error ?? "Not sent")}
              </span>
              <span className="node-outbox-actions">
                {entry.state !== "queued" ? (
                  <button
                    type="button"
                    onClick={() => act(queuedWriteActions.retry(entry.id))}
                  >
                    Send anyway
                  </button>
                ) : null}
                <button
                  type="button"
                  onClick={() => act(queuedWriteActions.discard(entry.id))}
                >
                  Discard
                </button>
              </span>
            </li>
          ))}
        </ol>
      )}
    </div>
  );
}

/**
 * When a view shows the desktop's data from the node's copy (a node page
 * while the desktop is away): how old it is, the oldest of `methods`
 * served since. Null when none of them came from the copy.
 */
export function copiedViewAt(
  state: NodeHomeState | null,
  methods: readonly string[],
): number | null {
  if (!state?.offline) return null;
  let at: number | null = null;
  for (const method of methods) {
    const seen = state.copy.views[method];
    if (seen !== undefined && (at === null || seen < at)) at = seen;
  }
  return at;
}

/**
 * "Desktop's copy as of 14:02" on a view drawn from the node's copy while
 * the desktop is away; nothing otherwise.
 */
export function CopyAge({ methods }: { methods: readonly string[] }) {
  const state = useNodeHome();
  const at = copiedViewAt(state, methods);
  if (at === null) return null;
  const now = Date.now();
  return (
    <span
      className="node-copy-age"
      role="status"
      title={`Read-only: the desktop's data as this Mac last saw it (${copyAge(at, now)}); it comes back live with the desktop`}
    >
      Desktop's copy as of{" "}
      {formatUiDateTime(new Date(at).toISOString(), new Date(now))}
    </span>
  );
}

import { useEffect, useState } from "react";
import { bridge } from "../api";
import type { NodeHomeState } from "../routedBridge";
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
 * home does not answer, it says the page shows this machine only. Nothing
 * on any other page.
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
  if (state.reach === "unreachable")
    return (
      <span
        className="node-home-status is-unreachable"
        role="status"
        title="Work, reviews and the other connections come back with the desktop"
      >
        Desktop unreachable: this Mac only
      </span>
    );
  return null;
}

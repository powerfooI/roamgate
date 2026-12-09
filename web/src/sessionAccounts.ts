import { useSyncExternalStore } from "react";
import { bridge } from "./api";

/** The account a live session runs on (agent_profile.account.current, the
 * `session_accounts` push). */
export type SessionAccount = {
  connection_id: string;
  pane_id: string;
  session_id: string;
  agent: string;
  /** Its account profile's name; null when not known. */
  account: string | null;
  /** The user's normal configuration: `own`, whose sign-in follows that
   * account; `clauth`, which clauth runs on that account now. */
  via?: "clauth" | "own";
};

export type SessionAccountBoard = ReadonlyMap<string, SessionAccount>;

const keyOf = (connectionId: string, paneId: string) =>
  `${connectionId}\n${paneId}`;

/** A board of a push or a reply (`{panes}`): its panes by connection and
 * pane; the empty board for anything else. */
export function parseSessionAccounts(value: unknown): SessionAccountBoard {
  const panes = (value as { panes?: unknown } | null)?.panes;
  const board = new Map<string, SessionAccount>();
  for (const each of Array.isArray(panes) ? panes : []) {
    const pane = each as SessionAccount | null;
    if (
      !pane ||
      typeof pane.connection_id !== "string" ||
      typeof pane.pane_id !== "string" ||
      typeof pane.agent !== "string"
    )
      continue;
    board.set(keyOf(pane.connection_id, pane.pane_id), {
      connection_id: pane.connection_id,
      pane_id: pane.pane_id,
      session_id: typeof pane.session_id === "string" ? pane.session_id : "",
      agent: pane.agent,
      account: typeof pane.account === "string" ? pane.account : null,
      ...(pane.via === "clauth" || pane.via === "own" ? { via: pane.via } : {}),
    });
  }
  return board;
}

/** How a session's account is said, short ("work", "work (clauth)"); ""
 * when it is not known. */
export function accountTag(account: SessionAccount | undefined): string {
  if (!account?.account) return "";
  return account.via === "clauth"
    ? `${account.account} (clauth)`
    : account.account;
}

/** An agent's name as the interface says it ("Claude", "Codex", "Agy"). */
export function agentName(agent: string): string {
  if (agent === "agy") return "Agy";
  return agent ? agent[0]!.toUpperCase() + agent.slice(1) : "Agent";
}

/** What a session runs, in two parts: the agent it runs now (Herdr's, or
 * conversation mode's after a switch to another agent) and the account,
 * left out when it only repeats the agent (the user's own agy: "Agy").
 * The account is its name alone: who chose it (clauth) is the profile
 * menu's "Running now" and the chip's title. */
export function runningWords(account: SessionAccount | undefined): {
  agent: string;
  account: string;
} | null {
  if (!account) return null;
  const agent = agentName(account.agent);
  const tag = account.account ?? "";
  const repeats =
    !!account.account &&
    account.account.toLowerCase() === agent.toLowerCase() &&
    !account.via;
  return { agent, account: repeats ? "" : tag };
}

/** Its tooltip: where the account comes from. */
export function accountTitle(account: SessionAccount | undefined): string {
  if (!account?.account) return "";
  if (account.via === "own")
    return `Runs on your normal configuration, whose sign-in follows the ${account.account} account now`;
  return account.via === "clauth"
    ? `Runs on your normal configuration, which clauth runs on ${account.account} now`
    : `Runs on the ${account.account} account`;
}

let board: SessionAccountBoard = new Map();
let installed = false;
const listeners = new Set<() => void>();

function set(next: SessionAccountBoard) {
  board = next;
  for (const listener of [...listeners]) listener();
}

async function hydrate() {
  try {
    set(
      parseSessionAccounts(await bridge.call("agent_profile.account.current")),
    );
  } catch {
    // An older server: nothing to say.
  }
}

function install() {
  if (installed) return;
  // A test's stand-in bridge may have none of these.
  if (typeof bridge.onSessionAccounts !== "function") return;
  installed = true;
  bridge.onSessionAccounts((push) => set(parseSessionAccounts(push)));
  bridge.onStatus((status) => {
    if (status === "connected") void hydrate();
  });
  if (bridge.status === "connected") void hydrate();
}

function subscribe(listener: () => void) {
  install();
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Every live session's account, kept current by the server's pushes. */
export function useSessionAccounts(): SessionAccountBoard {
  return useSyncExternalStore(
    subscribe,
    () => board,
    () => board,
  );
}

/** The account a pane's session runs on, if known. */
export function sessionAccountOf(
  accounts: SessionAccountBoard,
  connectionId: string | null | undefined,
  paneId: string,
): SessionAccount | undefined {
  return connectionId ? accounts.get(keyOf(connectionId, paneId)) : undefined;
}

/** For tests: a board as the server would send it. */
export function setSessionAccountsForTest(value: unknown) {
  set(parseSessionAccounts(value));
}

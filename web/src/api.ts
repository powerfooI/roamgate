import {
  validateRemoteSocketPath,
  validateSshDestination,
  validateWindowsSshOptions,
} from "./sshProfileValidation";
import {
  isAssistantSnapshot,
  isAssistantTaskNotification,
  type AssistantSnapshot,
  type AssistantTaskNotification,
} from "../../shared/assistant";
import {
  type BackgroundLane,
  backgroundCallKey,
  createBackgroundLane,
  type RpcCallOptions,
  type RpcLane,
} from "./rpcLanes";
import { RoutedBridge } from "./routedBridge";
import { clearSavedTerminalComposerDrafts } from "./terminalComposer";
import type { MrCachePush } from "../../shared/forge";
import { MR_PUSH_KINDS, type MrReviewsPush } from "../../shared/mrReviews";
import type { WorkPush } from "../../shared/work";
import type { ReviewPush } from "../../shared/review";
import { isReviewSnapshot } from "./reviewValidate";

export type ConnectionStatus = "connecting" | "connected" | "disconnected";

export type ConnectionLifecycleState =
  | "disconnected"
  | "connecting"
  | "ready"
  | "reconnecting"
  | "stopping"
  | "error";

export interface ConnectionSummary {
  id: string;
  label: string;
  source: string;
  is_default: boolean;
  state: ConnectionLifecycleState;
  generation: number;
  error?: { message: string };
  /** Present in profile-aware catalogs; optional during legacy bridge.status transition. */
  type?: "local" | "ssh";
  read_only?: boolean;
  auto_connect?: boolean;
  control_socket_path?: string;
  client_socket_path?: string;
  ssh_destination?: string;
  remote_control_socket_path?: string;
  remote_client_socket_path?: string;
  remote_platform?: "windows";
  remote_herdr_path?: string;
  remote_session?: string;
  /** An SSH profile served through its host's `roamgate node --stdio`. */
  node?: boolean;
}

const CONNECTION_LIFECYCLE_STATES = new Set<ConnectionLifecycleState>([
  "disconnected",
  "connecting",
  "ready",
  "reconnecting",
  "stopping",
  "error",
]);

/** Parse the public catalog boundary without trusting arbitrary WebSocket JSON. */
export function parseConnectionSummary(
  value: unknown,
): ConnectionSummary | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const item = value as Record<string, unknown>;
  if (
    typeof item.id !== "string" ||
    item.id.length === 0 ||
    typeof item.label !== "string" ||
    typeof item.source !== "string" ||
    typeof item.is_default !== "boolean" ||
    typeof item.state !== "string" ||
    !CONNECTION_LIFECYCLE_STATES.has(item.state as ConnectionLifecycleState) ||
    typeof item.generation !== "number" ||
    !Number.isSafeInteger(item.generation) ||
    item.generation < 0
  ) {
    return null;
  }
  if (item.type !== undefined && item.type !== "local" && item.type !== "ssh") {
    return null;
  }
  if (item.type === "local") {
    if (
      typeof item.read_only !== "boolean" ||
      typeof item.auto_connect !== "boolean" ||
      typeof item.control_socket_path !== "string" ||
      !item.control_socket_path ||
      typeof item.client_socket_path !== "string" ||
      !item.client_socket_path ||
      item.ssh_destination !== undefined ||
      item.remote_control_socket_path !== undefined ||
      item.remote_client_socket_path !== undefined ||
      item.remote_platform !== undefined ||
      item.remote_herdr_path !== undefined ||
      item.remote_session !== undefined
    ) {
      return null;
    }
  }
  if (item.type === "ssh") {
    if (
      typeof item.read_only !== "boolean" ||
      typeof item.auto_connect !== "boolean" ||
      item.control_socket_path !== undefined ||
      item.client_socket_path !== undefined
    ) {
      return null;
    }
    try {
      validateWindowsSshOptions(item);
      const destination = validateSshDestination(item.ssh_destination);
      const controlPath = validateRemoteSocketPath(
        item.remote_control_socket_path,
        "Remote control socket",
      );
      const clientPath = validateRemoteSocketPath(
        item.remote_client_socket_path,
        "Remote render socket",
      );
      if (
        (controlPath && clientPath && controlPath === clientPath) ||
        !destination
      )
        return null;
    } catch {
      return null;
    }
  }
  const error =
    item.error &&
    typeof item.error === "object" &&
    !Array.isArray(item.error) &&
    typeof (item.error as { message?: unknown }).message === "string"
      ? { message: (item.error as { message: string }).message }
      : undefined;
  return {
    id: item.id,
    label: item.label,
    source: item.source,
    is_default: item.is_default,
    state: item.state as ConnectionLifecycleState,
    generation: item.generation,
    ...(error ? { error } : {}),
    ...(item.type === "local" || item.type === "ssh"
      ? { type: item.type }
      : {}),
    ...(typeof item.read_only === "boolean"
      ? { read_only: item.read_only }
      : {}),
    ...(item.type === "ssh" && item.node === true ? { node: true } : {}),
    ...(typeof item.auto_connect === "boolean"
      ? { auto_connect: item.auto_connect }
      : {}),
    ...(typeof item.control_socket_path === "string"
      ? { control_socket_path: item.control_socket_path }
      : {}),
    ...(typeof item.client_socket_path === "string"
      ? { client_socket_path: item.client_socket_path }
      : {}),
    ...(typeof item.ssh_destination === "string"
      ? { ssh_destination: item.ssh_destination }
      : {}),
    ...(typeof item.remote_control_socket_path === "string"
      ? { remote_control_socket_path: item.remote_control_socket_path }
      : {}),
    ...(typeof item.remote_client_socket_path === "string"
      ? { remote_client_socket_path: item.remote_client_socket_path }
      : {}),
    ...(item.remote_platform === "windows"
      ? { remote_platform: "windows" as const }
      : {}),
    ...(typeof item.remote_herdr_path === "string"
      ? { remote_herdr_path: item.remote_herdr_path }
      : {}),
    ...(typeof item.remote_session === "string"
      ? { remote_session: item.remote_session }
      : {}),
  };
}

/** A change to the Ranger state, from the state stamped `base`. */
export type AssistantDeltaPush = {
  state_delta: unknown;
  base: unknown;
  stamp: unknown;
};

export interface BridgeHello {
  hello: true;
  socket?: string;
  bridge_protocol_version: number;
  default_connection_id: string;
  capabilities: {
    connection_id?: boolean;
    connection_scoped_http?: boolean;
    connection_runtime_generation?: boolean;
    file_reveal?: boolean;
    /** Task notifications follow Herdr's semantic notifications, not pane status. */
    herdr_task_notifications?: boolean;
    embedded_assistant?: boolean;
    /** The bridge paces its sends by the acknowledgements this page sends. */
    flow_control?: boolean;
    /** The bridge answers topology list reads as changes (see takeList). */
    list_delta?: boolean;
    [key: string]: unknown;
  };
}

export interface HerdrEventMsg {
  connection_id: string;
  connection_generation?: number;
  event: string;
  /** Some Herdr events (e.g. pane.agent_status_changed) omit data.type. */
  data: { type?: string; [k: string]: unknown };
}

export interface TerminalPush {
  connection_id: string;
  connection_generation?: number;
  terminal_id: string;
  width: number;
  height: number;
  full: boolean;
  /** Present only for endpoint full pane repaints; absent on legacy streams. */
  mouse_reporting?: boolean;
  /** Opaque identity from this terminal socket's advertised read-only resolver. */
  link_frame?: string;
  /** Absolute rows of a complete endpoint pane viewport. */
  history?: import("./terminalHistorySelection").TerminalHistoryViewport;
  /** base64-encoded ANSI bytes */
  bytes: string;
}

export interface TerminalClipboardPush {
  connection_id: string;
  connection_generation?: number;
  terminal_id: string;
  /** Standard base64 text emitted by Herdr's Clipboard server message. */
  data: string;
}

export interface PopupStatePush {
  connection_id: string;
  connection_generation?: number;
  popup: {
    terminal_id: string;
    title: string;
    width: { kind: "cells" | "percent"; value: number } | null;
    height: { kind: "cells" | "percent"; value: number } | null;
  } | null;
}

function isValidPopupSize(value: unknown): boolean {
  if (value === null) return true;
  if (!value || typeof value !== "object") return false;
  const size = value as Record<string, unknown>;
  return (
    (size.kind === "cells" || size.kind === "percent") &&
    typeof size.value === "number"
  );
}

function isValidPopupPayload(value: unknown): boolean {
  if (value === null) return true;
  if (!value || typeof value !== "object") return false;
  const popup = value as Record<string, unknown>;
  return (
    typeof popup.terminal_id === "string" &&
    popup.terminal_id.length > 0 &&
    typeof popup.title === "string" &&
    isValidPopupSize(popup.width) &&
    isValidPopupSize(popup.height)
  );
}

export interface TerminalClosedPush {
  connection_id: string;
  connection_generation?: number;
  terminal_id: string;
  reason?: string;
}

/**
 * One interface preference, pushed when any browser changes it. Carries no
 * connection envelope: preferences belong to the Roamgate server, not to a
 * Herdr connection. A null value means the preference was cleared.
 */
export interface UiSettingPush {
  key: string;
  value: unknown;
}

/** One on-demand SSH port forward, as the server currently has it. */
export interface ForwardRecord {
  id: string;
  connection_id: string;
  direction: "local" | "remote";
  remote_port: number;
  local_port: number;
  label?: string;
  state: "starting" | "open" | "failed" | "closed";
  error?: string;
}

export interface BridgeControlMsg {
  type: "pause_connection";
  reason?: string;
}

/**
 * The client generation of a call pinned to its connection
 * (`callConnection`): the page's active connection changing does not
 * reject it.
 */
const PINNED_CALL = -1;

type Pending = {
  resolve: (v: any) => void;
  reject: (e: Error) => void;
  timer: ReturnType<typeof setTimeout> | null;
  connectionId: string | null;
  clientGeneration: number;
  serverRuntimeGeneration: number | null;
};

export function isReviewPush(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  const push = value as Record<string, unknown>;
  if (push.type === "prompts")
    return typeof push.connectionId === "string" && Array.isArray(push.prompts);
  if (push.type === "session") {
    // Down to what the review pane reads unguarded: a malformed one is
    // dropped rather than break the page.
    return isReviewSnapshot(push.snapshot);
  }
  const ids =
    typeof push.sessionId === "string" && typeof push.connectionId === "string";
  if (push.type === "removed") return ids;
  if (push.type === "open")
    return (
      ids &&
      (push.paneId === undefined || typeof push.paneId === "string") &&
      (push.message === undefined || typeof push.message === "string")
    );
  return false;
}

export interface ConnectionClient {
  readonly connectionId: string;
  readonly generation: number;
  readonly serverRuntimeGeneration: number | null;
  /**
   * Advances when the browser switches connection, not when its socket
   * reconnects: what the page shows for a connection outlives a reconnect.
   */
  readonly viewEpoch?: number;
  /** `options.lane` "background" keeps the call out of the user's way. */
  call(
    method: string,
    params?: Record<string, unknown>,
    timeoutMs?: number | null,
    options?: RpcCallOptions,
  ): Promise<any>;
  isCurrent(): boolean;
  acceptsServerGeneration(value: unknown): boolean;
}

const LEGACY_DEFAULT_CONNECTION_ID = "legacy-default";
const RPC_TIMEOUT_MS = 30000;
/** Topology lists the bridge can answer as changes (`list_delta`). */
const LIST_DELTA_METHODS = new Set([
  "workspace.list",
  "tab.list",
  "pane.list",
  "agent.list",
]);
/** A call times out only after this long with nothing at all arriving... */
const RPC_PROGRESS_GRACE_MS = 5000;
/** ...or once it waited this many times its timeout. */
const RPC_TIMEOUT_STRETCH = 6;
const CONNECT_TIMEOUT_MS = 8000;
const HEARTBEAT_INTERVAL_MS = 10000;
/**
 * The shortest silence that may end a connection. A mobile link stalls for
 * tens of seconds and then delivers again over the same socket, which a new
 * one would not do sooner; the window also stretches to several measured
 * round trips (see heartbeatWindowMs).
 */
const HEARTBEAT_TIMEOUT_MS = 20000;
const HEARTBEAT_RTT_FACTOR = 4;
/** Acknowledge received data at least this often while it arrives... */
const FLOW_ACK_DELAY_MS = 100;
/** ...or as soon as this many characters arrived since the last one. */
const FLOW_ACK_CHARS = 32 * 1024;
/** First character of a chunk of a large message (see websocket-send). */
const CHUNK_MARKER = 1;
/**
 * How late a heartbeat deadline may fire before it says more about the page
 * than about the socket: a timer that ran this much past its deadline was
 * held back by a busy (or frozen) main thread, which delays the pong too.
 */
const HEARTBEAT_TIMER_SLACK_MS = 1000;
const MAX_WS_BUFFERED_BYTES = 4 * 1024 * 1024;

export function isBridgeGlobalMethod(method: string): boolean {
  return method.startsWith("bridge.") || method.startsWith("connections.");
}

export async function logoutBrowserSession(): Promise<void> {
  const response = await fetch("/api/logout", {
    method: "POST",
    credentials: "same-origin",
    headers: { "x-roamgate-logout": "1" },
  });
  if (!response.ok) throw new Error("Could not log out. Please try again.");
  clearSavedTerminalComposerDrafts();
  location.replace("/login");
}

function wsUrl(): string {
  const proto = location.protocol === "https:" ? "wss" : "ws";
  return `${proto}://${location.host}/ws`;
}

function parseWorkPush(value: unknown): WorkPush | null {
  if (!value || typeof value !== "object") return null;
  const push = value as Record<string, unknown>;
  const kinds: readonly string[] = ["items", "projects", "item"];
  if (
    !Array.isArray(push.changed) ||
    push.changed.some((kind) => !kinds.includes(kind as string)) ||
    (push.by !== "user" && push.by !== "agent")
  )
    return null;
  return {
    changed: push.changed as WorkPush["changed"],
    by: push.by,
    ...(typeof push.item === "string" ? { item: push.item } : {}),
    ...(typeof push.summary === "string" ? { summary: push.summary } : {}),
  };
}

function parseForgeCachePush(value: unknown): MrCachePush | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const push = value as Record<string, any>;
  if (push.kind === "status" && push.status && typeof push.status === "object")
    return push as MrCachePush;
  if (push.kind === "card" && push.status && typeof push.status === "object")
    return push as MrCachePush;
  if (push.kind === "session" && push.session) return push as MrCachePush;
  return null;
}

function parseMrReviewsPush(value: unknown): MrReviewsPush | null {
  if (!value || typeof value !== "object") return null;
  const push = value as Record<string, unknown>;
  const kinds: readonly string[] = MR_PUSH_KINDS;
  if (
    typeof push.version !== "number" ||
    !Array.isArray(push.order) ||
    push.order.some((key) => typeof key !== "string") ||
    !Array.isArray(push.changed) ||
    push.changed.some((kind) => !kinds.includes(kind as string)) ||
    (push.by !== "user" && push.by !== "agent")
  )
    return null;
  return {
    version: push.version,
    order: push.order as string[],
    changed: push.changed as MrReviewsPush["changed"],
    by: push.by,
    ...(typeof push.summary === "string" ? { summary: push.summary } : {}),
    ...(typeof push.undo === "number" ? { undo: push.undo } : {}),
    ...(push.effort &&
    typeof push.effort === "object" &&
    typeof (push.effort as { id?: unknown }).id === "string"
      ? {
          effort: {
            id: (push.effort as { id: string }).id,
            ...(typeof (push.effort as { journal?: unknown }).journal ===
            "number"
              ? { journal: (push.effort as { journal: number }).journal }
              : {}),
          },
        }
      : {}),
  };
}

function parseUiSettingPush(value: unknown): UiSettingPush | null {
  if (!value || typeof value !== "object") return null;
  const push = value as Record<string, unknown>;
  return typeof push.key === "string" && push.key.length > 0
    ? { key: push.key, value: push.value ?? null }
    : null;
}

function scopedPayload<T extends object>(
  connectionId: unknown,
  connectionGeneration: unknown,
  payload: T,
  requireGeneration: boolean,
): (T & { connection_id: string; connection_generation?: number }) | null {
  if (typeof connectionId !== "string" || connectionId.length === 0) {
    return null;
  }
  const validGeneration =
    typeof connectionGeneration === "number" &&
    Number.isSafeInteger(connectionGeneration) &&
    connectionGeneration >= 0;
  if (requireGeneration && !validGeneration) return null;
  return {
    ...payload,
    connection_id: connectionId,
    ...(validGeneration ? { connection_generation: connectionGeneration } : {}),
  };
}

function isBridgeHello(value: unknown): value is BridgeHello {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const message = value as Record<string, unknown>;
  if (
    message.hello !== true ||
    !Number.isSafeInteger(message.bridge_protocol_version) ||
    typeof message.default_connection_id !== "string" ||
    message.default_connection_id.length === 0 ||
    !message.capabilities ||
    typeof message.capabilities !== "object" ||
    Array.isArray(message.capabilities)
  ) {
    return false;
  }
  for (const field of [
    "connection_id",
    "connection_generation",
    "id",
    "result",
    "error",
    "event",
    "control",
    "terminal",
    "terminal_clipboard",
    "assistant",
    "assistant_notification",
    "review",
  ]) {
    if (Object.prototype.hasOwnProperty.call(message, field)) return false;
  }
  const capabilities = message.capabilities as Record<string, unknown>;
  for (const capability of [
    "connection_id",
    "connection_scoped_http",
    "connection_runtime_generation",
    "herdr_task_notifications",
    "file_reveal",
    "embedded_assistant",
    "flow_control",
    "list_delta",
  ]) {
    const value = capabilities[capability];
    if (value !== undefined && typeof value !== "boolean") return false;
  }
  return true;
}

/** Where a bridge's socket goes, for a socket other than the page's own. */
export interface BridgeSocketOptions {
  /** The socket's URL; the page's own `/ws` without it. */
  url?: () => string;
  /**
   * The server closed the socket for a logout (4001). Without it the page
   * signs out and goes to its login page.
   */
  onLoggedOut?: () => void;
}

/**
 * Client for the local herdr-gui bridge (WebSocket).
 *
 * Downstream RPC: { id, method, params, connection_id }
 * Global RPC:     { id, method, params }
 * Scoped replies and pushes carry a top-level connection_id.
 */
/** A failed call; `code` tells the failures the caller handles apart. */
export class RpcError extends Error {
  constructor(
    message: string,
    readonly code?: string,
  ) {
    super(message);
  }
}

export class Bridge {
  private ws: WebSocket | null = null;
  private seq = 0;
  private pending = new Map<string, Pending>();
  /** Background calls of each connection, a few at a time. */
  private backgroundLanes = new Map<string, BackgroundLane>();
  private eventHandlers = new Set<(e: HerdrEventMsg) => void>();
  private assistantHandlers = new Set<(snapshot: AssistantSnapshot) => void>();
  private assistantDeltaHandlers = new Set<
    (push: AssistantDeltaPush) => void
  >();
  private assistantNotificationHandlers = new Set<
    (notification: AssistantTaskNotification) => void
  >();
  private terminalHandlers = new Set<(t: TerminalPush) => void>();
  private terminalClipboardHandlers = new Set<
    (clipboard: TerminalClipboardPush) => void
  >();
  private terminalClosedHandlers = new Set<
    (closed: TerminalClosedPush) => void
  >();
  private popupHandlers = new Set<(popup: PopupStatePush) => void>();
  private uiSettingsHandlers = new Set<(push: UiSettingPush) => void>();
  private workspaceTreeHandlers = new Set<(tree: unknown) => void>();
  private accountUsageHandlers = new Set<(push: unknown) => void>();
  private sessionAccountsHandlers = new Set<(push: unknown) => void>();
  private mrReviewsHandlers = new Set<(push: MrReviewsPush) => void>();
  private forgeCacheHandlers = new Set<(push: MrCachePush) => void>();
  private workHandlers = new Set<(push: WorkPush) => void>();
  private nativeChatHandlers = new Set<(push: unknown) => void>();
  private nodeOutboxHandlers = new Set<(push: unknown) => void>();
  private forwardsHandlers = new Set<(forwards: ForwardRecord[]) => void>();
  private reviewHandlers = new Set<(push: ReviewPush) => void>();
  private statusHandlers = new Set<(s: ConnectionStatus) => void>();
  private controlHandlers = new Set<(c: BridgeControlMsg) => void>();
  private helloHandlers = new Set<(hello: BridgeHello) => void>();
  private runtimeMovedHandlers = new Set<(connectionId: string) => void>();
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private connectTimer: ReturnType<typeof setTimeout> | null = null;
  private heartbeatTimer: ReturnType<typeof setInterval> | null = null;
  private heartbeatInFlight = false;
  private heartbeatDeadline: ReturnType<typeof setTimeout> | null = null;
  /** Frames received so far; a heartbeat window compares two readings. */
  private inboundCount = 0;
  /** When the last frame arrived (Date.now()). */
  private lastInboundAt = 0;
  /** Smoothed heartbeat round trip, 0 until the first pong. */
  private heartbeatRttMs = 0;
  private flowControl = false;
  private flowReceived = 0;
  private flowReported = 0;
  private flowAckTimer: ReturnType<typeof setTimeout> | null = null;
  /** Chunks of large messages still arriving, by message. */
  private chunkParts = new Map<string, string[]>();
  /** The topology lists read on this socket, by connection and method. */
  private lists = new Map<
    string,
    { stamp: string; result: Record<string, unknown> }
  >();
  private reconnectEnabled = true;
  private _status: ConnectionStatus = "disconnected";
  private _activeConnectionId = LEGACY_DEFAULT_CONNECTION_ID;
  private _clientGeneration = 0;
  private _viewEpoch = 0;
  private _hello: BridgeHello | null = null;
  private helloAcceptedForSocket = false;
  private readonly runtimeGenerations = new Map<string, number>();

  constructor(
    private readonly connectTimeoutMs = CONNECT_TIMEOUT_MS,
    private readonly reconnectDelayMs = 1500,
    private readonly options: BridgeSocketOptions = {},
  ) {}

  get status() {
    return this._status;
  }

  get activeConnectionId() {
    return this._activeConnectionId;
  }

  get clientGeneration() {
    return this._clientGeneration;
  }

  get hello() {
    return this._hello;
  }

  setConnectionRuntimeGenerations(
    connections: Array<Pick<ConnectionSummary, "id" | "generation">>,
  ): void {
    this.runtimeGenerations.clear();
    for (const connection of connections) {
      this.runtimeGenerations.set(connection.id, connection.generation);
    }
  }

  private pushGenerationMatches(
    connectionId: unknown,
    connectionGeneration: unknown,
  ): boolean {
    if (!this.helloAcceptedForSocket) return false;
    if (this._hello?.capabilities?.connection_runtime_generation !== true) {
      return true;
    }
    if (typeof connectionId !== "string") return false;
    const held = this.runtimeGenerations.get(connectionId);
    if (held === connectionGeneration) return true;
    // A push of a runtime newer than the one this page holds (the server
    // reconnected it, or handed its connections between Bun and the Rust
    // core): dropped, but the page reads the catalog again to follow it.
    if (
      held !== undefined &&
      typeof connectionGeneration === "number" &&
      connectionGeneration > held
    )
      this.runtimeMoved(connectionId);
    return false;
  }

  /** A connection's runtime moved on past the generation this page holds. */
  private runtimeMoved(connectionId: string): void {
    for (const handler of this.runtimeMovedHandlers) {
      try {
        handler(connectionId);
      } catch {
        // One listener's failure never blocks the others.
      }
    }
  }

  /**
   * Advance the browser-side routing lease. Scoped requests from the previous
   * lease are rejected so their replies cannot publish into the new session.
   */
  setActiveConnection(connectionId: string): number {
    if (!connectionId) throw new Error("invalid connection_id");
    if (connectionId === this._activeConnectionId)
      return this._clientGeneration;
    this._activeConnectionId = connectionId;
    this._viewEpoch += 1;
    return this.advanceActiveConnectionGeneration();
  }

  /** Invalidate scoped clients after same-ID runtime replacement/reconnect. */
  advanceActiveConnectionGeneration(): number {
    this._clientGeneration += 1;
    this.rejectPending(
      "connection changed during request",
      (pending) =>
        pending.connectionId !== null &&
        pending.clientGeneration !== PINNED_CALL,
    );
    return this._clientGeneration;
  }

  connection(
    connectionId = this._activeConnectionId,
    serverRuntimeGeneration: number | null = null,
  ): ConnectionClient {
    const generation = this._clientGeneration;
    const viewEpoch = this._viewEpoch;
    const requiresRuntimeGeneration = () =>
      this._hello?.capabilities?.connection_runtime_generation === true;
    const acceptsServerGeneration = (value: unknown) =>
      !requiresRuntimeGeneration() ||
      (serverRuntimeGeneration !== null && value === serverRuntimeGeneration);
    const send = (
      method: string,
      params: Record<string, unknown>,
      timeoutMs: number | null,
      lane: RpcLane,
    ): Promise<any> => {
      if (!this.helloAcceptedForSocket) {
        return Promise.reject(new Error("bridge hello is unavailable"));
      }
      if (
        generation !== this._clientGeneration ||
        connectionId !== this._activeConnectionId
      ) {
        return Promise.reject(new Error("connection changed during request"));
      }
      if (
        requiresRuntimeGeneration() &&
        (serverRuntimeGeneration === null ||
          this.runtimeGenerations.get(connectionId) !== serverRuntimeGeneration)
      ) {
        return Promise.reject(
          new Error("connection runtime generation is unavailable"),
        );
      }
      return this.callScoped(
        connectionId,
        generation,
        serverRuntimeGeneration,
        method,
        params,
        timeoutMs,
        lane,
      );
    };
    return {
      connectionId,
      generation,
      serverRuntimeGeneration,
      viewEpoch,
      call: (method, params = {}, timeoutMs = RPC_TIMEOUT_MS, options = {}) => {
        if (options.lane !== "background")
          return send(method, params, timeoutMs, "interactive");
        // Checked again when its turn comes: the connection may have changed.
        return this.backgroundLane(connectionId).run(
          backgroundCallKey(
            `${generation}:${serverRuntimeGeneration}`,
            method,
            params,
          ),
          () => send(method, params, timeoutMs, "background"),
        );
      },
      isCurrent: () =>
        this.helloAcceptedForSocket &&
        generation === this._clientGeneration &&
        connectionId === this._activeConnectionId &&
        (!requiresRuntimeGeneration() ||
          (serverRuntimeGeneration !== null &&
            this.runtimeGenerations.get(connectionId) ===
              serverRuntimeGeneration)),
      acceptsServerGeneration,
    };
  }

  /**
   * Issues a read-only RPC against any ready connection, not necessarily the
   * browser's active lease, bypassing the single-active-connection guard on
   * `connection().call()`. This is how every connection's topology is kept
   * alongside the active one's; mutating RPCs must still go through
   * `connection()` on the active lease so the usual `isCurrent()`/generation
   * checks apply.
   */
  readConnection(
    connectionId: string,
    method: "workspace.list" | "tab.list" | "pane.list" | "agent.list",
  ): Promise<any> {
    if (!this.helloAcceptedForSocket) {
      return Promise.reject(new Error("bridge hello is unavailable"));
    }
    const requiresRuntimeGeneration =
      this._hello?.capabilities?.connection_runtime_generation === true;
    const serverRuntimeGeneration =
      this.runtimeGenerations.get(connectionId) ?? null;
    if (requiresRuntimeGeneration && serverRuntimeGeneration === null) {
      return Promise.reject(
        new Error("connection runtime generation is unavailable"),
      );
    }
    return this.sendCall(
      connectionId,
      this._clientGeneration,
      serverRuntimeGeneration,
      method,
      {},
      RPC_TIMEOUT_MS,
    );
  }

  /**
   * A call on the connection it names, whichever connection the page has
   * active, and kept when the page switches during it: for what lives on
   * its own connection (a review and its comments, images and replies, a
   * Work item's review), so its writes are not refused because the page
   * shows another connection. It fails when that connection's runtime is
   * unknown or changes during the call (its reply's generation is checked).
   */
  callConnection(
    connectionId: string,
    method: string,
    params: Record<string, unknown> = {},
    timeoutMs: number | null = RPC_TIMEOUT_MS,
    options: RpcCallOptions = {},
  ): Promise<any> {
    const send = (lane: RpcLane): Promise<any> => {
      if (!this.helloAcceptedForSocket) {
        return Promise.reject(new Error("bridge hello is unavailable"));
      }
      if (isBridgeGlobalMethod(method)) {
        return Promise.reject(
          new Error(`global RPC cannot use a connection client: ${method}`),
        );
      }
      const serverRuntimeGeneration =
        this.runtimeGenerations.get(connectionId) ?? null;
      if (
        this._hello?.capabilities?.connection_runtime_generation === true &&
        serverRuntimeGeneration === null
      ) {
        return Promise.reject(
          new Error("connection runtime generation is unavailable"),
        );
      }
      return this.sendCall(
        connectionId,
        PINNED_CALL,
        serverRuntimeGeneration,
        method,
        params,
        timeoutMs,
        lane,
        options.idempotencyKey,
      );
    };
    if (options.lane !== "background") return send("interactive");
    return this.backgroundLane(connectionId).run(
      backgroundCallKey(
        `pinned:${this.runtimeGenerations.get(connectionId) ?? null}`,
        method,
        params,
      ),
      () => send("background"),
    );
  }

  private setStatus(s: ConnectionStatus) {
    if (this._status === s) return;
    this._status = s;
    this.statusHandlers.forEach((h) => h(s));
  }

  connect() {
    this.reconnectEnabled = true;
    if (
      this.ws &&
      (this.ws.readyState === WebSocket.OPEN ||
        this.ws.readyState === WebSocket.CONNECTING)
    ) {
      return;
    }
    this.setStatus("connecting");
    let ws: WebSocket;
    try {
      ws = new WebSocket(this.options.url?.() ?? wsUrl());
    } catch {
      this.handleDisconnect(null, "bridge connection could not be opened");
      return;
    }
    this.ws = ws;
    this.helloAcceptedForSocket = false;
    this.resetFlow();
    this.connectTimer = setTimeout(() => {
      if (this.ws !== ws || this.helloAcceptedForSocket) return;
      this.forceReconnect(
        ws.readyState === WebSocket.CONNECTING
          ? "bridge connection timed out"
          : "bridge hello timed out",
      );
    }, this.connectTimeoutMs);

    ws.onopen = () => {
      // A TCP/WebSocket open is not a usable bridge connection. Keep the
      // connecting state and deadline until a valid, unscoped hello arrives.
      if (this.ws !== ws) return;
    };
    ws.onmessage = (ev) => {
      if (this.ws !== ws) return;
      // Every frame counts, a chunk of a large message included: data still
      // arriving keeps the heartbeat from calling the socket dead.
      this.inboundCount++;
      this.lastInboundAt = Date.now();
      const message =
        typeof ev.data === "string" ? this.receiveFrame(ev.data) : ev.data;
      if (message !== null) this.onMessage(message);
    };
    ws.onerror = () => {
      // onclose will handle reconnect.
    };
    ws.onclose = (event) => {
      if (this.ws !== ws) return;
      if (event?.code === 4001 && this.options.onLoggedOut) {
        this.disconnect("logged out");
        this.options.onLoggedOut();
        return;
      }
      if (event?.code === 4001) {
        clearSavedTerminalComposerDrafts();
        this.disconnect("logged out");
        // Clear the shared cookie in every tab before navigating. A close frame
        // can arrive before the initiating tab receives its logout response.
        void logoutBrowserSession().catch(() => location.replace("/login"));
        return;
      }
      this.handleDisconnect(ws, "bridge disconnected");
    };
  }

  disconnect(reason = "bridge connection paused") {
    this.reconnectEnabled = false;
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    const ws = this.ws;
    this.ws = null;
    this._hello = null;
    this.helloAcceptedForSocket = false;
    this.clearConnectTimer();
    this.stopHeartbeat();
    this.advanceActiveConnectionGeneration();
    this.rejectPending(reason);
    if (ws) {
      try {
        ws.close(1000, reason.slice(0, 120));
      } catch {
        // Ignore close errors; the socket is already considered inactive.
      }
    }
    this.setStatus("disconnected");
  }

  private startHeartbeat() {
    if (this.heartbeatTimer) clearInterval(this.heartbeatTimer);
    this.heartbeatTimer = setInterval(() => {
      if (!this.ws || this.ws.readyState !== WebSocket.OPEN) return;
      this.runHeartbeatProbe();
    }, HEARTBEAT_INTERVAL_MS);
  }

  private runHeartbeatProbe() {
    if (this.heartbeatInFlight) return;
    this.heartbeatInFlight = true;
    const sentAt = performance.now();
    // The ping has no RPC timeout of its own: the deadline below decides
    // when silence means a dead socket, and only a real teardown (which
    // rejects every pending call) or the pong ends the probe.
    this.call("bridge.ping", {}, null).then(
      () => {
        const rtt = performance.now() - sentAt;
        this.heartbeatRttMs = this.heartbeatRttMs
          ? this.heartbeatRttMs * 0.75 + rtt * 0.25
          : rtt;
        this.endHeartbeatProbe();
      },
      () => {
        this.endHeartbeatProbe();
      },
    );
    this.armHeartbeatDeadline();
  }

  /**
   * A probe only proves the socket dead when a whole window passed with
   * nothing at all from it while the page was able to notice. A long render
   * keeps queued messages, the pong among them, from being handled in time:
   * the deadline then either fires late (the page was busy) or messages kept
   * arriving during the window (the socket is alive, the page is behind).
   * Either way the probe waits one more window instead of tearing down a
   * live connection, which would remount everything and block the page again.
   */
  private armHeartbeatDeadline() {
    if (this.heartbeatDeadline) clearTimeout(this.heartbeatDeadline);
    const windowStart = performance.now();
    const inboundAtStart = this.inboundCount;
    const windowMs = this.heartbeatWindowMs();
    this.heartbeatDeadline = setTimeout(() => {
      this.heartbeatDeadline = null;
      if (!this.heartbeatInFlight) return;
      const firedLate =
        performance.now() - windowStart > windowMs + HEARTBEAT_TIMER_SLACK_MS;
      if (firedLate || this.inboundCount !== inboundAtStart) {
        this.armHeartbeatDeadline();
        return;
      }
      // A probe can also outlive its socket (rejectPending during
      // handleDisconnect ends it, but guard anyway). Only a live connection
      // may be force-reconnected; otherwise the extra handleDisconnect would
      // advance the client generation a second time without a status
      // transition, silently desyncing every generation-scoped client
      // captured at the first transition.
      if (this._status === "connected") {
        this.forceReconnect("bridge heartbeat timed out");
      }
    }, windowMs);
  }

  /** A silence window several round trips long, never under the minimum. */
  heartbeatWindowMs(): number {
    return Math.max(
      HEARTBEAT_TIMEOUT_MS,
      Math.round(HEARTBEAT_RTT_FACTOR * this.heartbeatRttMs),
    );
  }

  /**
   * A topology list as the bridge answered it: whole and stamped, kept for
   * the next read, or as the changes since the kept one, applied to it.
   */
  private takeList(key: string, value: unknown): unknown {
    if (!value || typeof value !== "object") return value;
    const answer = value as Record<string, unknown>;
    const delta = answer.list_delta as
      | {
          base?: unknown;
          stamp?: unknown;
          array?: unknown;
          id?: unknown;
          rest?: unknown;
          order?: unknown;
          upsert?: unknown;
        }
      | undefined;
    if (!delta) {
      if (typeof answer.list_stamp === "string")
        this.lists.set(key, { stamp: answer.list_stamp, result: answer });
      return value;
    }
    const held = this.lists.get(key);
    const array = typeof delta.array === "string" ? delta.array : "";
    const idField = typeof delta.id === "string" ? delta.id : "";
    const before = held?.result[array];
    if (
      !held ||
      held.stamp !== delta.base ||
      typeof delta.stamp !== "string" ||
      !Array.isArray(before) ||
      !Array.isArray(delta.order) ||
      !Array.isArray(delta.upsert)
    ) {
      this.lists.delete(key);
      throw new Error("list changes arrived without the list they change");
    }
    const byId = new Map<unknown, unknown>();
    for (const item of before)
      byId.set((item as Record<string, unknown>)[idField], item);
    for (const item of delta.upsert)
      byId.set((item as Record<string, unknown>)?.[idField], item);
    const items = delta.order.map((id) => byId.get(id));
    if (items.some((item) => item === undefined)) {
      this.lists.delete(key);
      throw new Error("list changes name an item the list lacks");
    }
    const result = {
      ...(delta.rest && typeof delta.rest === "object" ? delta.rest : {}),
      [array]: items,
    } as Record<string, unknown>;
    this.lists.set(key, { stamp: delta.stamp, result });
    return result;
  }

  private resetFlow() {
    this.flowControl = false;
    this.flowReceived = 0;
    this.flowReported = 0;
    this.chunkParts.clear();
    // The bridge keeps the versions it gave per socket.
    this.lists.clear();
    if (this.flowAckTimer) clearTimeout(this.flowAckTimer);
    this.flowAckTimer = null;
  }

  /**
   * Counts a frame for flow control and reassembles chunked messages.
   * Returns the message to handle, or null while a message is incomplete.
   */
  private receiveFrame(data: string): string | null {
    this.flowReceived += data.length;
    this.scheduleFlowAck();
    if (data.charCodeAt(0) !== CHUNK_MARKER) return data;
    // "\u0001<id>:<last>:<text>"
    const idEnd = data.indexOf(":", 1);
    if (idEnd < 0 || data[idEnd + 2] !== ":") return null;
    const id = data.slice(1, idEnd);
    const last = data[idEnd + 1] === "1";
    const text = data.slice(idEnd + 3);
    const parts = this.chunkParts.get(id);
    if (!last) {
      if (parts) parts.push(text);
      else this.chunkParts.set(id, [text]);
      return null;
    }
    this.chunkParts.delete(id);
    return parts ? parts.join("") + text : text;
  }

  private scheduleFlowAck() {
    if (!this.flowControl) return;
    if (this.flowReceived - this.flowReported >= FLOW_ACK_CHARS) {
      this.sendFlowAck();
      return;
    }
    if (this.flowAckTimer) return;
    this.flowAckTimer = setTimeout(() => {
      this.flowAckTimer = null;
      this.sendFlowAck();
    }, FLOW_ACK_DELAY_MS);
  }

  private sendFlowAck() {
    if (this.flowAckTimer) {
      clearTimeout(this.flowAckTimer);
      this.flowAckTimer = null;
    }
    const ws = this.ws;
    if (!this.flowControl || !ws || ws.readyState !== WebSocket.OPEN) return;
    if (this.flowReported === this.flowReceived) return;
    this.flowReported = this.flowReceived;
    try {
      ws.send(`{"ack":${this.flowReceived}}`);
    } catch {
      // The close event reconnects.
    }
  }

  private endHeartbeatProbe() {
    this.heartbeatInFlight = false;
    if (!this.heartbeatDeadline) return;
    clearTimeout(this.heartbeatDeadline);
    this.heartbeatDeadline = null;
  }

  /**
   * Probes a seemingly connected socket right away. Mobile operating systems
   * can kill the WebSocket while the page is frozen without ever delivering
   * a close event, so on a foreground resume the next scheduled heartbeat
   * tick would be the first time a dead connection is noticed.
   */
  probeConnectionNow() {
    if (this._status !== "connected") return;
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) {
      // The close event never fired (the OS froze the page first), so drop
      // the stale socket instead of waiting for the heartbeat interval.
      this.forceReconnect("bridge socket is no longer open");
      return;
    }
    this.runHeartbeatProbe();
  }

  private stopHeartbeat() {
    this.endHeartbeatProbe();
    if (!this.heartbeatTimer) return;
    clearInterval(this.heartbeatTimer);
    this.heartbeatTimer = null;
  }

  private clearConnectTimer() {
    if (!this.connectTimer) return;
    clearTimeout(this.connectTimer);
    this.connectTimer = null;
  }

  private rejectPending(
    message: string,
    predicate: (pending: Pending) => boolean = () => true,
  ) {
    for (const [id, pending] of this.pending) {
      if (!predicate(pending)) continue;
      if (pending.timer !== null) clearTimeout(pending.timer);
      pending.reject(new Error(message));
      this.pending.delete(id);
    }
  }

  private handleDisconnect(ws: WebSocket | null, reason: string) {
    if (ws && this.ws !== ws) return;
    // Defense in depth: once fully torn down, handleDisconnect is
    // idempotent. Stale close events are filtered by the socket-identity
    // check above and the heartbeat probe only force-reconnects a live
    // connection, but no current or future forceReconnect path may advance
    // the client generation twice without a status transition: listeners
    // captured the first advance and would never learn the second.
    if (!ws && this.ws === null && this._status === "disconnected") return;
    this.ws = null;
    this._hello = null;
    this.helloAcceptedForSocket = false;
    this.clearConnectTimer();
    this.stopHeartbeat();
    this.advanceActiveConnectionGeneration();
    this.setStatus("disconnected");
    this.rejectPending(reason);
    if (this.reconnectEnabled && !this.reconnectTimer) {
      this.reconnectTimer = setTimeout(() => {
        this.reconnectTimer = null;
        this.connect();
      }, this.reconnectDelayMs);
    }
  }

  private forceReconnect(reason: string) {
    const ws = this.ws;
    if (ws) {
      try {
        ws.close(4000, reason.slice(0, 120));
      } catch {
        // Some browsers throw if the close reason is not accepted.
      }
    }
    this.handleDisconnect(ws, reason);
  }

  private onMessage(raw: string) {
    let parsed: unknown;
    try {
      parsed = JSON.parse(raw);
    } catch {
      return;
    }
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return;
    // pi-lens-ignore: no-unsafe-dictionary-any
    const msg = parsed as Record<string, any>;
    const owns = (field: string) =>
      Object.prototype.hasOwnProperty.call(msg, field);
    const hasHello = owns("hello");
    const hasReply = owns("id") || owns("result") || owns("error");
    const hasEvent = owns("event");
    const hasTerminal = owns("terminal");
    const hasClipboard = owns("terminal_clipboard");
    const hasTerminalClosed = owns("terminal_closed");
    const hasPopup = owns("popup");
    const hasUiSettings = owns("ui_settings");
    const hasWorkspaceTree = owns("workspace_tree");
    const hasAccountUsage = owns("account_usage");
    const hasSessionAccounts = owns("session_accounts");
    const hasMrReviews = owns("mr_reviews");
    const hasWork = owns("work");
    const hasNativeChat = owns("native_chat");
    const hasNodeOutbox = owns("node_outbox");
    const hasForgeCache = owns("forge_cache");
    const hasForwards = owns("forwards");
    const hasReview = owns("review");
    const hasControl = owns("control");
    const hasAssistant = owns("assistant");
    const hasAssistantNotification = owns("assistant_notification");
    const kindCount = [
      hasHello,
      hasReply,
      hasEvent,
      hasTerminal,
      hasClipboard,
      hasTerminalClosed,
      hasPopup,
      hasUiSettings,
      hasWorkspaceTree,
      hasAccountUsage,
      hasSessionAccounts,
      hasMrReviews,
      hasWork,
      hasNativeChat,
      hasNodeOutbox,
      hasForgeCache,
      hasForwards,
      hasReview,
      hasControl,
      hasAssistant,
      hasAssistantNotification,
    ].filter(Boolean).length;
    if (kindCount !== 1) return;

    if (hasHello) {
      if (this.helloAcceptedForSocket || !isBridgeHello(msg)) return;
      this.helloAcceptedForSocket = true;
      this._hello = msg;
      this.clearConnectTimer();
      // The first acknowledgement turns pacing on: send it before anything
      // the hello handlers request.
      this.flowControl = msg.capabilities.flow_control === true;
      this.sendFlowAck();
      if (this._activeConnectionId === LEGACY_DEFAULT_CONNECTION_ID) {
        this.setActiveConnection(msg.default_connection_id);
      }
      this.helloHandlers.forEach((handler) => handler(msg));
      this.setStatus("connected");
      if (this.reconnectTimer) {
        clearTimeout(this.reconnectTimer);
        this.reconnectTimer = null;
      }
      this.startHeartbeat();
      return;
    }

    if (!this.helloAcceptedForSocket) return;

    if (hasAssistant) {
      if (
        this._hello?.capabilities.embedded_assistant !== true ||
        owns("connection_id") ||
        owns("connection_generation")
      )
        return;
      // A change to the state this socket was given (see assistant.ts).
      if (
        msg.assistant &&
        typeof msg.assistant === "object" &&
        "state_delta" in msg.assistant
      ) {
        this.assistantDeltaHandlers.forEach((handler) =>
          handler(msg.assistant as AssistantDeltaPush),
        );
        return;
      }
      if (!isAssistantSnapshot(msg.assistant)) return;
      this.assistantHandlers.forEach((handler) => handler(msg.assistant));
      return;
    }

    if (hasAssistantNotification) {
      if (
        this._hello?.capabilities.embedded_assistant !== true ||
        owns("connection_id") ||
        owns("connection_generation") ||
        !isAssistantTaskNotification(msg.assistant_notification)
      )
        return;
      this.assistantNotificationHandlers.forEach((handler) =>
        handler(msg.assistant_notification),
      );
      return;
    }

    if (hasReply) {
      const hasResult = owns("result");
      const hasError = owns("error");
      if (
        typeof msg.id !== "string" ||
        !this.pending.has(msg.id) ||
        hasResult === hasError
      ) {
        return;
      }
      const pending = this.pending.get(msg.id)!;
      this.pending.delete(msg.id);
      if (pending.timer !== null) clearTimeout(pending.timer);
      const requiresRuntimeGeneration =
        this._hello?.capabilities?.connection_runtime_generation === true;
      if (
        pending.connectionId === null &&
        (owns("connection_id") || owns("connection_generation"))
      ) {
        pending.reject(
          new Error("global response contains connection identity"),
        );
      } else if (
        pending.connectionId !== null &&
        msg.connection_id !== pending.connectionId
      ) {
        pending.reject(new Error("response connection_id mismatch"));
      } else if (
        pending.connectionId !== null &&
        requiresRuntimeGeneration &&
        msg.connection_generation !== pending.serverRuntimeGeneration
      ) {
        pending.reject(new Error("response connection_generation mismatch"));
      } else if (
        pending.connectionId !== null &&
        pending.clientGeneration !== PINNED_CALL &&
        pending.clientGeneration !== this._clientGeneration
      ) {
        pending.reject(new Error("connection changed during request"));
      } else if (
        hasError &&
        (!msg.error ||
          typeof msg.error !== "object" ||
          typeof msg.error.message !== "string")
      ) {
        pending.reject(new Error("invalid error response"));
      } else if (hasError) {
        // The server has another runtime for that connection than the one
        // this call held (a push of it may have been missed): read the
        // catalog again, as a newer generation's push does.
        if (
          pending.connectionId !== null &&
          msg.error.message.startsWith("connection generation changed:") &&
          this.runtimeGenerations.get(pending.connectionId) ===
            pending.serverRuntimeGeneration
        )
          this.runtimeMoved(pending.connectionId);
        pending.reject(
          new RpcError(
            msg.error.message,
            typeof msg.error.code === "string" ? msg.error.code : undefined,
          ),
        );
      } else {
        pending.resolve(msg.result);
      }
      return;
    }

    if (hasEvent) {
      if (
        typeof msg.event !== "string" ||
        !msg.data ||
        typeof msg.data !== "object" ||
        Array.isArray(msg.data) ||
        !this.pushGenerationMatches(
          msg.connection_id,
          msg.connection_generation,
        )
      ) {
        return;
      }
      const event = scopedPayload(
        msg.connection_id,
        msg.connection_generation,
        { event: msg.event, data: msg.data },
        this._hello?.capabilities?.connection_runtime_generation === true,
      );
      if (event) this.eventHandlers.forEach((handler) => handler(event));
      return;
    }

    if (hasTerminal) {
      if (
        !msg.terminal ||
        typeof msg.terminal !== "object" ||
        typeof msg.terminal.terminal_id !== "string" ||
        msg.terminal.terminal_id.length === 0 ||
        typeof msg.terminal.width !== "number" ||
        !Number.isSafeInteger(msg.terminal.width) ||
        msg.terminal.width < 0 ||
        typeof msg.terminal.height !== "number" ||
        !Number.isSafeInteger(msg.terminal.height) ||
        msg.terminal.height < 0 ||
        typeof msg.terminal.full !== "boolean" ||
        typeof msg.terminal.bytes !== "string" ||
        !this.pushGenerationMatches(
          msg.connection_id,
          msg.connection_generation,
        )
      ) {
        return;
      }
      const terminal = scopedPayload(
        msg.connection_id,
        msg.connection_generation,
        msg.terminal,
        this._hello?.capabilities?.connection_runtime_generation === true,
      );
      if (terminal) {
        this.terminalHandlers.forEach((handler) => handler(terminal));
      }
      return;
    }

    if (hasClipboard) {
      if (
        !msg.terminal_clipboard ||
        typeof msg.terminal_clipboard !== "object" ||
        typeof msg.terminal_clipboard.terminal_id !== "string" ||
        msg.terminal_clipboard.terminal_id.length === 0 ||
        typeof msg.terminal_clipboard.data !== "string" ||
        !this.pushGenerationMatches(
          msg.connection_id,
          msg.connection_generation,
        )
      ) {
        return;
      }
      const clipboard = scopedPayload(
        msg.connection_id,
        msg.connection_generation,
        msg.terminal_clipboard,
        this._hello?.capabilities?.connection_runtime_generation === true,
      );
      if (clipboard) {
        this.terminalClipboardHandlers.forEach((handler) => handler(clipboard));
      }
      return;
    }

    if (hasTerminalClosed) {
      if (
        !msg.terminal_closed ||
        typeof msg.terminal_closed !== "object" ||
        typeof msg.terminal_closed.terminal_id !== "string" ||
        msg.terminal_closed.terminal_id.length === 0 ||
        !this.pushGenerationMatches(
          msg.connection_id,
          msg.connection_generation,
        )
      ) {
        return;
      }
      const closed = scopedPayload(
        msg.connection_id,
        msg.connection_generation,
        msg.terminal_closed,
        this._hello?.capabilities?.connection_runtime_generation === true,
      );
      if (closed) {
        this.terminalClosedHandlers.forEach((handler) => handler(closed));
      }
      return;
    }

    if (hasPopup) {
      if (
        !isValidPopupPayload(msg.popup) ||
        !this.pushGenerationMatches(
          msg.connection_id,
          msg.connection_generation,
        )
      ) {
        return;
      }
      const popup = scopedPayload(
        msg.connection_id,
        msg.connection_generation,
        { popup: msg.popup },
        this._hello?.capabilities?.connection_runtime_generation === true,
      );
      if (popup) this.popupHandlers.forEach((handler) => handler(popup));
      return;
    }

    if (hasReview) {
      // Machine-wide like forwards: the review store filters by connection,
      // and an agent may raise a review on a connection this tab is not on.
      if (isReviewPush(msg.review)) {
        const push = msg.review as ReviewPush;
        this.reviewHandlers.forEach((handler) => handler(push));
      }
      return;
    }

    if (hasForwards) {
      // Machine-wide, like the preferences push: a forward opened in one tab
      // is listed in every tab, whichever connection is active there.
      if (Array.isArray(msg.forwards)) {
        const forwards = msg.forwards as ForwardRecord[];
        this.forwardsHandlers.forEach((handler) => handler(forwards));
      }
      return;
    }

    if (hasMrReviews) {
      // Server-wide: the user's order of the reviews inbox, whichever
      // connection this page shows.
      const push = parseMrReviewsPush(msg.mr_reviews);
      if (push) this.mrReviewsHandlers.forEach((handler) => handler(push));
      return;
    }

    if (hasForgeCache) {
      // Server-wide: what one device refreshed, every device shows.
      const push = parseForgeCachePush(msg.forge_cache);
      if (push) this.forgeCacheHandlers.forEach((handler) => handler(push));
      return;
    }

    if (hasWork) {
      // Server-wide: the Work board, whichever connection this page shows.
      const push = parseWorkPush(msg.work);
      if (push) this.workHandlers.forEach((handler) => handler(push));
      return;
    }

    if (hasNativeChat) {
      this.nativeChatHandlers.forEach((handler) => handler(msg.native_chat));
      return;
    }

    if (hasNodeOutbox) {
      // A node's own: its queue of writes for its home changed.
      this.nodeOutboxHandlers.forEach((handler) => handler(msg.node_outbox));
      return;
    }

    if (hasSessionAccounts) {
      // Server-wide: the account each live session runs on.
      this.sessionAccountsHandlers.forEach((handler) =>
        handler(msg.session_accounts),
      );
      return;
    }

    if (hasAccountUsage) {
      // Server-wide: every account's usage, whichever connection shows.
      this.accountUsageHandlers.forEach((handler) =>
        handler(msg.account_usage),
      );
      return;
    }

    if (hasWorkspaceTree) {
      // Server-wide, like interface preferences: whichever connection shows.
      this.workspaceTreeHandlers.forEach((handler) =>
        handler(msg.workspace_tree),
      );
      return;
    }

    if (hasUiSettings) {
      // Accepted regardless of the active Herdr connection: the preference
      // belongs to the Roamgate server that served this page.
      const push = parseUiSettingPush(msg.ui_settings);
      if (push) this.uiSettingsHandlers.forEach((handler) => handler(push));
      return;
    }

    if (
      msg.control &&
      typeof msg.control === "object" &&
      typeof msg.control.type === "string"
    ) {
      this.controlHandlers.forEach((handler) =>
        handler(msg.control as BridgeControlMsg),
      );
    }
  }

  private sendCall(
    connectionId: string | null,
    clientGeneration: number,
    serverRuntimeGeneration: number | null,
    method: string,
    params: Record<string, unknown>,
    timeoutMs: number | null,
    lane: RpcLane = "interactive",
    idempotencyKey?: string,
  ): Promise<any> {
    const ws = this.ws;
    if (!ws || ws.readyState !== WebSocket.OPEN) {
      return Promise.reject(new Error("not connected to bridge"));
    }
    if (ws.bufferedAmount > MAX_WS_BUFFERED_BYTES) {
      this.forceReconnect("bridge send buffer is full");
      return Promise.reject(new Error("bridge send buffer is full"));
    }
    const id = `c${++this.seq}_${Date.now().toString(36)}`;
    const listKey =
      connectionId !== null &&
      LIST_DELTA_METHODS.has(method) &&
      this._hello?.capabilities?.list_delta === true
        ? `${connectionId}\0${method}`
        : null;
    if (listKey)
      params = { ...params, since: this.lists.get(listKey)?.stamp ?? null };
    return new Promise((resolveCall, reject) => {
      const resolve = listKey
        ? (value: unknown) => {
            try {
              resolveCall(this.takeList(listKey, value));
            } catch (error) {
              reject(error as Error);
            }
          }
        : resolveCall;
      const startedAt = Date.now();
      // A reply on a slow link arrives behind whatever was sent before it:
      // while frames keep arriving the call waits on, up to a few times its
      // timeout, instead of failing and being asked (and sent) again.
      const arm = (delayMs: number): ReturnType<typeof setTimeout> =>
        setTimeout(() => {
          const entry = this.pending.get(id);
          if (!entry || timeoutMs === null) return;
          const now = Date.now();
          if (
            now - this.lastInboundAt < RPC_PROGRESS_GRACE_MS &&
            now - startedAt < timeoutMs * RPC_TIMEOUT_STRETCH
          ) {
            entry.timer = arm(RPC_PROGRESS_GRACE_MS);
            return;
          }
          this.pending.delete(id);
          reject(new Error(`timeout: ${method}`));
        }, delayMs);
      const timer = timeoutMs === null ? null : arm(timeoutMs);
      this.pending.set(id, {
        resolve,
        reject,
        timer,
        connectionId,
        clientGeneration,
        serverRuntimeGeneration,
      });
      try {
        ws.send(
          JSON.stringify({
            id,
            method,
            params,
            ...(lane === "background" ? { lane } : {}),
            ...(idempotencyKey ? { idempotency_key: idempotencyKey } : {}),
            ...(connectionId === null
              ? {}
              : {
                  connection_id: connectionId,
                  ...(serverRuntimeGeneration === null
                    ? {}
                    : { connection_generation: serverRuntimeGeneration }),
                }),
          }),
        );
      } catch (error) {
        if (timer !== null) clearTimeout(timer);
        this.pending.delete(id);
        this.forceReconnect("bridge send failed");
        reject(error as Error);
      }
    });
  }

  private callScoped(
    connectionId: string,
    generation: number,
    serverRuntimeGeneration: number | null,
    method: string,
    params: Record<string, unknown>,
    timeoutMs: number | null,
    lane: RpcLane = "interactive",
  ): Promise<any> {
    if (isBridgeGlobalMethod(method)) {
      return Promise.reject(
        new Error(`global RPC cannot use a connection client: ${method}`),
      );
    }
    return this.sendCall(
      connectionId,
      generation,
      serverRuntimeGeneration,
      method,
      params,
      timeoutMs,
      lane,
    );
  }

  private backgroundLane(scope: string): BackgroundLane {
    let lane = this.backgroundLanes.get(scope);
    if (!lane) {
      lane = createBackgroundLane();
      this.backgroundLanes.set(scope, lane);
    }
    return lane;
  }

  /**
   * Compatibility entry point. Global methods remain global; every downstream
   * method is explicitly scoped to the current browser routing lease.
   */
  call(
    method: string,
    params: Record<string, unknown> = {},
    timeoutMs: number | null = RPC_TIMEOUT_MS,
    options: RpcCallOptions = {},
  ): Promise<any> {
    if (options.lane !== "background")
      return this.callNow(
        method,
        params,
        timeoutMs,
        "interactive",
        options.idempotencyKey,
      );
    if (!isBridgeGlobalMethod(method))
      return this.connection(
        this._activeConnectionId,
        this.runtimeGenerations.get(this._activeConnectionId) ?? null,
      ).call(method, params, timeoutMs, options);
    return this.backgroundLane("\u0000bridge").run(
      backgroundCallKey(String(this._clientGeneration), method, params),
      () => this.callNow(method, params, timeoutMs, "background"),
    );
  }

  private callNow(
    method: string,
    params: Record<string, unknown>,
    timeoutMs: number | null,
    lane: RpcLane,
    idempotencyKey?: string,
  ): Promise<any> {
    if (isBridgeGlobalMethod(method)) {
      return this.sendCall(
        null,
        this._clientGeneration,
        null,
        method,
        params,
        timeoutMs,
        lane,
        idempotencyKey,
      );
    }
    if (!this.helloAcceptedForSocket) {
      return Promise.reject(new Error("bridge hello is unavailable"));
    }
    const serverRuntimeGeneration =
      this._hello?.capabilities?.connection_runtime_generation === true
        ? (this.runtimeGenerations.get(this._activeConnectionId) ?? null)
        : null;
    if (
      this._hello?.capabilities?.connection_runtime_generation === true &&
      serverRuntimeGeneration === null
    ) {
      return Promise.reject(
        new Error("connection runtime generation is unavailable"),
      );
    }
    return this.callScoped(
      this._activeConnectionId,
      this._clientGeneration,
      serverRuntimeGeneration,
      method,
      params,
      timeoutMs,
      lane,
    );
  }

  onHello(cb: (hello: BridgeHello) => void): () => void {
    this.helloHandlers.add(cb);
    if (this._hello) cb(this._hello);
    return () => this.helloHandlers.delete(cb);
  }

  /**
   * The server runs a newer runtime of a connection than the one this page
   * holds: told by a push of it, or a call refused for the old one.
   */
  onRuntimeMoved(cb: (connectionId: string) => void): () => void {
    this.runtimeMovedHandlers.add(cb);
    return () => this.runtimeMovedHandlers.delete(cb);
  }

  onEvent(cb: (event: HerdrEventMsg) => void): () => void {
    this.eventHandlers.add(cb);
    return () => this.eventHandlers.delete(cb);
  }

  onAssistant(cb: (snapshot: AssistantSnapshot) => void): () => void {
    this.assistantHandlers.add(cb);
    return () => this.assistantHandlers.delete(cb);
  }

  onAssistantDelta(cb: (push: AssistantDeltaPush) => void): () => void {
    this.assistantDeltaHandlers.add(cb);
    return () => this.assistantDeltaHandlers.delete(cb);
  }

  onAssistantNotification(
    cb: (notification: AssistantTaskNotification) => void,
  ): () => void {
    this.assistantNotificationHandlers.add(cb);
    return () => this.assistantNotificationHandlers.delete(cb);
  }

  onTerminal(cb: (terminal: TerminalPush) => void): () => void {
    this.terminalHandlers.add(cb);
    return () => this.terminalHandlers.delete(cb);
  }

  onTerminalClipboard(
    cb: (clipboard: TerminalClipboardPush) => void,
  ): () => void {
    this.terminalClipboardHandlers.add(cb);
    return () => this.terminalClipboardHandlers.delete(cb);
  }

  onPopup(cb: (popup: PopupStatePush) => void): () => void {
    this.popupHandlers.add(cb);
    return () => this.popupHandlers.delete(cb);
  }

  onReview(cb: (push: ReviewPush) => void): () => void {
    this.reviewHandlers.add(cb);
    return () => this.reviewHandlers.delete(cb);
  }

  onForwards(cb: (forwards: ForwardRecord[]) => void): () => void {
    this.forwardsHandlers.add(cb);
    return () => this.forwardsHandlers.delete(cb);
  }

  /** The server's MR cache learned a new answer (a chip, card or session). */
  onForgeCache(cb: (push: MrCachePush) => void): () => void {
    this.forgeCacheHandlers.add(cb);
    return () => this.forgeCacheHandlers.delete(cb);
  }

  /** The user's order, pins or removals of the reviews inbox changed. */
  onMrReviews(cb: (push: MrReviewsPush) => void): () => void {
    this.mrReviewsHandlers.add(cb);
    return () => this.mrReviewsHandlers.delete(cb);
  }

  /** The Work board changed (an item, the items, the projects). */
  onWork(cb: (push: WorkPush) => void): () => void {
    this.workHandlers.add(cb);
    return () => this.workHandlers.delete(cb);
  }

  /** On a node's socket: its outbox of writes for its home changed. */
  onNativeChat(cb: (push: unknown) => void): () => void {
    this.nativeChatHandlers.add(cb);
    return () => this.nativeChatHandlers.delete(cb);
  }

  onNodeOutbox(cb: (push: unknown) => void): () => void {
    this.nodeOutboxHandlers.add(cb);
    return () => this.nodeOutboxHandlers.delete(cb);
  }

  /** The Workspaces arrangement changed (unvalidated: the reader parses it). */
  onWorkspaceTree(cb: (tree: unknown) => void): () => void {
    this.workspaceTreeHandlers.add(cb);
    return () => this.workspaceTreeHandlers.delete(cb);
  }

  /** The account each live session runs on (`session_accounts` pushes). */
  onSessionAccounts(cb: (push: unknown) => void): () => void {
    this.sessionAccountsHandlers.add(cb);
    return () => this.sessionAccountsHandlers.delete(cb);
  }

  /** What changed of the accounts' usage (`account_usage` pushes). */
  onAccountUsage(cb: (push: unknown) => void): () => void {
    this.accountUsageHandlers.add(cb);
    return () => this.accountUsageHandlers.delete(cb);
  }

  onUiSetting(cb: (push: UiSettingPush) => void): () => void {
    this.uiSettingsHandlers.add(cb);
    return () => this.uiSettingsHandlers.delete(cb);
  }

  onTerminalClosed(cb: (closed: TerminalClosedPush) => void): () => void {
    this.terminalClosedHandlers.add(cb);
    return () => this.terminalClosedHandlers.delete(cb);
  }

  onStatus(cb: (status: ConnectionStatus) => void): () => void {
    this.statusHandlers.add(cb);
    cb(this._status);
    return () => this.statusHandlers.delete(cb);
  }

  onControl(cb: (control: BridgeControlMsg) => void): () => void {
    this.controlHandlers.add(cb);
    return () => this.controlHandlers.delete(cb);
  }
}

/**
 * The page's bridge: one socket to the server that served the page, and on
 * a page a Roamgate node served, a second one to its home (routedBridge.ts).
 */
export const bridge = new RoutedBridge(
  (options) => new Bridge(CONNECT_TIMEOUT_MS, 1500, options),
);

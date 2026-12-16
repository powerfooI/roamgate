import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { Bridge, type ConnectionStatus, type TerminalPush } from "./api";
import { isPageHttpOrigin, routeHttpUrl, setHttpRouter } from "./httpRoute";
import { copyKey } from "./nodeOffline";
import {
  conversationHolds,
  heldEntries,
  heldInAgentList,
  missesSession,
  nodeServesEvent,
  nodeServesMethod,
  paneAgentRead,
  parseNodeAdvertisement,
  sharesSiteWithHome,
  withHeldEntries,
} from "./nodeRouting";
import {
  HOME_UNREACHABLE_MESSAGE,
  type HomeProbe,
  RoutedBridge,
} from "./routedBridge";

const HOME = "https://home.example.ts.net";
const PAGE = "https://mac.example.ts.net";

type Sent = {
  id: string;
  method: string;
  params: Record<string, unknown>;
  connection_id?: string;
  connection_generation?: number;
  idempotency_key?: string;
};

class FakeSocket {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSING = 2;
  static readonly CLOSED = 3;
  static all: FakeSocket[] = [];

  readyState = FakeSocket.OPEN;
  bufferedAmount = 0;
  sent: Sent[] = [];
  /** Methods this socket answers by itself, as soon as they are sent. */
  answers = new Map<string, (params: Record<string, any>) => unknown>();
  onopen: (() => void) | null = null;
  onmessage: ((event: MessageEvent) => void) | null = null;
  onerror: (() => void) | null = null;
  onclose: ((event?: { code: number }) => void) | null = null;

  constructor(readonly url: string) {
    FakeSocket.all.push(this);
  }

  send(data: string) {
    const message = JSON.parse(data);
    if ("ack" in message) return;
    this.sent.push(message);
    if (message.method === "bridge.ping")
      this.receive({ id: message.id, result: {} });
    const answer = this.answers.get(message.method);
    if (answer)
      queueMicrotask(() => {
        const envelope =
          message.connection_id === undefined
            ? {}
            : {
                connection_id: message.connection_id,
                connection_generation: message.connection_generation,
              };
        try {
          this.receive({
            id: message.id,
            result: answer(message.params),
            ...envelope,
          });
        } catch (error) {
          this.receive({
            id: message.id,
            error: { message: (error as Error).message },
            ...envelope,
          });
        }
      });
  }

  close(code = 1000) {
    if (this.readyState === FakeSocket.CLOSED) return;
    this.readyState = FakeSocket.CLOSED;
    this.onclose?.({ code });
  }

  receive(message: Record<string, unknown>) {
    this.onmessage?.({ data: JSON.stringify(message) } as MessageEvent);
  }

  hello(node?: Record<string, unknown>) {
    this.receive({
      hello: true,
      bridge_protocol_version: 2,
      default_connection_id: node ? "local" : "desktop",
      capabilities: {
        connection_id: true,
        connection_runtime_generation: true,
      },
      ...(node ? { node } : {}),
    });
  }

  /** The last call of `method` sent on this socket. */
  last(method: string): Sent | undefined {
    const calls = this.sent.filter((call) => call.method === method);
    return calls[calls.length - 1];
  }

  reply(method: string, result: unknown) {
    const call = this.last(method);
    if (!call) throw new Error(`no ${method} on ${this.url}`);
    this.receive({
      id: call.id,
      result,
      ...(call.connection_id === undefined
        ? {}
        : {
            connection_id: call.connection_id,
            connection_generation: call.connection_generation,
          }),
    });
  }
}

const originalWebSocket = globalThis.WebSocket;
const originalFetch = globalThis.fetch;
const created: RoutedBridge[] = [];
let fetched: Array<{ url: string; init?: RequestInit }> = [];

beforeEach(() => {
  FakeSocket.all = [];
  fetched = [];
  globalThis.WebSocket = FakeSocket as unknown as typeof WebSocket;
  globalThis.fetch = (async (url: string, init?: RequestInit) => {
    fetched.push({ url, init });
    return new Response("{}");
  }) as unknown as typeof fetch;
  Object.defineProperty(globalThis, "location", {
    configurable: true,
    value: { protocol: "https:", host: "mac.example.ts.net", origin: PAGE },
  });
});

afterEach(() => {
  for (const bridge of created.splice(0)) bridge.disconnect();
  setHttpRouter(null);
  globalThis.WebSocket = originalWebSocket;
  globalThis.fetch = originalFetch;
});

function routed(
  probe: HomeProbe = async () => "unreachable",
  pageOrigin = PAGE,
) {
  const bridge = new RoutedBridge(
    (options) => new Bridge(60_000, 60_000, options),
    probe,
    () => pageOrigin,
  );
  created.push(bridge);
  return bridge;
}

/** Sends a call whose answer the test does not wait for. */
const fire = (call: Promise<unknown>) => void call.catch(() => {});

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

/** A node page with both sockets up and both catalogs read. */
async function nodePage(probe?: HomeProbe) {
  const bridge = routed(probe);
  const statuses: ConnectionStatus[] = [];
  bridge.onStatus((status) => statuses.push(status));
  const moved: string[] = [];
  bridge.onRuntimeMoved((id) => moved.push(id));
  bridge.connect();
  const node = FakeSocket.all[0]!;
  node.hello({ home: HOME, connection_id: "local", version: "1.0.0" });
  const home = FakeSocket.all[1]!;
  node.reply("connections.list", {
    connections: [{ id: "local", generation: 7 }],
  });
  await flush();
  home.hello();
  const catalog = bridge.call("connections.list");
  home.reply("connections.list", {
    default_connection_id: "desktop",
    connections: [
      { id: "desktop", generation: 5 },
      { id: "local", generation: 3 },
    ],
  });
  const result = await catalog;
  bridge.setConnectionRuntimeGenerations(result.connections);
  const local = result.connections.find(
    (entry: { id: string }) => entry.id === "local",
  ).generation;
  return { bridge, node, home, statuses, moved, local, result };
}

describe("a page no node served", () => {
  test("is the one socket's bridge, unchanged", async () => {
    const bridge = routed();
    const hellos: unknown[] = [];
    bridge.onHello((hello) => hellos.push(hello));
    bridge.connect();
    const socket = FakeSocket.all[0]!;
    expect(socket.url).toBe("wss://mac.example.ts.net/ws");
    socket.hello();
    expect(FakeSocket.all).toHaveLength(1);
    expect(bridge.status).toBe("connected");
    expect(bridge.hello?.default_connection_id).toBe("desktop");
    expect(hellos).toHaveLength(1);
    expect(bridge.nodeHome).toBeNull();
    const catalog = bridge.call("connections.list");
    socket.reply("connections.list", {
      connections: [{ id: "desktop", generation: 5 }],
    });
    expect((await catalog).connections[0].generation).toBe(5);
    bridge.setConnectionRuntimeGenerations([{ id: "desktop", generation: 5 }]);
    fire(bridge.connection("desktop", 5).call("terminal.input", {}));
    expect(socket.last("terminal.input")?.connection_generation).toBe(5);
    expect(routeHttpUrl("/api/history")).toBe("/api/history");
  });
});

describe("a node page", () => {
  test("opens the home's socket and shows the home's hello on the node's connection", async () => {
    const { bridge, home, statuses, result } = await nodePage();
    expect(home.url).toBe("wss://home.example.ts.net/ws");
    expect(statuses).toEqual(["disconnected", "connecting", "connected"]);
    expect(bridge.hello?.default_connection_id).toBe("local");
    expect(result.default_connection_id).toBe("local");
    expect(bridge.nodeHome).toEqual({
      home: HOME,
      connectionId: "local",
      reach: "ok",
      offline: false,
      copy: { copyAt: null, queued: 0, attention: 0, views: {} },
    });
  });

  test("sends the node's families of its connection to the node, at the node's generation", async () => {
    const { bridge, node, home, local } = await nodePage();
    expect(bridge.setActiveConnection("local")).toBe(bridge.clientGeneration);
    const client = bridge.connection("local", local);
    expect(client.isCurrent()).toBe(true);
    fire(client.call("terminal.input", { data: "x" }));
    expect(node.last("terminal.input")).toMatchObject({
      connection_id: "local",
      connection_generation: 7,
    });
    fire(client.call("git.commit", {}));
    expect(home.last("git.commit")).toMatchObject({
      connection_id: "local",
      connection_generation: 3,
    });
    expect(node.last("git.commit")).toBeUndefined();
    fire(bridge.readConnection("local", "pane.list"));
    expect(node.last("pane.list")?.connection_generation).toBe(7);
    fire(bridge.callConnection("local", "review.get", {}));
    expect(home.last("review.get")?.connection_generation).toBe(3);
  });

  test("keeps the connection the page chose before the node's hello", async () => {
    const bridge = routed();
    bridge.setActiveConnection("desktop");
    bridge.connect();
    FakeSocket.all[0]!.hello({
      home: HOME,
      connection_id: "local",
      version: "1.0.0",
    });
    expect(bridge.activeConnectionId).toBe("desktop");
    const home = FakeSocket.all[1]!;
    home.hello();
    expect(bridge.activeConnectionId).toBe("desktop");
    bridge.setConnectionRuntimeGenerations([{ id: "desktop", generation: 5 }]);
    const catalog = bridge.call("connections.list");
    home.reply("connections.list", {
      connections: [{ id: "desktop", generation: 5 }],
    });
    await catalog;
    bridge.setConnectionRuntimeGenerations([{ id: "desktop", generation: 5 }]);
    fire(bridge.connection("desktop", 5).call("pane.list", {}));
    expect(home.last("pane.list")?.connection_id).toBe("desktop");
  });

  test("sends other connections and shared calls to the home", async () => {
    const { bridge, node, home } = await nodePage();
    bridge.setActiveConnection("desktop");
    fire(bridge.connection("desktop", 5).call("terminal.input", {}));
    expect(home.last("terminal.input")?.connection_generation).toBe(5);
    fire(bridge.call("bridge.work.list", {}));
    expect(home.last("bridge.work.list")).toBeDefined();
    expect(node.last("bridge.work.list")).toBeUndefined();
  });

  test("takes the node's families' pushes from the node, at the page's generation", async () => {
    const { bridge, node, home, local } = await nodePage();
    const terminals: TerminalPush[] = [];
    const events: string[] = [];
    const work: unknown[] = [];
    bridge.onTerminal((push) => terminals.push(push));
    bridge.onEvent((push) =>
      events.push(`${push.event}@${push.connection_generation}`),
    );
    bridge.onWork((push) => work.push(push));
    const terminal = {
      terminal_id: "t",
      width: 1,
      height: 1,
      full: true,
      bytes: "",
    };
    node.receive({
      connection_id: "local",
      connection_generation: 7,
      terminal,
    });
    home.receive({
      connection_id: "local",
      connection_generation: 3,
      terminal,
    });
    expect(terminals).toHaveLength(1);
    expect(terminals[0]!.connection_generation).toBe(local);
    node.receive({
      connection_id: "local",
      connection_generation: 7,
      event: "pane.created",
      data: {},
    });
    home.receive({
      connection_id: "local",
      connection_generation: 3,
      event: "pane.created",
      data: {},
    });
    home.receive({
      connection_id: "local",
      connection_generation: 3,
      event: "agent_chat.delta",
      data: {},
    });
    node.receive({
      connection_id: "local",
      connection_generation: 7,
      event: "agent_chat.delta",
      data: {},
    });
    home.receive({
      connection_id: "desktop",
      connection_generation: 5,
      event: "pane.created",
      data: {},
    });
    expect(events).toEqual([
      `pane.created@${local}`,
      `agent_chat.delta@${local}`,
      "pane.created@5",
    ]);
    const push = { changed: ["items"], by: "user" };
    node.receive({ work: push });
    home.receive({ work: push });
    expect(work).toHaveLength(1);
  });

  test("reads the session of a pane conversation mode holds from the home, which knows it", async () => {
    const { bridge, node, home, local } = await nodePage();
    bridge.setActiveConnection("local");
    const client = bridge.connection("local", local);
    const missing = {
      status: "missing_session",
      detail: "Herdr has not received an agent session id for this pane.",
    };
    const found = { status: "ok", session: { value: "s1" } };
    node.answers.set("agent_session.get", () => missing);
    node.answers.set("agent_history.get", () => missing);
    node.answers.set("agent_history.subscribe", () => ({ ok: true }));
    node.answers.set("agent_history.unsubscribe", () => ({ ok: true }));
    home.answers.set("agent_session.get", () => found);
    home.answers.set("agent_history.get", () => ({ ...found, entries: [] }));
    home.answers.set("agent_history.subscribe", () => ({ ok: true }));
    const changed: string[] = [];
    bridge.onEvent((push) => {
      if (push.event === "agent_history.changed")
        changed.push(`${push.data.pane_id}@${push.connection_generation}`);
    });
    await client.call("agent_history.subscribe", { pane_id: "p1" });
    expect(node.last("agent_history.subscribe")).toBeDefined();
    // The node finds no session; the home does: its answer is shown, and
    // the pane is the home's from then on.
    expect(await client.call("agent_session.get", { pane_id: "p1" })).toEqual(
      found,
    );
    expect(home.last("agent_session.get")?.connection_generation).toBe(3);
    expect(changed).toEqual([`p1@${local}`]);
    expect(home.last("agent_history.subscribe")?.params).toEqual({
      pane_id: "p1",
    });
    expect(node.last("agent_history.unsubscribe")?.params).toEqual({
      pane_id: "p1",
    });
    const nodeReads = node.sent.filter(
      (call) => call.method === "agent_history.get",
    ).length;
    expect(await client.call("agent_history.get", { pane_id: "p1" })).toEqual({
      ...found,
      entries: [],
    });
    expect(
      node.sent.filter((call) => call.method === "agent_history.get"),
    ).toHaveLength(nodeReads);
    // Its history changes come from the home, no longer from the node.
    const pushed = (socket: FakeSocket, generation: number) =>
      socket.receive({
        connection_id: "local",
        connection_generation: generation,
        event: "agent_history.changed",
        data: { pane_id: "p1" },
      });
    pushed(node, 7);
    pushed(home, 3);
    expect(changed).toEqual([`p1@${local}`, `p1@${local}`]);
    // Another pane's reads stay on the node.
    fire(client.call("agent_session.get", { pane_id: "p2" }));
    expect(node.last("agent_session.get")?.params).toEqual({ pane_id: "p2" });
    // Handed back to its terminal: the node again.
    home.receive({
      connection_id: "local",
      connection_generation: 3,
      event: "agent_chat.lease",
      data: { pane_id: "p1", owner: "terminal", session_id: "s1" },
    });
    node.answers.set("agent_session.get", () => found);
    expect(await client.call("agent_session.get", { pane_id: "p1" })).toEqual(
      found,
    );
    expect(node.last("agent_session.get")?.params).toEqual({ pane_id: "p1" });
    expect(node.last("agent_history.subscribe")?.params).toEqual({
      pane_id: "p1",
    });
  });

  test("takes a held pane from the home's chat state before reading its session", async () => {
    const { bridge, node, home, local } = await nodePage();
    bridge.setActiveConnection("local");
    const client = bridge.connection("local", local);
    home.answers.set("agent_chat.state", (params) => ({
      pane_id: params.pane_id,
      owner: "conversation",
      session_id: "s1",
    }));
    await client.call("agent_chat.state", { pane_id: "p1" });
    fire(client.call("agent.get", { target: "p1" }));
    fire(client.call("agent_tasks.get", { pane_id: "p1" }));
    expect(home.last("agent.get")).toBeDefined();
    expect(home.last("agent_tasks.get")).toBeDefined();
    expect(node.last("agent.get")).toBeUndefined();
    // A pane the node finds no session for, nor the home: the node's answer.
    const missing = { status: "missing_session" };
    node.answers.set("agent_session.get", () => missing);
    home.answers.set("agent_session.get", () => missing);
    expect(await client.call("agent_session.get", { pane_id: "p3" })).toEqual(
      missing,
    );
    fire(client.call("agent_session.get", { pane_id: "p3" }));
    expect(node.last("agent_session.get")?.params).toEqual({ pane_id: "p3" });
  });

  test("shows the panes conversation mode holds in the node's lists as the home does", async () => {
    const { bridge, node, home, local } = await nodePage();
    bridge.homeHeldSpacingMs = 0;
    bridge.setActiveConnection("local");
    const headless = {
      source: "roamgate:headless",
      agent: "claude",
      kind: "id",
      value: "s1",
    };
    const homeAgent = {
      pane_id: "p1",
      agent: "claude",
      agent_status: "working",
      agent_session: headless,
    };
    const homePane = { ...homeAgent, workspace_id: "w1" };
    let homeAgents: unknown[] = [homeAgent, { pane_id: "p9", agent: "pi" }];
    home.answers.set("agent.list", () => ({ agents: homeAgents }));
    home.answers.set("pane.list", () => ({
      panes: [homePane, { pane_id: "p2", workspace_id: "w1" }],
    }));
    node.answers.set("agent.list", () => ({
      agents: [{ pane_id: "p2", agent: "codex", agent_status: "idle" }],
    }));
    node.answers.set("pane.list", () => ({
      panes: [
        {
          pane_id: "p1",
          workspace_id: "w1",
          agent: "claude",
          agent_status: "idle",
        },
        { pane_id: "p2", workspace_id: "w1", agent: "codex" },
      ],
    }));
    const events: string[] = [];
    bridge.onEvent((push) =>
      events.push(`${push.event}@${push.connection_generation}`),
    );
    // The first read is the node's; the home's lists, read behind it, show
    // a held pane: the page is told to read its lists again.
    expect((await bridge.readConnection("local", "agent.list")).agents).toEqual(
      [{ pane_id: "p2", agent: "codex", agent_status: "idle" }],
    );
    await flush();
    await flush();
    expect(events).toContain(`roamgate.held_panes_changed@${local}`);
    // Now the held pane is the home's, in both lists; the others the node's.
    expect((await bridge.readConnection("local", "agent.list")).agents).toEqual(
      [{ pane_id: "p2", agent: "codex", agent_status: "idle" }, homeAgent],
    );
    const panes = await bridge
      .connection("local", local)
      .call("pane.list", { workspace_id: "w1" });
    expect(panes.panes).toEqual([
      homePane,
      { pane_id: "p2", workspace_id: "w1", agent: "codex" },
    ]);
    // Its session reads are the home's too.
    fire(
      bridge
        .connection("local", local)
        .call("agent_session.get", { pane_id: "p1" }),
    );
    expect(home.last("agent_session.get")?.params).toEqual({ pane_id: "p1" });
    // Unchanged on the home: no other read is asked.
    await flush();
    await flush();
    const told = events.filter((e) => e.startsWith("roamgate.held")).length;
    homeAgents = [{ ...homeAgent, agent_status: "idle" }];
    await bridge.readConnection("local", "agent.list");
    await flush();
    await flush();
    expect(events.filter((e) => e.startsWith("roamgate.held")).length).toBe(
      told + 1,
    );
    expect(
      (await bridge.readConnection("local", "agent.list")).agents[1]
        .agent_status,
    ).toBe("idle");
    // Handed back to its terminal: the node's entry again.
    homeAgents = [];
    await flush();
    await flush();
    home.receive({
      connection_id: "local",
      connection_generation: 3,
      event: "agent_chat.lease",
      data: { pane_id: "p1", owner: "terminal", session_id: "s1" },
    });
    homeAgents = [];
    expect((await bridge.readConnection("local", "agent.list")).agents).toEqual(
      [{ pane_id: "p2", agent: "codex", agent_status: "idle" }],
    );
  });

  test("falls back to the home for the node's connection while the node's socket is down, and back", async () => {
    const { bridge, node, home, moved, local } = await nodePage();
    bridge.setActiveConnection("local");
    const terminals: Array<number | undefined> = [];
    bridge.onTerminal((push) => terminals.push(push.connection_generation));
    node.close();
    expect(bridge.status).toBe("connected");
    expect(moved).toEqual(["local"]);
    // The page's held generation is gone: its calls fail until it re-reads.
    expect(bridge.connection("local", local).isCurrent()).toBe(false);
    const catalog = bridge.call("connections.list");
    home.reply("connections.list", {
      connections: [{ id: "local", generation: 3 }],
    });
    const fallback = (await catalog).connections[0].generation;
    expect(fallback).toBeGreaterThan(local);
    bridge.setConnectionRuntimeGenerations([
      { id: "local", generation: fallback },
    ]);
    fire(bridge.connection("local", fallback).call("terminal.input", {}));
    expect(home.last("terminal.input")?.connection_generation).toBe(3);
    const terminal = {
      terminal_id: "t",
      width: 1,
      height: 1,
      full: true,
      bytes: "",
    };
    home.receive({
      connection_id: "local",
      connection_generation: 3,
      terminal,
    });
    expect(terminals).toEqual([fallback]);

    // The node returns (the bridge reconnects it).
    bridge.connect();
    const again = FakeSocket.all[FakeSocket.all.length - 1]!;
    expect(again.url).toBe("wss://mac.example.ts.net/ws");
    again.hello({ home: HOME, connection_id: "local", version: "1.0.0" });
    again.reply("connections.list", {
      connections: [{ id: "local", generation: 8 }],
    });
    await flush();
    expect(moved).toEqual(["local", "local"]);
    const back = bridge.call("connections.list");
    home.reply("connections.list", {
      connections: [{ id: "local", generation: 3 }],
    });
    const returned = (await back).connections[0].generation;
    expect(returned).toBeGreaterThan(fallback);
    bridge.setConnectionRuntimeGenerations([
      { id: "local", generation: returned },
    ]);
    fire(bridge.connection("local", returned).call("terminal.input", {}));
    expect(again.last("terminal.input")?.connection_generation).toBe(8);
  });

  test("reads the home's lists for held panes at most once per spacing, however often the page reads its own", async () => {
    const { bridge, node, home } = await nodePage();
    bridge.homeHeldSpacingMs = 40;
    bridge.setActiveConnection("local");
    let status = 0;
    // A held pane whose status changes on every read of the home's list:
    // read at once each time, the page and the home read in a loop.
    home.answers.set("agent.list", () => ({
      agents: [
        {
          pane_id: "p1",
          agent: "claude",
          agent_status: `s${status++}`,
          agent_session: { source: "roamgate:headless", value: "s1" },
        },
      ],
    }));
    home.answers.set("pane.list", () => ({ panes: [] }));
    node.answers.set("agent.list", () => ({ agents: [] }));
    node.answers.set("pane.list", () => ({ panes: [] }));
    let told = 0;
    bridge.onEvent((push) => {
      if (push.event !== "roamgate.held_panes_changed") return;
      told++;
      // The page reads its lists again, as it does on this event.
      fire(bridge.readConnection("local", "agent.list"));
      fire(bridge.readConnection("local", "pane.list"));
    });
    const homeReads = () =>
      home.sent.filter((call) => call.method === "agent.list").length;
    for (let i = 0; i < 10; i++)
      fire(bridge.readConnection("local", "agent.list"));
    await flush();
    await flush();
    expect(homeReads()).toBe(1);
    expect(told).toBe(1);
    // Within the spacing, the page's reads ask for no other.
    await flush();
    expect(homeReads()).toBe(1);
    // Past it, one more read for all those asked for.
    await new Promise((resolve) => setTimeout(resolve, 60));
    await flush();
    expect(homeReads()).toBe(2);
  });

  test("keeps serving the node's connection from the node while the home is down, without sending the home's calls", async () => {
    const { bridge, node, home, statuses } = await nodePage();
    bridge.setActiveConnection("local");
    statuses.length = 0;
    const before = bridge.clientGeneration;
    home.close();
    expect(statuses).toEqual(["disconnected", "connected"]);
    expect(bridge.clientGeneration).toBeGreaterThan(before);
    expect(bridge.hello?.default_connection_id).toBe("local");
    const catalog = bridge.call("connections.list");
    node.reply("connections.list", {
      connections: [{ id: "local", generation: 7 }],
    });
    const generation = (await catalog).connections[0].generation;
    bridge.setConnectionRuntimeGenerations([{ id: "local", generation }]);
    fire(bridge.connection("local", generation).call("terminal.input", {}));
    expect(node.last("terminal.input")?.connection_generation).toBe(7);
    await expect(bridge.call("bridge.work.list", {})).rejects.toMatchObject({
      code: "home_unreachable",
    });
    // Its connection's calls the home serves say the home is away, not
    // that a generation is missing.
    await expect(
      bridge.connection("local", generation).call("git.commit", {}),
    ).rejects.toMatchObject({
      code: "home_unreachable",
      message: HOME_UNREACHABLE_MESSAGE,
    });
    expect(node.last("bridge.work.list")).toBeUndefined();
    expect(node.last("git.commit")).toBeUndefined();
  });

  test("offers the home's sign-in when its socket is refused and the home answers", async () => {
    const bridge = routed(async () => "signin");
    const reaches: string[] = [];
    // Each reach once: the state is told again as the page goes offline.
    bridge.onNodeHome((state) => {
      if (reaches[reaches.length - 1] !== state.reach)
        reaches.push(state.reach);
    });
    bridge.connect();
    const node = FakeSocket.all[0]!;
    node.hello({ home: HOME, connection_id: "local", version: "1.0.0" });
    FakeSocket.all[1]!.close(1006);
    await flush();
    expect(reaches).toEqual(["connecting", "signin"]);
    expect(bridge.nodeHome?.reach).toBe("signin");
  });

  test("opened at an address off the home's site, says so without probing and offers the node's own", async () => {
    let probed = false;
    const bridge = routed(async () => {
      probed = true;
      return "unreachable";
    }, "http://127.0.0.1:8787");
    bridge.connect();
    FakeSocket.all[0]!.hello({
      home: HOME,
      connection_id: "local",
      version: "1.0.0",
      public_origin: PAGE,
    });
    FakeSocket.all[1]!.close(1006);
    await flush();
    expect(probed).toBe(false);
    expect(bridge.nodeHome).toMatchObject({
      home: HOME,
      connectionId: "local",
      reach: "elsewhere",
      publicOrigin: PAGE,
    });
    expect(bridge.homeForPreferences()).toBeNull();
  });

  test("a logout on the home asks to sign in there, and leaves the node page", async () => {
    const { bridge, home } = await nodePage();
    home.close(4001);
    expect(bridge.nodeHome?.reach).toBe("signin");
  });

  test("routes HTTP paths to the node or the home", async () => {
    const { bridge, local } = await nodePage();
    expect(
      routeHttpUrl(
        `/api/connections/local/file?connection_generation=${local}`,
      ),
    ).toBe("/api/connections/local/file?connection_generation=7");
    expect(
      routeHttpUrl("/api/connections/desktop/file?connection_generation=5"),
    ).toBe(`${HOME}/api/connections/desktop/file?connection_generation=5`);
    expect(routeHttpUrl("/api/history")).toBe(`${HOME}/api/history`);
    expect(routeHttpUrl("/api/health")).toBe("/api/health");
    expect(routeHttpUrl("/assets/app.js")).toBe("/assets/app.js");
    // A rendered page's token is the home's: its frame loads from there.
    expect(routeHttpUrl("/rendered/0123/index.html")).toBe(
      `${HOME}/rendered/0123/index.html`,
    );
    // An upload or a file deletion may go to the page or to its home.
    expect(isPageHttpOrigin(PAGE)).toBe(true);
    expect(isPageHttpOrigin(HOME)).toBe(true);
    expect(isPageHttpOrigin("https://elsewhere.example")).toBe(false);
    await fetch("/api/history");
    await fetch("/api/health", { credentials: "same-origin" });
    expect(fetched[0]).toMatchObject({
      url: `${HOME}/api/history`,
      init: { credentials: "include" },
    });
    expect(fetched[1]).toMatchObject({
      url: "/api/health",
      init: { credentials: "same-origin" },
    });
    expect(bridge.routeHttp("/api/connections/local/raw")).toBe(
      "/api/connections/local/raw",
    );
  });
});

/** The node's copy and outbox, as `bridge.node.*` keeps them. */
function fakeNodeStore(node: FakeSocket) {
  const copies = new Map<string, { value: unknown; at: number }>();
  const entries: Array<Record<string, any>> = [];
  let seq = 0;
  let lease: string | null = null;
  const list = () => ({
    entries: entries.map((entry) => ({ ...entry })),
    lease: null,
  });
  node.answers.set("bridge.node.copy.put", (params) => {
    copies.set(params.key, { value: params.value, at: params.at });
    return { kept: true, at: params.at };
  });
  node.answers.set("bridge.node.copy.get", (params) => {
    const kept = copies.get(params.key);
    return kept ? { found: true, ...kept } : { found: false };
  });
  node.answers.set("bridge.node.outbox.list", list);
  node.answers.set("bridge.node.outbox.add", (params) => {
    const known = entries.find((entry) => entry.id === params.id);
    if (known) return { entry: known };
    seq += 1;
    const entry = {
      ...params,
      seq,
      state: "queued",
      attempts: 0,
      created_at: 1000 + seq,
      updated_at: 1000 + seq,
    };
    entries.push(entry);
    return { entry };
  });
  node.answers.set("bridge.node.outbox.claim", (params) => {
    if (lease && lease !== params.owner) return { held: true, entries: [] };
    lease = params.owner;
    return {
      held: false,
      until: Date.now() + 30000,
      entries: entries.filter((entry) => entry.state === "queued"),
    };
  });
  node.answers.set("bridge.node.outbox.release", () => {
    lease = null;
    return { ok: true };
  });
  node.answers.set("bridge.node.outbox.settle", (params) => {
    const index = entries.findIndex((entry) => entry.id === params.id);
    if (params.state === "sent") {
      entries.splice(index, 1);
      return { entry: null };
    }
    Object.assign(entries[index]!, {
      state: params.state,
      error: params.error,
    });
    return { entry: entries[index] };
  });
  return { copies, entries };
}

/** Lets the page's chained promises and the fake answers run. */
const settle = async () => {
  for (let round = 0; round < 20; round += 1) await flush();
};

describe("a node page whose home is away", () => {
  test("keeps the home's reads on the node and answers them from there with their age", async () => {
    const { bridge, node, home } = await nodePage();
    const store = fakeNodeStore(node);
    const board = bridge.call("bridge.work.board", {});
    home.reply("bridge.work.board", {
      projects: [],
      items: [{ id: "i1", title: "Ship it", state: "doing", tags: [] }],
    });
    await board;
    await settle();
    expect([...store.copies.keys()]).toContain("bridge.work.board||{}");
    // The same answer again is not put again.
    const puts = () =>
      node.sent.filter((call) => call.method === "bridge.node.copy.put").length;
    const before = puts();
    const again = bridge.call("bridge.work.board", {});
    home.reply("bridge.work.board", {
      projects: [],
      items: [{ id: "i1", title: "Ship it", state: "doing", tags: [] }],
    });
    await again;
    await settle();
    expect(puts()).toBe(before);

    home.close();
    await settle();
    expect(bridge.homeAway).toBe(true);
    const copied = await bridge.call("bridge.work.board", {});
    expect(copied.items[0].title).toBe("Ship it");
    expect(home.last("bridge.work.board")).toBeDefined();
    expect(bridge.nodeHome?.offline).toBe(true);
    expect(bridge.nodeHome?.copy.copyAt).toBeGreaterThan(0);
    // A read never kept is the home's, as before.
    await expect(
      bridge.call("bridge.work.place", { connectionId: "x" }),
    ).rejects.toMatchObject({
      code: "home_unreachable",
    });
  });

  test("shows the home's other connections as last kept, their lists from the copy", async () => {
    const { bridge, node, home } = await nodePage();
    const store = fakeNodeStore(node);
    const list = bridge.readConnection("desktop", "workspace.list");
    home.reply("workspace.list", { workspaces: [{ workspace_id: "w9" }] });
    await list;
    await settle();
    expect(store.copies.has(copyKey("connections.list", null))).toBe(false);
    expect(store.copies.has("workspace.list|desktop|{}")).toBe(true);
    home.close();
    await settle();
    const catalog = bridge.call("connections.list");
    node.reply("connections.list", {
      connections: [{ id: "local", generation: 7 }],
    });
    const shown = await catalog;
    expect(shown.connections.map((entry: { id: string }) => entry.id)).toEqual([
      "local",
      "desktop",
    ]);
    expect(await bridge.readConnection("desktop", "workspace.list")).toEqual({
      workspaces: [{ workspace_id: "w9" }],
    });
  });

  test("queues a comment on the node and sends it once when the home is back", async () => {
    const { bridge, node, home } = await nodePage();
    const store = fakeNodeStore(node);
    const snapshot = {
      session: {
        id: "s1",
        connectionId: "desktop",
        title: "Review",
        target: { kind: "branch" },
      },
      threads: [{ id: "t1", comments: [{ id: "c1" }], resolved: false }],
    };
    const read = bridge.callConnection("desktop", "review.get", {
      session_id: "s1",
    });
    home.reply("review.get", snapshot);
    await read;
    home.close();
    await settle();
    const queued = await bridge.callConnection("desktop", "review.reply", {
      session_id: "s1",
      comment_id: "t1",
      new_comment_id: "0123456789abcdef",
      text: "Written on the train",
    });
    expect(queued).toMatchObject({ queued: true, id: "0123456789abcdef" });
    expect(store.entries).toHaveLength(1);
    expect(store.entries[0]).toMatchObject({
      id: "0123456789abcdef",
      method: "review.reply",
      connection_id: "desktop",
      target: "thread:t1",
      base: { thread: "t1", resolved: false },
    });
    expect(home.last("review.reply")).toBeUndefined();
    await settle();
    expect(bridge.nodeHome?.copy.queued).toBe(1);

    // The home is back: the page reads its catalog, then sends the queue.
    bridge.connect();
    const back = FakeSocket.all[FakeSocket.all.length - 1]!;
    expect(back.url).toBe("wss://home.example.ts.net/ws");
    back.answers.set("review.get", () => snapshot);
    back.answers.set("review.reply", () => ({ id: "t1" }));
    back.hello();
    const catalog = bridge.call("connections.list");
    back.reply("connections.list", {
      connections: [
        { id: "desktop", generation: 5 },
        { id: "local", generation: 3 },
      ],
    });
    bridge.setConnectionRuntimeGenerations((await catalog).connections);
    await settle();
    const sent = back.sent.filter((call) => call.method === "review.reply");
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({
      idempotency_key: "0123456789abcdef",
      connection_id: "desktop",
      params: { comment_id: "t1", text: "Written on the train" },
    });
    expect(store.entries).toHaveLength(0);
    // Applied again, nothing is left to send.
    bridge.setConnectionRuntimeGenerations([
      { id: "desktop", generation: 5 },
      { id: "local", generation: 3 },
    ]);
    await settle();
    expect(
      back.sent.filter((call) => call.method === "review.reply"),
    ).toHaveLength(1);
  });

  test("keeps a reply whose thread was resolved meanwhile as a conflict, and its target's later writes behind it", async () => {
    const { bridge, node, home } = await nodePage();
    const store = fakeNodeStore(node);
    const open = {
      session: {
        id: "s1",
        connectionId: "desktop",
        title: "Review",
        target: { kind: "branch" },
      },
      threads: [{ id: "t1", comments: [{ id: "c1" }], resolved: false }],
    };
    const read = bridge.callConnection("desktop", "review.get", {
      session_id: "s1",
    });
    home.reply("review.get", open);
    await read;
    home.close();
    await settle();
    for (const id of ["aaaaaaaaaaaaaaa1", "aaaaaaaaaaaaaaa2"])
      await bridge.callConnection("desktop", "review.reply", {
        session_id: "s1",
        comment_id: "t1",
        new_comment_id: id,
        text: id,
      });
    bridge.connect();
    const back = FakeSocket.all[FakeSocket.all.length - 1]!;
    back.answers.set("review.get", () => ({
      ...open,
      threads: [{ ...open.threads[0], resolved: true }],
    }));
    back.answers.set("review.reply", () => ({}));
    back.hello();
    const catalog = bridge.call("connections.list");
    back.reply("connections.list", {
      connections: [
        { id: "desktop", generation: 5 },
        { id: "local", generation: 3 },
      ],
    });
    bridge.setConnectionRuntimeGenerations((await catalog).connections);
    await settle();
    expect(back.last("review.reply")).toBeUndefined();
    expect(store.entries.map((entry) => [entry.id, entry.state])).toEqual([
      ["aaaaaaaaaaaaaaa1", "conflict"],
      ["aaaaaaaaaaaaaaa2", "queued"],
    ]);
    expect(store.entries[0]!.error).toBe(
      "The thread was resolved on the desktop meanwhile",
    );
  });

  test("queues a Work item's change and shows the board with it made", async () => {
    const { bridge, node, home } = await nodePage();
    const store = fakeNodeStore(node);
    const board = bridge.call("bridge.work.board", {});
    home.reply("bridge.work.board", {
      projects: [],
      items: [{ id: "i1", title: "Ship it", state: "doing", tags: [] }],
    });
    await board;
    home.close();
    await settle();
    const pushes: unknown[] = [];
    bridge.onWork((push) => pushes.push(push));
    expect(
      await bridge.call("bridge.work.update", { item: "i1", state: "done" }),
    ).toMatchObject({ queued: true });
    expect(pushes).toEqual([{ changed: ["item"], by: "user", item: "i1" }]);
    expect(store.entries[0]).toMatchObject({
      method: "bridge.work.update",
      target: "work:i1",
      base: { known: true, state: "doing", fields: { state: "doing" } },
      label: '"Ship it": state to done',
    });
    const shown = await bridge.call("bridge.work.board", {});
    expect(shown.items[0].state).toBe("done");
  });

  test("says the age of each view's copy, again from nothing once the home is back", async () => {
    const { bridge, node, home } = await nodePage();
    fakeNodeStore(node);
    const board = bridge.call("bridge.work.board", {});
    home.reply("bridge.work.board", { projects: [], items: [] });
    await board;
    home.close();
    await settle();
    expect(bridge.nodeHome?.copy.views).toEqual({});
    await bridge.call("bridge.work.board", {});
    const views = bridge.nodeHome?.copy.views ?? {};
    expect(Object.keys(views)).toEqual(["bridge.work.board"]);
    expect(views["bridge.work.board"]).toBe(
      bridge.nodeHome?.copy.copyAt as number,
    );
    bridge.connect();
    const back = FakeSocket.all[FakeSocket.all.length - 1]!;
    back.hello();
    await settle();
    expect(bridge.nodeHome?.offline).toBe(false);
    expect(bridge.nodeHome?.copy.views).toEqual({});
  });

  test("holds a chat message whose chat switched agent meanwhile", async () => {
    const { bridge, node, home } = await nodePage();
    const store = fakeNodeStore(node);
    const state = bridge.callConnection("desktop", "agent_chat.state", {
      pane_id: "p1",
    });
    home.reply("agent_chat.state", {
      pane_id: "p1",
      session_id: "sess-1",
      agent: "claude",
    });
    await state;
    home.close();
    await settle();
    expect(
      await bridge.callConnection("desktop", "agent_chat.send", {
        pane_id: "p1",
        text: "go on",
        uuid: "chat-message-0001",
      }),
    ).toMatchObject({ queued: true, status: "queued" });
    expect(store.entries[0]).toMatchObject({
      target: "chat:desktop/p1",
      base: { session_id: "sess-1", agent: "claude" },
    });
    bridge.connect();
    const back = FakeSocket.all[FakeSocket.all.length - 1]!;
    back.answers.set("agent_chat.state", () => ({
      pane_id: "p1",
      session_id: "sess-9",
      agent: "codex",
    }));
    back.answers.set("agent_chat.send", () => ({ status: "sent" }));
    back.hello();
    const catalog = bridge.call("connections.list");
    back.reply("connections.list", {
      connections: [
        { id: "desktop", generation: 5 },
        { id: "local", generation: 3 },
      ],
    });
    bridge.setConnectionRuntimeGenerations((await catalog).connections);
    await settle();
    expect(back.last("agent_chat.send")).toBeUndefined();
    expect(store.entries[0]).toMatchObject({
      state: "conflict",
      error: "The chat switched to codex on the desktop meanwhile",
    });
  });

  test("refuses the writes it does not queue, without sending them", async () => {
    const { bridge, node, home } = await nodePage();
    const store = fakeNodeStore(node);
    home.close();
    await settle();
    await expect(
      bridge.callConnection("desktop", "worktree.create", {}),
    ).rejects.toMatchObject({ code: "home_unreachable" });
    await expect(bridge.call("settings.get", {})).rejects.toMatchObject({
      code: "home_unreachable",
    });
    expect(store.entries).toHaveLength(0);
  });
});

describe("a node page's catalogs and first requests", () => {
  test("the bridge status's catalog carries the page's generation of the node's connection", async () => {
    const { bridge, home, local } = await nodePage();
    const status = bridge.call("bridge.status");
    home.reply("bridge.status", {
      version: "1",
      connections: [
        { id: "desktop", generation: 5 },
        { id: "local", generation: 3 },
      ],
    });
    const result = await status;
    expect(result.version).toBe("1");
    expect(result.default_connection_id).toBeUndefined();
    expect(
      result.connections.find((entry: { id: string }) => entry.id === "local")
        .generation,
    ).toBe(local);
  });

  test("a node's entry document routes the page's first requests to the home", async () => {
    const meta = {
      getAttribute: (name: string) =>
        name === "content"
          ? HOME
          : name === "data-connection-id"
            ? "local"
            : null,
    };
    const original = Object.getOwnPropertyDescriptor(globalThis, "document");
    Object.defineProperty(globalThis, "document", {
      configurable: true,
      value: { querySelector: () => meta },
    });
    try {
      routed();
      expect(routeHttpUrl("/api/instance-settings")).toBe(
        `${HOME}/api/instance-settings`,
      );
      await fetch("/api/update/check");
      expect(fetched[0]).toMatchObject({
        url: `${HOME}/api/update/check`,
        init: { credentials: "include" },
      });
      expect(routeHttpUrl("/api/node")).toBe("/api/node");
    } finally {
      if (original) Object.defineProperty(globalThis, "document", original);
      else Reflect.deleteProperty(globalThis, "document");
    }
  });
});

describe("a node page's site", () => {
  test("is the home's when both names share their parent domain", () => {
    expect(sharesSiteWithHome(PAGE, HOME)).toBe(true);
    expect(
      sharesSiteWithHome(
        "https://mac-roamgate.example-tailnet.ts.net",
        "https://roamgate.example-tailnet.ts.net",
      ),
    ).toBe(true);
    expect(sharesSiteWithHome(HOME, HOME)).toBe(true);
    expect(
      sharesSiteWithHome(
        "http://mac.rg.localhost:1",
        "http://home.rg.localhost:2",
      ),
    ).toBe(true);
  });

  test("is never the home's at an address, at localhost or over another scheme", () => {
    expect(sharesSiteWithHome("http://127.0.0.1:8787", HOME)).toBe(false);
    expect(sharesSiteWithHome("http://localhost:8787", HOME)).toBe(false);
    expect(sharesSiteWithHome("http://[::1]:8787", HOME)).toBe(false);
    expect(sharesSiteWithHome("http://mac.example.ts.net", HOME)).toBe(false);
    expect(sharesSiteWithHome("https://mac.other.net", HOME)).toBe(false);
    expect(sharesSiteWithHome("https://mac", "https://home")).toBe(false);
  });

  test("a node's advertisement keeps only a well-formed public origin", () => {
    const hello = (public_origin: unknown) => ({
      node: { home: HOME, connection_id: "local", version: "1", public_origin },
    });
    expect(
      parseNodeAdvertisement(hello(PAGE), "http://127.0.0.1:8787")
        ?.public_origin,
    ).toBe(PAGE);
    for (const bad of [`${PAGE}/x`, "javascript:alert(1)", 3, ""])
      expect(
        parseNodeAdvertisement(hello(bad), "http://127.0.0.1:8787"),
      ).not.toHaveProperty("public_origin");
  });
});

describe("the routing table", () => {
  test("serves terminals, Herdr, files, git reads and agent session reads from the node", () => {
    for (const method of [
      "terminal.attach",
      "terminal.input",
      "pane.list",
      "tab.create",
      "workspace.focus",
      "file.read",
      "git.diff_files",
      "git.refs",
      "agent.list",
      "agent_session.get",
      "agent_history.subscribe",
      "popup.close",
    ])
      expect(nodeServesMethod(method)).toBe(true);
    for (const method of [
      "git.commit",
      "git.pull",
      "worktree.open",
      "agent_chat.send",
      "agent_profile.launch",
      "forward.open",
      "review.get",
      "settings.get",
    ])
      expect(nodeServesMethod(method)).toBe(false);
  });

  test("names the pane of an agent session read, and a read with no session", () => {
    expect(paneAgentRead("agent_session.get", { pane_id: "p1" })).toBe("p1");
    expect(paneAgentRead("agent.get", { target: "p1" })).toBe("p1");
    expect(paneAgentRead("agent_history.older", { pane_id: "p1" })).toBe("p1");
    expect(paneAgentRead("agent.list", {})).toBeNull();
    expect(paneAgentRead("terminal.input", { pane_id: "p1" })).toBeNull();
    expect(missesSession({ status: "missing_session" })).toBe(true);
    expect(missesSession({ status: "ok" })).toBe(false);
    expect(missesSession(null)).toBe(false);
    expect(conversationHolds({ owner: "conversation" })).toBe(true);
    expect(conversationHolds({ owner: "terminal" })).toBe(false);
    expect(conversationHolds({})).toBeNull();
  });

  test("puts the home's entries of held panes in a node's lists", () => {
    const held = new Set(["p1"]);
    const homeAgents = {
      agents: [
        { pane_id: "p1", agent_session: { source: "roamgate:headless" } },
        { pane_id: "p2", agent_session: { source: "claude" } },
      ],
    };
    expect(heldInAgentList(homeAgents)).toEqual(["p1"]);
    const home = heldEntries(held, homeAgents, {
      panes: [{ pane_id: "p1", agent_status: "working" }, { pane_id: "p2" }],
    });
    expect(
      withHeldEntries("pane.get", { pane: { pane_id: "p1" } }, home),
    ).toEqual({ pane: { pane_id: "p1", agent_status: "working" } });
    const other = { pane: { pane_id: "p2" } };
    expect(withHeldEntries("pane.get", other, home)).toBe(other);
    const tabs = { tabs: [] };
    expect(withHeldEntries("tab.list", tabs, home)).toBe(tabs);
  });

  test("takes Herdr events from the node and the home's own events from the home", () => {
    expect(nodeServesEvent("pane.created")).toBe(true);
    expect(nodeServesEvent("workspace.git_status")).toBe(true);
    expect(nodeServesEvent("agent_history.changed")).toBe(true);
    expect(nodeServesEvent("agent_chat.delta")).toBe(false);
    expect(nodeServesEvent("roamgate.task_notification")).toBe(false);
    expect(nodeServesEvent("worktree.created")).toBe(false);
  });
});

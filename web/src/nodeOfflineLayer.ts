import type { WorkBoard } from "../../shared/work";
import type { Bridge } from "./api";
import {
  boardWithQueued,
  type CopyReader,
  checkQueued,
  copyKey,
  type HomeReader,
  nodeKeepsCopyKey,
  type Outbox,
  type OutboxEntry,
  parseOutbox,
  queuedWrite,
  transientFailure,
} from "./nodeOffline";
import { newClientId } from "./reviewPending";

/**
 * A node page's copy of its home and its outbox (Mac node phase 4), held
 * by the routed bridge. While the home answers, the reads nodeOffline.ts
 * lists are handed to the node (`bridge.node.copy.put`, at most once per
 * read every few seconds, and only when they changed); while it cannot be
 * reached, they are answered from that copy and the queued writes go to
 * the node's outbox. Once the home is back, one page of the node sends the
 * queue (its lease), oldest first, each write checked against the home's
 * state and sent with its id as the idempotency key.
 */

/** A copy put at most this often per read. */
export const COPY_PUT_INTERVAL_MS = 5000;
/** The lease a replaying page takes on the queue. */
const LEASE_MS = 30000;
const RPC_TIMEOUT_MS = 30000;

type Kept = { value: unknown; at: number };

export type OfflineState = {
  /** The oldest copy the page was answered from since the home was lost. */
  copyAt: number | null;
  queued: number;
  /** Conflicts and failures, waiting for the user. */
  attention: number;
  /**
   * The oldest copy the page was answered from, per read method, since
   * the home was lost: a view says the age of what it shows.
   */
  views: Record<string, number>;
};

export class NodeOfflineLayer {
  /** The copies read or kept by this page, by key. */
  private readonly memory = new Map<string, Kept>();
  /** The last text put per key, and when, to put only changes. */
  private readonly put = new Map<string, { text: string; at: number }>();
  private readonly trailing = new Map<string, ReturnType<typeof setTimeout>>();
  private outbox: Outbox = { entries: [], lease: null };
  private copyAt: number | null = null;
  private views: Record<string, number> = {};
  private replaying = false;
  private replayAgain = false;
  private readonly owner = `page-${newClientId()}`;
  private readonly listeners = new Set<() => void>();

  constructor(
    /** The node's socket. */
    private readonly node: Bridge,
    /** The home's socket while it serves the page, else null. */
    private readonly home: () => Bridge | null,
    private readonly now: () => number = () => Date.now(),
  ) {
    node.onNodeOutbox((push) => this.setOutbox(parseOutbox(push)));
  }

  /** The node said hello: its queue as it stands. */
  nodeReady(): void {
    void this.node
      .call("bridge.node.outbox.list", {})
      .then((list) => this.setOutbox(parseOutbox(list)))
      .catch(() => {});
  }

  get state(): OfflineState {
    let queued = 0;
    let attention = 0;
    for (const entry of this.outbox.entries)
      if (entry.state === "queued") queued += 1;
      else attention += 1;
    return { copyAt: this.copyAt, queued, attention, views: this.views };
  }

  get entries(): readonly OutboxEntry[] {
    return this.outbox.entries;
  }

  onChange(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  private emit(): void {
    for (const listener of this.listeners) {
      try {
        listener();
      } catch {
        // One listener's failure never blocks the others.
      }
    }
  }

  private setOutbox(outbox: Outbox): void {
    this.outbox = outbox;
    this.emit();
    // Another page queued a write while the home answers this one.
    if (this.home() && outbox.entries.some((entry) => entry.state === "queued"))
      this.replay();
  }

  /** The home is back (or lost): the copy's age starts again. */
  homeChanged(): void {
    this.copyAt = null;
    this.views = {};
    this.emit();
    if (this.home()) this.replay();
  }

  // --- the copy ----------------------------------------------------------

  /** The home answered a read the page keeps: handed to the node. */
  keep(key: string, value: unknown): void {
    const at = this.now();
    this.memory.set(key, { value, at });
    let text: string;
    try {
      text = JSON.stringify(value) ?? "null";
    } catch {
      return;
    }
    if (!nodeKeepsCopyKey(key)) return;
    const last = this.put.get(key);
    if (last?.text === text) return;
    const wait = last ? last.at + COPY_PUT_INTERVAL_MS - at : 0;
    const send = () => {
      this.trailing.delete(key);
      const latest = this.memory.get(key);
      if (!latest) return;
      const latestText = JSON.stringify(latest.value) ?? "null";
      if (this.put.get(key)?.text === latestText) return;
      this.put.set(key, { text: latestText, at: this.now() });
      void this.node
        .call(
          "bridge.node.copy.put",
          { key, value: latest.value, at: latest.at },
          RPC_TIMEOUT_MS,
          { lane: "background" },
        )
        .catch(() => {
          // Put again with the next answer.
          this.put.delete(key);
        });
    };
    if (wait <= 0) send();
    else if (!this.trailing.has(key))
      this.trailing.set(key, setTimeout(send, wait));
  }

  /** The copy of a read, from this page's memory or the node's disk. */
  async read(key: string): Promise<Kept | null> {
    let kept = this.memory.get(key) ?? null;
    if (!kept) {
      const answer = (await this.node
        .call("bridge.node.copy.get", { key })
        .catch(() => null)) as {
        found?: boolean;
        value?: unknown;
        at?: number;
      } | null;
      if (answer?.found && typeof answer.at === "number") {
        kept = { value: answer.value, at: answer.at };
        this.memory.set(key, kept);
      }
    }
    return kept;
  }

  /**
   * A read answered from the copy while the home is away (the board with
   * the queued changes made on it), its age noted; null without a copy.
   */
  async serve(key: string): Promise<{ value: unknown } | null> {
    const kept = await this.read(key);
    if (!kept) return null;
    const method = key.slice(0, key.indexOf("|"));
    const seen = this.views[method];
    if (
      this.copyAt === null ||
      kept.at < this.copyAt ||
      seen === undefined ||
      kept.at < seen
    ) {
      if (this.copyAt === null || kept.at < this.copyAt) this.copyAt = kept.at;
      if (seen === undefined || kept.at < seen)
        this.views = { ...this.views, [method]: kept.at };
      this.emit();
    }
    const value =
      key === copyKey("bridge.work.board", null) && kept.value
        ? boardWithQueued(kept.value as WorkBoard, this.outbox.entries)
        : kept.value;
    return { value };
  }

  // --- the queue ----------------------------------------------------------

  /**
   * Queues a write on the node, with what the copy shows of its target;
   * answered as the call's result once it is on the node's disk.
   */
  async enqueue(
    method: string,
    connectionId: string | null,
    params: Record<string, unknown>,
    workItem?: string,
  ): Promise<Record<string, unknown>> {
    // What the write's check needs, from the node's disk if not in memory.
    const needed = [copyKey("bridge.work.board", null)];
    const sessionId = params.session_id;
    if (typeof sessionId === "string")
      needed.push(
        copyKey("review.get", connectionId, { session_id: sessionId }),
      );
    if (method === "agent_chat.send" && typeof params.pane_id === "string")
      needed.push(
        copyKey("agent_chat.state", connectionId, { pane_id: params.pane_id }),
      );
    await Promise.all(needed.map((key) => this.read(key)));
    const reader: CopyReader = (key) => this.memory.get(key)?.value;
    const write = queuedWrite(method, connectionId, params, reader);
    const id =
      (typeof params.new_thread_id === "string" && params.new_thread_id) ||
      (typeof params.new_comment_id === "string" && params.new_comment_id) ||
      (typeof params.uuid === "string" && params.uuid) ||
      newClientId();
    const answer = (await this.node.call("bridge.node.outbox.add", {
      id,
      method,
      ...(connectionId ? { connection_id: connectionId } : {}),
      params,
      base: write.base,
      ...(write.target ? { target: write.target } : {}),
      ...((workItem ?? write.workItem)
        ? { work_item: workItem ?? write.workItem }
        : {}),
      label: write.label,
    })) as { entry: OutboxEntry };
    if (!this.outbox.entries.some((entry) => entry.id === answer.entry.id))
      this.setOutbox({
        ...this.outbox,
        entries: [...this.outbox.entries, answer.entry],
      });
    return { queued: true, id, status: "queued", entry: answer.entry };
  }

  retry(id: string, force: boolean): Promise<unknown> {
    return this.node.call("bridge.node.outbox.retry", { id, force });
  }

  discard(id: string): Promise<unknown> {
    return this.node.call("bridge.node.outbox.discard", { id });
  }

  // --- the replay ---------------------------------------------------------

  /** Sends the queue to the home, once at a time per page. */
  replay(): void {
    if (!this.outbox.entries.some((entry) => entry.state === "queued")) return;
    if (this.replaying) {
      this.replayAgain = true;
      return;
    }
    this.replaying = true;
    void this.sendQueue()
      .catch(() => {})
      .finally(() => {
        this.replaying = false;
        if (this.replayAgain) {
          this.replayAgain = false;
          if (this.home()) this.replay();
        }
      });
  }

  private async sendQueue(): Promise<void> {
    if (!this.home()) return;
    const claim = (await this.node.call("bridge.node.outbox.claim", {
      owner: this.owner,
      lease_ms: LEASE_MS,
    })) as { held?: boolean; until?: number; entries?: OutboxEntry[] };
    if (claim.held || !claim.entries?.length) return;
    let until = claim.until ?? this.now() + LEASE_MS;
    // A target whose earlier write waits for the user holds its later ones.
    const current = parseOutbox(
      await this.node.call("bridge.node.outbox.list", {}),
    );
    const held = new Set(
      current.entries
        .filter((entry) => entry.state !== "queued" && entry.target)
        .map((entry) => entry.target as string),
    );
    const reads = new Map<string, Promise<unknown>>();
    const read: HomeReader = (method, connectionId, params) => {
      const key = copyKey(method, connectionId, params);
      // The board once per replay; reviews are read again (a write in one
      // changes it).
      if (method === "bridge.work.board" && reads.has(key))
        return reads.get(key)!;
      const home = this.home();
      if (!home) return Promise.reject(new Error("not connected to bridge"));
      const answer =
        connectionId === null
          ? home.call(method, params, RPC_TIMEOUT_MS)
          : home.callConnection(connectionId, method, params, RPC_TIMEOUT_MS);
      reads.set(key, answer);
      return answer;
    };
    try {
      for (const entry of claim.entries) {
        if (entry.target && held.has(entry.target)) continue;
        const home = this.home();
        if (!home) return;
        if (this.now() > until - LEASE_MS / 3) {
          const renewed = (await this.node.call("bridge.node.outbox.claim", {
            owner: this.owner,
            lease_ms: LEASE_MS,
          })) as { held?: boolean; until?: number };
          if (renewed.held) return;
          until = renewed.until ?? this.now() + LEASE_MS;
        }
        const settled = await this.sendOne(entry, home, read);
        if (settled === "stop") return;
        if (settled === "held" && entry.target) held.add(entry.target);
        if (entry.method.startsWith("bridge.work.")) reads.clear();
      }
    } finally {
      void this.node
        .call("bridge.node.outbox.release", { owner: this.owner })
        .catch(() => {});
    }
  }

  /** One write checked, sent and settled: whether the replay goes on. */
  private async sendOne(
    entry: OutboxEntry,
    home: Bridge,
    read: HomeReader,
  ): Promise<"next" | "held" | "stop"> {
    const settle = (state: string, error?: string) =>
      this.node.call("bridge.node.outbox.settle", {
        id: entry.id,
        state,
        ...(error ? { error } : {}),
      });
    try {
      const verdict = await checkQueued(entry, read);
      if ("done" in verdict) {
        await settle("sent");
        return "next";
      }
      if ("conflict" in verdict) {
        await settle("conflict", verdict.conflict);
        return "held";
      }
      const params = verdict.params ?? entry.params;
      const connectionId = verdict.connectionId ?? entry.connection_id ?? null;
      const options = { idempotencyKey: entry.id };
      await (connectionId === null
        ? home.call(entry.method, params, RPC_TIMEOUT_MS, options)
        : home.callConnection(
            connectionId,
            entry.method,
            params,
            RPC_TIMEOUT_MS,
            options,
          ));
      await settle("sent");
      return "next";
    } catch (error) {
      if (transientFailure(error)) {
        await settle("queued").catch(() => {});
        return "stop";
      }
      const message = error instanceof Error ? error.message : String(error);
      await settle("failed", `The desktop refused it: ${message}`).catch(
        () => {},
      );
      return "held";
    }
  }
}

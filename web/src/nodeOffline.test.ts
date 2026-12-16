import { describe, expect, test } from "bun:test";
import type { WorkBoard } from "../../shared/work";
import {
  boardWithQueued,
  checkQueued,
  copyKey,
  COPY_KEY_MAX_CHARS,
  nodeKeepsCopyKey,
  type HomeReader,
  type OutboxEntry,
  queuedByItem,
  queuedReviewWrites,
  queuedWrite,
  transientFailure,
} from "./nodeOffline";

const board = (state: string, tags: string[] = []) =>
  ({
    projects: [],
    items: [{ id: "i1", title: "Ship it", state, tags }],
  }) as unknown as WorkBoard;

function entry(over: Partial<OutboxEntry>): OutboxEntry {
  return {
    id: "aaaaaaaaaaaaaaa1",
    seq: 1,
    method: "bridge.work.update",
    params: {},
    base: null,
    label: "",
    state: "queued",
    attempts: 0,
    created_at: 0,
    updated_at: 0,
    ...over,
  };
}

const reader =
  (answers: Record<string, unknown>): HomeReader =>
  async (method) => {
    if (!(method in answers)) throw new Error(`unexpected ${method}`);
    return answers[method];
  };

describe("the copy's keys", () => {
  test("are the same for the same read, whatever its keys' order, without since or open", () => {
    expect(
      copyKey("bridge.work.threads", null, { item: "i", open: true }),
    ).toBe(copyKey("bridge.work.threads", null, { item: "i" }));
    expect(copyKey("review.get", "d", { b: 1, a: { y: 2, x: 1 } })).toBe(
      copyKey("review.get", "d", { a: { x: 1, y: 2 }, b: 1 }),
    );
    expect(copyKey("pane.list", "d", { since: 4 })).toBe("pane.list|d|{}");
    expect(copyKey("pane.list", "d")).not.toBe(copyKey("pane.list", "e"));
    // A read with long params is not handed to the node, which refuses it.
    expect(nodeKeepsCopyKey(copyKey("pane.list", "d"))).toBe(true);
    const long = copyKey("review.get", "d", {
      paths: ["x".repeat(COPY_KEY_MAX_CHARS)],
    });
    expect(nodeKeepsCopyKey(long)).toBe(false);
  });
});

describe("a queued write", () => {
  const copy = (key: string) =>
    key === copyKey("bridge.work.board", null) ? board("doing") : undefined;

  test("keeps what the copy showed of the item it changes", () => {
    const write = queuedWrite(
      "bridge.work.update",
      null,
      { item: "i1", state: "done" },
      copy,
    );
    expect(write.target).toBe("work:i1");
    expect(write.base).toEqual({
      known: true,
      state: "doing",
      fields: { state: "doing" },
    });
    expect(write.label).toBe('"Ship it": state to done');
  });

  test("a comment on an item with no review carries the item", () => {
    const write = queuedWrite(
      "review.thread.add",
      null,
      { anchor: { work: { item: "i1" } }, text: "On the train" },
      copy,
    );
    expect(write.workItem).toBe("i1");
    expect(write.target).toBe("work:i1");
    expect(write.label).toBe('Comment on "Ship it": On the train');
  });
});

describe("checking a queued write when the home is back", () => {
  const update = entry({
    params: { item: "i1", state: "done" },
    base: { known: true, state: "doing", fields: { state: "doing" } },
  });

  test("sends a change whose field nobody else changed", async () => {
    expect(
      await checkQueued(
        update,
        reader({ "bridge.work.board": board("doing") }),
      ),
    ).toEqual({ send: true });
  });

  test("settles a change the home already has", async () => {
    expect(
      await checkQueued(update, reader({ "bridge.work.board": board("done") })),
    ).toEqual({ done: "already so" });
  });

  test("holds a change whose field was changed on the desktop meanwhile", async () => {
    expect(
      await checkQueued(
        update,
        reader({ "bridge.work.board": board("verify") }),
      ),
    ).toEqual({
      conflict: "The item's state changed on the desktop meanwhile",
    });
    // Sent anyway, when the user says so.
    expect(
      await checkQueued(
        { ...update, force: true },
        reader({ "bridge.work.board": board("verify") }),
      ),
    ).toEqual({ send: true });
  });

  test("holds a write on an item gone from the board", async () => {
    expect(
      await checkQueued(
        update,
        reader({ "bridge.work.board": { projects: [], items: [] } }),
      ),
    ).toEqual({ conflict: "The item is gone from the desktop's board" });
  });

  test("opens the review of an item that had none, and comments in it", async () => {
    const verdict = await checkQueued(
      entry({
        method: "review.thread.add",
        params: { anchor: { work: { item: "i1" } }, text: "hi" },
        work_item: "i1",
      }),
      reader({
        "bridge.work.threads": {
          snapshot: {
            session: { id: "s9", connectionId: "desktop" },
            threads: [],
          },
        },
      }),
    );
    expect(verdict).toEqual({
      send: true,
      connectionId: "desktop",
      params: {
        anchor: { work: { item: "i1" } },
        text: "hi",
        session_id: "s9",
      },
    });
  });

  test("holds a reply on a thread resolved or gone meanwhile", async () => {
    const reply = entry({
      method: "review.reply",
      connection_id: "desktop",
      params: { session_id: "s1", comment_id: "t1", text: "hi" },
      base: { thread: "t1", resolved: false },
    });
    const snapshot = (resolved: boolean, id = "t1") => ({
      "review.get": {
        session: { id: "s1" },
        threads: [{ id, comments: [], resolved }],
      },
    });
    expect(await checkQueued(reply, reader(snapshot(false)))).toMatchObject({
      send: true,
    });
    expect(await checkQueued(reply, reader(snapshot(true)))).toEqual({
      conflict: "The thread was resolved on the desktop meanwhile",
    });
    expect(await checkQueued(reply, reader(snapshot(false, "t2")))).toEqual({
      conflict: "The thread is gone on the desktop",
    });
  });

  test("tells a home away from a refusal", () => {
    expect(transientFailure(new Error("not connected to bridge"))).toBe(true);
    expect(transientFailure(new Error("timeout: review.reply"))).toBe(true);
    expect(transientFailure(new Error("no such thread"))).toBe(false);
  });
});

describe("queued writes shown meanwhile", () => {
  test("the board shows the queued changes", () => {
    const shown = boardWithQueued(board("doing"), [
      entry({ params: { item: "i1", tags: ["mac"] } }),
      entry({ method: "bridge.work.done", params: { item: "i1" } }),
      entry({
        method: "bridge.work.reopen",
        params: { item: "i1" },
        state: "conflict",
      }),
    ]);
    expect(shown.items[0]).toMatchObject({ state: "done", tags: ["mac"] });
  });

  test("a review's threads show its queued comments and replies", () => {
    const writes = queuedReviewWrites(
      [
        entry({
          id: "q1",
          method: "review.reply",
          params: { session_id: "s1", comment_id: "t1", text: "a" },
        }),
        entry({
          id: "q2",
          method: "review.thread.add",
          params: { anchor: { work: { item: "i1" } }, text: "b" },
          work_item: "i1",
          state: "conflict",
          error: "gone",
        }),
        entry({ id: "q3", method: "bridge.work.done", params: {} }),
      ],
      { sessionId: "s1", workItem: "i1" },
    );
    expect(
      writes.map((write) => [write.id, write.replyTo, write.error]),
    ).toEqual([
      ["q1", "t1", undefined],
      ["q2", undefined, "gone"],
    ]);
    expect(writes.every((write) => write.queued)).toBe(true);
  });
});

describe("a queued chat message", () => {
  const state = (over: Record<string, unknown> = {}) => ({
    pane_id: "p1",
    session_id: "sess-1",
    agent: "claude",
    ...over,
  });
  const message = (base: unknown, force = false) =>
    entry({
      method: "agent_chat.send",
      connection_id: "desktop",
      params: { pane_id: "p1", text: "go on" },
      base,
      ...(force ? { force } : {}),
    });

  test("keeps the conversation it was written to", () => {
    const write = queuedWrite(
      "agent_chat.send",
      "desktop",
      { pane_id: "p1", text: "go on" },
      (key) =>
        key === copyKey("agent_chat.state", "desktop", { pane_id: "p1" })
          ? state({ work_session_id: "w1" })
          : undefined,
    );
    expect(write.base).toEqual({
      session_id: "sess-1",
      agent: "claude",
      work_session_id: "w1",
    });
    expect(write.target).toBe("chat:desktop/p1");
  });

  test("is sent to the same conversation", async () => {
    expect(
      await checkQueued(
        message({ session_id: "sess-1", agent: "claude" }),
        reader({ "agent_chat.state": state() }),
      ),
    ).toEqual({ send: true });
  });

  test("is held when the chat switched agent, moved to another conversation, or its pane is gone", async () => {
    expect(
      await checkQueued(
        message({ session_id: "sess-1", agent: "claude" }),
        reader({ "agent_chat.state": state({ agent: "codex" }) }),
      ),
    ).toEqual({
      conflict: "The chat switched to codex on the desktop meanwhile",
    });
    expect(
      await checkQueued(
        message({ session_id: "sess-1", agent: "claude" }),
        reader({ "agent_chat.state": state({ session_id: "sess-2" }) }),
      ),
    ).toEqual({
      conflict:
        "The chat moved to another conversation on the desktop meanwhile",
    });
    // A switch within one work session is the same conversation.
    expect(
      await checkQueued(
        message({
          session_id: "sess-1",
          agent: "claude",
          work_session_id: "w1",
        }),
        reader({
          "agent_chat.state": state({
            session_id: "sess-2",
            work_session_id: "w1",
          }),
        }),
      ),
    ).toEqual({ send: true });
    const gone: HomeReader = async () => {
      throw new Error("no such pane");
    };
    expect(await checkQueued(message({ session_id: "sess-1" }), gone)).toEqual({
      conflict: "The chat's pane is gone on the desktop",
    });
    // The home away again: not a conflict, it waits.
    const away: HomeReader = async () => {
      throw new Error("not connected to bridge");
    };
    await expect(
      checkQueued(message({ session_id: "sess-1" }), away),
    ).rejects.toThrow("not connected to bridge");
  });

  test("sent anyway once the user says so", async () => {
    expect(
      await checkQueued(
        message({ session_id: "sess-1", agent: "claude" }, true),
        reader({ "agent_chat.state": state({ agent: "codex" }) }),
      ),
    ).toEqual({ send: true });
  });
});

describe("the writes queued on each Work item", () => {
  test("count a change, a comment and a reply on it, held when one waits for the user", () => {
    const byItem = queuedByItem([
      entry({ params: { item: "i1", state: "done" } }),
      entry({
        method: "review.thread.add",
        params: { anchor: { work: { item: "i1" } }, text: "a" },
      }),
      entry({
        method: "review.reply",
        params: { session_id: "s", comment_id: "t", text: "b" },
        base: { thread: "t", resolved: false, item: "i2" },
        state: "conflict",
      }),
      entry({ method: "agent_chat.send", params: { pane_id: "p" } }),
    ]);
    expect([...byItem]).toEqual([
      ["i1", { count: 2, held: false }],
      ["i2", { count: 1, held: true }],
    ]);
  });
});

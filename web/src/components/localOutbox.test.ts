import { afterAll, expect, mock, test } from "bun:test";
import { inIsolatedChild } from "../testIsolated";
import type { State } from "./localChatFeed";

if (
  inIsolatedChild(
    import.meta.path,
    "Native Chat delivery and stream recovery",
    "ROAMGATE_LOCAL_OUTBOX_TEST",
    30000,
  )
) {
  const { installTestDom } = await import("../testDom");
  const dom = installTestDom();
  afterAll(() => dom.restore());
  const sent: string[] = [];
  let fail = false;
  const bridge = {
    status: "connected",
    call: async (_method: string, params: { message_id: string }) => {
      sent.push(params.message_id);
      if (fail) throw new Error("Lost acknowledgement");
      return { ok: true };
    },
  };
  mock.module("../api", () => ({ bridge }));
  const { LocalOutbox } = await import("./localOutbox");
  const { localChatDraftKey } = await import("../terminalComposer");
  const { applyChatPatch } = await import("./localChatFeed");
  const state: State = {
    id: "one",
    label: "Test",
    agent: "test",
    cwd: "/demo",
    title: null,
    updated: 0,
    status: "idle",
    revision: "a",
    messages: [],
    from: 0,
    prompts: [],
  };
  const make = () => new LocalOutbox(state.id, localChatDraftKey(state.id));
  const draft = { id: "m1", text: "first", files: [] };
  const accepted: State = {
    ...state,
    revision: "b",
    messages: [{ ...draft, role: "user" }],
  };
  const noop = () => {};
  test("reconnect and a repeated snapshot only dispatch once, in order", async () => {
    sent.length = 0;
    const queue = make();
    queue.enqueue(draft);
    expect(queue.enqueue(draft)).toBeFalse();
    queue.enqueue({ ...draft, id: "m2", text: "second" });
    bridge.status = "disconnected";
    queue.advance(state, noop);
    expect(sent).toEqual([]);
    bridge.status = "connected";
    queue.advance(state, noop);
    queue.advance(state, noop);
    expect(sent).toEqual(["m1"]);
    await Promise.resolve();
    queue.advance({ ...accepted, status: "blocked" }, noop);
    queue.advance({ ...accepted, status: "working" }, noop);
    expect(sent).toEqual(["m1"]);
    queue.advance(accepted, noop);
    expect(sent).toEqual(["m1", "m2"]);
    queue.clear();
  });
  test("a lost receipt reconciles by message id without a retry", async () => {
    sent.length = 0;
    const queue = make();
    queue.enqueue(draft);
    fail = true;
    await new Promise<void>((done) => queue.advance(state, done));
    fail = false;
    expect(queue.snapshot()[0]?.phase).toBe("failed");
    queue.advance(accepted, noop);
    expect(queue.snapshot()).toHaveLength(0);
    expect(make().snapshot()).toHaveLength(0);
    expect(sent).toEqual(["m1"]);
  });
  test("reload never silently resends an attachment as text", () => {
    sent.length = 0;
    make().enqueue({ ...draft, files: [new File(["contents"], "draft.md")] });
    const restored = make();
    const head = restored.snapshot()[0]!;
    expect(head.names).toEqual(["draft.md"]);
    expect(head.files).toHaveLength(0);
    restored.retry(head);
    restored.advance(state, noop);
    expect(sent).toEqual([]);
    restored.advance(accepted, noop);
    expect(restored.snapshot()).toHaveLength(0);
  });
  test("restored text waits for confirmation and retries with the same id", () => {
    sent.length = 0;
    make().enqueue(draft);
    const queue = make();
    queue.advance(state, noop);
    expect(sent).toEqual([]);
    queue.retry(queue.snapshot()[0]!);
    queue.advance(state, noop);
    expect(sent).toEqual(["m1"]);
    queue.clear();
  });
  test("a stream appends only to its base and accepts a corrected block", () => {
    const first = applyChatPatch(accepted, {
      ...state,
      base: "b",
      revision: "c",
      from: 1,
      messages: [{ role: "assistant", text: "hi" }],
    })!;
    const delta = {
      ...state,
      base: "c",
      revision: "d",
      from: 2,
      append: " there",
    };
    expect(applyChatPatch(accepted, delta)).toBeUndefined();
    expect(
      applyChatPatch(accepted, { ...delta, base: "b", from: 1 }),
    ).toBeUndefined();
    const next = applyChatPatch(first, delta)!;
    expect(next.messages[1]?.text).toBe("hi there");
    expect(first.messages[1]?.text).toBe("hi");
    expect(applyChatPatch(next, delta)).toBeUndefined();
    const corrected = applyChatPatch(next, {
      ...state,
      base: "d",
      revision: "e",
      from: 1,
      messages: [{ role: "assistant", text: "Hello!" }],
    })!;
    expect(corrected.messages.map((m) => m.text)).toEqual(["first", "Hello!"]);
  });
}

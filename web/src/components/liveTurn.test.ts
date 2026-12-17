import { describe, expect, test } from "bun:test";
import type { AgentChatEvent } from "../../../shared/agentChat";
import type { HistoryEntry } from "./agentHistory";
import { groupHistoryChatItems, pairToolSteps } from "./agentHistoryView";
import {
  applyLiveEvent,
  EMPTY_LIVE_TURN,
  LIVE_ITEM_GRACE_MS,
  type LiveTurn,
  liveTurnEntries,
  reconcileLiveTurn,
  withStreamedText,
} from "./liveTurn";

function play(events: AgentChatEvent[], from = EMPTY_LIVE_TURN, now = 1000) {
  return events.reduce((turn, event) => applyLiveEvent(turn, event, now), from);
}

const entry = (extra: Partial<HistoryEntry>): HistoryEntry => ({
  id: "x",
  role: "assistant",
  kind: "message",
  text: "",
  sent_at: "2026-10-29T00:00:00.000Z",
  ...extra,
});

describe("the live turn", () => {
  test("the permission reviewer's decision is a one-line notice that stays its grace", () => {
    const text = "Auto-approved by reviewer: runs the tests it was asked to";
    const turn = play([
      { type: "notice", kind: "reviewer", text },
      { type: "notice", kind: "compact", text: "Compacting" },
    ]);
    expect(liveTurnEntries(turn)).toEqual([
      expect.objectContaining({
        role: "user",
        kind: "message",
        text,
        injected: { kind: "reviewer", label: text },
      }),
    ]);
    // No transcript has it: kept while the turn's items wait, then gone.
    expect(reconcileLiveTurn(turn, [], 2000).items).toHaveLength(1);
    const ended = { ...turn, endedAt: 1000 };
    expect(
      reconcileLiveTurn(ended, [], 1000 + LIVE_ITEM_GRACE_MS + 1).items,
    ).toHaveLength(0);
  });

  test("a failed turn's notice is an error entry that stays until a later turn shows", () => {
    const text = "Codex usage limit reached (via proxy) with gpt-6.1-sol";
    const turn = play([
      { type: "notice", kind: "usage_limit", text },
      {
        type: "notice",
        kind: "turn_failed",
        text: "Maki ended the turn without answering",
      },
      {
        type: "result",
        subtype: "error",
        is_error: true,
        interrupted: false,
        text: "",
      },
    ]);
    expect(liveTurnEntries(turn)).toEqual([
      expect.objectContaining({ role: "assistant", kind: "error", text }),
      expect.objectContaining({
        role: "assistant",
        kind: "error",
        text: "Maki ended the turn without answering",
      }),
    ]);
    // Past the grace: still there, no transcript having a later turn.
    expect(
      reconcileLiveTurn(turn, [], 1000 + LIVE_ITEM_GRACE_MS + 1).items,
    ).toHaveLength(2);
    // A later turn the transcript shows: gone.
    const later = play(
      [
        { type: "block_start", message_id: "m2", index: 0, block: "text" },
        { type: "delta", message_id: "m2", index: 0, text: "Back." },
      ],
      turn,
      5000,
    );
    const shown = [
      entry({ id: "m2", text: "Back.", message_id: "m2", block_index: 0 }),
    ];
    expect(
      reconcileLiveTurn(later, shown, 6000).items.filter(
        (item) => item.kind === "notice",
      ),
    ).toHaveLength(0);
  });

  test("text grows token by token, keyed by message id and block index", () => {
    const turn = play([
      { type: "block_start", message_id: "m1", index: 0, block: "text" },
      { type: "delta", message_id: "m1", index: 0, text: "Hel" },
      { type: "delta", message_id: "m1", index: 0, text: "lo." },
    ]);
    expect(liveTurnEntries(turn)).toEqual([
      expect.objectContaining({
        id: "live:m1:0",
        role: "assistant",
        text: "Hello.",
        message_id: "m1",
        block_index: 0,
      }),
    ]);
  });

  test("thinking blocks are not drawn, nor their deltas", () => {
    const turn = play([
      { type: "block_start", message_id: "m1", index: 0, block: "thinking" },
      { type: "delta", message_id: "m1", index: 0, text: "hmm" },
      { type: "block_stop", message_id: "m1", index: 0, text: "hmm" },
    ]);
    expect(liveTurnEntries(turn)).toEqual([]);
  });

  test("a block's stop gives its whole text", () => {
    const turn = play([
      { type: "block_start", message_id: "m1", index: 1, block: "text" },
      { type: "delta", message_id: "m1", index: 1, text: "Partial" },
      { type: "block_stop", message_id: "m1", index: 1, text: "Partial text." },
    ]);
    expect(liveTurnEntries(turn)[0]?.text).toBe("Partial text.");
  });

  test("an abandoned block (a retry, an interrupt) is dropped", () => {
    const turn = play([
      { type: "block_start", message_id: "m1", index: 0, block: "text" },
      { type: "delta", message_id: "m1", index: 0, text: "Kept." },
      { type: "block_start", message_id: "m1", index: 1, block: "text" },
      { type: "delta", message_id: "m1", index: 1, text: "Dropped" },
      { type: "abandoned", message_id: "m1", from_index: 1 },
    ]);
    expect(liveTurnEntries(turn).map((each) => each.text)).toEqual(["Kept."]);
  });

  test("tools show as a call and a result, paired by tool_use id", () => {
    const turn = play([
      {
        type: "tool_use",
        tool_use_id: "tu1",
        name: "Read",
        input: { file_path: "/a" },
        message_id: "m1",
        index: 0,
      },
      { type: "tool_result", tool_use_id: "tu1", is_error: false, text: "ok" },
    ]);
    expect(liveTurnEntries(turn)).toEqual([
      expect.objectContaining({
        kind: "tool_call",
        tool_name: "Read",
        source_call_id: "tu1",
        text: '{"file_path":"/a"}',
      }),
      expect.objectContaining({
        kind: "tool_result",
        source_call_id: "tu1",
        text: "ok",
      }),
    ]);
  });

  test("a result after the reviewer's notice still names its call's tool", () => {
    const turn = play([
      {
        type: "tool_use",
        tool_use_id: "c1",
        name: "bash",
        input: { command: "ssh mac true" },
        message_id: "maki-msg-1",
        index: 0,
      },
      { type: "notice", kind: "reviewer", text: "Auto-approved by reviewer" },
      { type: "tool_result", tool_use_id: "c1", is_error: false, text: "ok" },
    ]);
    const entries = liveTurnEntries(turn);
    const result = entries[entries.length - 1]!;
    expect(result).toEqual(
      expect.objectContaining({
        kind: "tool_result",
        tool_name: "bash",
        source_call_id: "c1",
      }),
    );
    // Grouped apart from its call, the result alone reads as bash.
    expect(pairToolSteps([result]).map((step) => step.name)).toEqual(["bash"]);
  });

  test("the replayed user message shows, once", () => {
    const user: AgentChatEvent = {
      type: "user",
      uuid: "u1",
      text: "Hi",
      images: 0,
    };
    const turn = play([user, user]);
    expect(liveTurnEntries(turn)).toEqual([
      expect.objectContaining({ role: "user", text: "Hi", uuid: "u1" }),
    ]);
  });

  test("unchanged by an event it does not draw", () => {
    const turn = play([
      { type: "block_start", message_id: "m1", index: 0, block: "text" },
    ]);
    expect(
      applyLiveEvent(
        turn,
        {
          type: "status",
          status: "working",
          tools_running: false,
          activity: null,
        },
        2000,
      ),
    ).toBe(turn);
  });

  test("/clear starts over", () => {
    const turn = play([
      { type: "delta", message_id: "m1", index: 0, text: "Old." },
      { type: "session", session_id: "s2", previous: "s1" },
    ]);
    expect(turn.items).toEqual([]);
  });
});

describe("reconciling with the transcript", () => {
  const streamed = (): LiveTurn =>
    play([
      { type: "user", uuid: "u1", text: "Do it", images: 0 },
      { type: "delta", message_id: "m1", index: 0, text: "On it." },
      {
        type: "tool_use",
        tool_use_id: "tu1",
        name: "Bash",
        input: {},
        message_id: "m1",
        index: 1,
      },
      { type: "tool_result", tool_use_id: "tu1", is_error: false, text: "" },
      { type: "delta", message_id: "m2", index: 0, text: "Done." },
    ]);

  test("an item leaves once its transcript entry is there", () => {
    const history = [
      entry({ id: "a", role: "user", text: "Do it", uuid: "u1" }),
      entry({ id: "b", text: "On it.", message_id: "m1", block_index: 0 }),
      entry({
        id: "c",
        role: "tool",
        kind: "tool_call",
        source_call_id: "tu1",
      }),
    ];
    const left = reconcileLiveTurn(streamed(), history, 1000);
    expect(liveTurnEntries(left).map((each) => each.id)).toEqual([
      "live:result:tu1",
      "live:m2:0",
    ]);
  });

  test("another block of the same message is not taken for it", () => {
    const history = [
      entry({ id: "b", text: "Done.", message_id: "m2", block_index: 1 }),
    ];
    const left = reconcileLiveTurn(streamed(), history, 1000);
    expect(left.items.some((item) => item.key === "m2:0")).toBe(true);
  });

  test("a user message is matched by its words when uuids differ", () => {
    const history = [entry({ id: "a", role: "user", text: "Do  it" })];
    const left = reconcileLiveTurn(streamed(), history, 1000);
    expect(left.items.some((item) => item.kind === "user")).toBe(false);
  });

  test("a message said again waits for its own entry, not the earlier one", () => {
    // "Do it" was said before (its own uuid); this one's is not in yet.
    const history = [
      entry({ id: "a", role: "user", text: "Do it", uuid: "u0" }),
    ];
    const left = reconcileLiveTurn(streamed(), history, 1000);
    expect(left.items.some((item) => item.kind === "user")).toBe(true);
    const settled = reconcileLiveTurn(
      left,
      [...history, entry({ id: "b", role: "user", text: "Do it", uuid: "u1" })],
      1000,
    );
    expect(settled.items.some((item) => item.kind === "user")).toBe(false);
  });

  test("the same object when nothing is settled", () => {
    const turn = streamed();
    expect(reconcileLiveTurn(turn, [], 1000)).toBe(turn);
  });

  test("a finished turn's items go after a grace period anyway", () => {
    const turn = applyLiveEvent(
      streamed(),
      {
        type: "result",
        subtype: "success",
        is_error: false,
        interrupted: false,
        text: "",
      },
      2000,
    );
    expect(reconcileLiveTurn(turn, [], 2000 + 1000).items.length).toBe(5);
    expect(
      reconcileLiveTurn(turn, [], 2000 + LIVE_ITEM_GRACE_MS + 1).items,
    ).toEqual([]);
  });

  test("a running turn's items wait, however long", () => {
    const turn = streamed();
    expect(reconcileLiveTurn(turn, [], 10 * LIVE_ITEM_GRACE_MS)).toBe(turn);
  });

  test("an item the transcript never shows goes on its own turn's clock, whatever turns follow", () => {
    const result = {
      type: "result",
      subtype: "success",
      is_error: false,
      interrupted: false,
      text: "",
    } as const;
    // A reply streamed, then cut by a rewind before any history refresh
    // showed it: the transcript will never have it.
    let turn = applyLiveEvent(streamed(), result, 2000);
    // Turns follow, each starting before the last one's grace is over.
    for (let at = 1; at <= 3; at += 1) {
      const start = 2000 + at * (LIVE_ITEM_GRACE_MS - 1000);
      turn = applyLiveEvent(
        turn,
        { type: "user", uuid: `next-${at}`, text: `next ${at}`, images: 0 },
        start,
      );
      turn = applyLiveEvent(turn, result, start + 500);
    }
    const now = 2000 + 3 * LIVE_ITEM_GRACE_MS;
    const left = reconcileLiveTurn(turn, [], now);
    expect(
      left.items.map((item) => (item.kind === "user" ? item.uuid : item.key)),
    ).toEqual(["next-3"]);
  });

  test("a rewind drops everything streamed", () => {
    const turn = applyLiveEvent(
      streamed(),
      { type: "rewound", uuid: "u1" },
      3000,
    );
    expect(turn.items).toEqual([]);
    expect(turn.endedAt).toBe(3000);
    // Nothing streamed, a turn over: unchanged.
    expect(
      applyLiveEvent(EMPTY_LIVE_TURN, { type: "rewound", uuid: "u1" }, 3000),
    ).toBe(EMPTY_LIVE_TURN);
  });
});

describe("coming in the middle of a turn (a reload)", () => {
  const rain = "Rain falls steadily. Umbrellas tilted against the wind.";

  test("a block drawn from the later deltas only gets all of its text", () => {
    // The page came back while the answer streamed: the deltas since then.
    const tail = play([
      { type: "delta", message_id: "m1", index: 1, text: "ilted against" },
    ]);
    const turn = withStreamedText(
      tail,
      [
        {
          message_id: "m1",
          index: 1,
          text: "Rain falls steadily. Umbrellas tilted against",
          done: false,
        },
      ],
      1000,
    );
    expect(liveTurnEntries(turn).map((each) => each.text)).toEqual([
      "Rain falls steadily. Umbrellas tilted against",
    ]);
    const more = play(
      [{ type: "delta", message_id: "m1", index: 1, text: " the wind." }],
      turn,
    );
    expect(liveTurnEntries(more)[0]?.text).toBe(rain);
  });

  test("a block not drawn yet comes in, one already ahead stays", () => {
    const ahead = play([
      { type: "delta", message_id: "m1", index: 1, text: "Rain falls" },
    ]);
    expect(
      withStreamedText(
        ahead,
        [{ message_id: "m1", index: 1, text: "Rain", done: false }],
        1000,
      ),
    ).toBe(ahead);
    const empty = withStreamedText(
      EMPTY_LIVE_TURN,
      [{ message_id: "m1", index: 1, text: "Rain", done: false }],
      1000,
    );
    expect(empty.endedAt).toBeNull();
    expect(liveTurnEntries(empty).map((each) => each.text)).toEqual(["Rain"]);
    expect(withStreamedText(ahead, [], 1000)).toBe(ahead);
  });

  test("its block leaves once the transcript has it: no second copy", () => {
    const turn = play(
      [
        { type: "delta", message_id: "m1", index: 1, text: " the wind." },
        { type: "block_stop", message_id: "m1", index: 1, text: rain },
      ],
      withStreamedText(
        EMPTY_LIVE_TURN,
        [
          {
            message_id: "m1",
            index: 1,
            text: "Rain falls steadily. Umbrellas tilted against",
            done: false,
          },
        ],
        1000,
      ),
    );
    const history = [
      entry({ id: "t", text: rain, message_id: "m1", block_index: 1 }),
    ];
    expect(reconcileLiveTurn(turn, history, 1000).items).toEqual([]);
  });

  test("a finished block whose index went astray is matched by its words", () => {
    // A complete block given another index than its stream's (a thinking
    // block before it): the browser had no block type to tell.
    const turn = play([
      { type: "block_stop", message_id: "m1", index: 0, text: rain },
    ]);
    expect(liveTurnEntries(turn)).toHaveLength(1);
    const history = [
      entry({ id: "t", text: rain, message_id: "m1", block_index: 1 }),
    ];
    expect(reconcileLiveTurn(turn, history, 1000).items).toEqual([]);
    // Another message with the same words is not it.
    const other = [
      entry({ id: "t", text: rain, message_id: "m0", block_index: 0 }),
    ];
    expect(reconcileLiveTurn(turn, other, 1000)).toBe(turn);
  });
});

describe("what Claude Code puts in the user's turn", () => {
  const report = `<agent-message from="voice-overlay">
[Subagent hand-back] The report follows:
  Committed.
</agent-message>`;
  const task = `<task-notification>
<status>completed</status>
<summary>Agent "Float it" finished</summary>
</task-notification>`;

  test("shows as notices, not as the user's message", () => {
    const turn = play([
      { type: "user", uuid: "a", text: report, images: 0 },
      { type: "user", uuid: "b", text: task, images: 0 },
      {
        type: "user",
        uuid: "c",
        text: "<system-reminder>\nquiet\n</system-reminder>",
        images: 0,
      },
    ]);
    expect(
      liveTurnEntries(turn).map((each) => [
        each.role,
        each.injected?.label,
        each.text,
        each.uuid,
      ]),
    ).toEqual([
      ["user", "Report from voice-overlay", "Committed.", "a"],
      [
        "user",
        'Task finished: Agent "Float it" finished',
        'Agent "Float it" finished',
        "b",
      ],
    ]);
  });

  test("settles into its transcript entry instead of floating at the end", () => {
    const turn = play([
      { type: "user", uuid: "u1", text: "[Voice] Float it", images: 0 },
      { type: "block_start", message_id: "m1", index: 0, block: "text" },
      { type: "block_stop", message_id: "m1", index: 0, text: "On it." },
      { type: "user", uuid: "a", text: report, images: 0 },
      { type: "block_start", message_id: "m2", index: 0, block: "text" },
      { type: "block_stop", message_id: "m2", index: 0, text: "Thanks." },
    ]);
    // The transcript now has all of it, the report by its replay's uuid.
    const history = [
      entry({ id: "1", role: "user", text: "[Voice] Float it", uuid: "u1" }),
      entry({ id: "2", text: "On it.", message_id: "m1", block_index: 0 }),
      entry({
        id: "3",
        role: "user",
        text: "Committed.",
        uuid: "a",
        injected: { kind: "report", label: "Report from voice-overlay" },
      }),
      entry({ id: "4", text: "Thanks.", message_id: "m2", block_index: 0 }),
    ];
    expect(reconcileLiveTurn(turn, history, 2000).items).toEqual([]);
    // Not there yet: it waits, and is not taken for a user message.
    const waiting = reconcileLiveTurn(turn, history.slice(0, 2), 2000);
    expect(waiting.items.map((item) => item.key)).toEqual(["user:a", "m2:0"]);
  });
});

describe("a conversation continued from another agent", () => {
  const continuation = `<roamgate-continuation from="claude" from-name="Claude">
This conversation continues here from Claude; Roamgate kept its history.

The conversation so far:
[#1] User: fix the parser
</roamgate-continuation>`;

  test("settles into an AGY transcript's notice while its turn runs", () => {
    // AGY's transcript has no uuids: shown twice until the turn ended.
    const turn = play([
      {
        type: "user",
        uuid: "roamgate-continuation-1",
        text: continuation,
        images: 0,
      },
      { type: "block_stop", message_id: "m1", index: 0, text: "On it." },
    ]);
    const notice = liveTurnEntries(turn)[0]!;
    expect(notice.injected?.label).toBe("Continued from Claude");
    const history = [
      entry({
        id: "1",
        role: "user",
        text: notice.text,
        injected: {
          kind: notice.injected!.kind,
          label: "Continued from Claude",
        },
      }),
      entry({ id: "2", text: "On it.", message_id: "m1", block_index: 0 }),
    ];
    expect(reconcileLiveTurn(turn, history, 2000).items).toEqual([]);
    // Another continuation's words are not it: it waits.
    const other = [{ ...history[0]!, text: "Something else" }];
    expect(
      reconcileLiveTurn(turn, other, 2000).items.map((i) => i.key),
    ).toEqual(["user:roamgate-continuation-1", "m1:0"]);
  });
});

describe("AGY transcripts without message ids", () => {
  const result = {
    type: "result",
    subtype: "success",
    is_error: false,
    interrupted: false,
    text: "",
  } as const;

  test("a finished AGY assistant message settles instead of repeating below itself on the next turn", () => {
    const reply =
      "You're right -- the round button overlays don't match the gestures.";
    const comment =
      "[Roamgate chat comment]\n- [a1b2c3d4] on your message:\n  yes, i believe so";
    // Turn 1 streams and finishes; AGY's transcript records it with no uuid or message_id.
    const turn1 = play(
      [
        { type: "user", uuid: "u1", text: "Check the overlays", images: 0 },
        {
          type: "block_start",
          message_id: "agy-msg-1",
          index: 0,
          block: "text",
        },
        { type: "delta", message_id: "agy-msg-1", index: 0, text: reply },
        { type: "block_stop", message_id: "agy-msg-1", index: 0 },
        result,
      ],
      EMPTY_LIVE_TURN,
      1000,
    );
    const agyHistory = [
      entry({ id: "h1", role: "user", text: "Check the overlays" }),
      entry({ id: "h2", role: "assistant", text: reply }),
    ];
    expect(reconcileLiveTurn(turn1, agyHistory, 1500).items).toEqual([]);

    // Even if Turn 2 starts working (read_file) before Turn 1 was reconciled,
    // Turn 1's reply must not appear a second time below h2.
    const turn2 = play(
      [
        { type: "user", uuid: "u2", text: comment, images: 0 },
        {
          type: "tool_use",
          tool_use_id: "tc-read",
          name: "read_file",
          input: { path: "app.tsx" },
          message_id: "agy-msg-2",
          index: 0,
        },
      ],
      turn1,
      2000,
    );
    const reconciled = reconcileLiveTurn(turn2, agyHistory, 2500);
    expect(liveTurnEntries(reconciled).map((each) => each.id)).toEqual([
      "live:user:u2",
      "live:tool:tc-read",
    ]);
    const combined = [...agyHistory, ...liveTurnEntries(reconciled)];
    expect(combined.filter((each) => each.text === reply)).toHaveLength(1);
  });

  test("mid-turn AGY text settles once closed while the next streaming block stays live", () => {
    const turn = play([
      { type: "user", uuid: "u1", text: "Fix it", images: 0 },
      { type: "block_start", message_id: "agy-msg-1", index: 0, block: "text" },
      {
        type: "delta",
        message_id: "agy-msg-1",
        index: 0,
        text: "Let me check.\r\n",
      },
      { type: "block_stop", message_id: "agy-msg-1", index: 0 },
      {
        type: "tool_use",
        tool_use_id: "tc-1",
        name: "read_file",
        input: { path: "a.ts" },
        message_id: "agy-msg-1",
        index: 1,
      },
      { type: "block_start", message_id: "agy-msg-1", index: 2, block: "text" },
      {
        type: "delta",
        message_id: "agy-msg-1",
        index: 2,
        text: "Still typing",
      },
    ]);
    const history = [
      entry({ id: "h1", role: "user", text: "Fix it" }),
      entry({ id: "h2", role: "assistant", text: "Let me check." }),
      entry({
        id: "h3",
        role: "tool",
        kind: "tool_call",
        source_call_id: "tc-1",
      }),
    ];
    const left = reconcileLiveTurn(turn, history, 2000);
    expect(liveTurnEntries(left).map((each) => each.id)).toEqual([
      "live:agy-msg-1:2",
    ]);
  });

  test("a repeated identical AGY reply waits for its own turn in the transcript", () => {
    const historyTurn1 = [
      entry({ id: "h1", role: "user", text: "Run build" }),
      entry({ id: "h2", role: "assistant", text: "Done." }),
    ];
    const turn2 = play([
      { type: "user", uuid: "u2", text: "Run tests", images: 0 },
      { type: "block_start", message_id: "agy-msg-2", index: 0, block: "text" },
      { type: "delta", message_id: "agy-msg-2", index: 0, text: "Done." },
      { type: "block_stop", message_id: "agy-msg-2", index: 0 },
      result,
    ]);
    // Turn 2 is not in the transcript yet: neither user nor "Done." drops early.
    expect(
      reconcileLiveTurn(turn2, historyTurn1, 2000).items.map((i) => i.key),
    ).toEqual(["user:u2", "agy-msg-2:0"]);

    // Turn 2's user prompt landed, but its "Done." has not yet: keep waiting.
    const historyUser2 = [
      ...historyTurn1,
      entry({ id: "h3", role: "user", text: "Run tests" }),
    ];
    expect(
      reconcileLiveTurn(turn2, historyUser2, 2000).items.map((i) => i.key),
    ).toEqual(["agy-msg-2:0"]);

    // Turn 2's "Done." landed after Turn 2's user prompt: now it settles.
    const historyDone2 = [
      ...historyUser2,
      entry({ id: "h4", role: "assistant", text: "Done." }),
    ];
    expect(reconcileLiveTurn(turn2, historyDone2, 2000).items).toEqual([]);
  });

  test("a leftover finished AGY reply still settles after the next user prompt lands", () => {
    const turn = play([
      { type: "block_start", message_id: "agy-msg-1", index: 0, block: "text" },
      {
        type: "delta",
        message_id: "agy-msg-1",
        index: 0,
        text: "First reply.",
      },
      { type: "block_stop", message_id: "agy-msg-1", index: 0 },
      result,
    ]);
    const history = [
      entry({ id: "h1", role: "user", text: "First" }),
      entry({ id: "h2", role: "assistant", text: "First reply." }),
      entry({ id: "h3", role: "user", text: "Second" }),
    ];
    expect(reconcileLiveTurn(turn, history, 2000).items).toEqual([]);
  });
});

describe("a turn's tool calls, streamed then the transcript's", () => {
  const result = {
    type: "result",
    subtype: "success",
    is_error: false,
    interrupted: false,
    text: "",
  } as const;
  // What the bridge serves of a call or its result: its payload withheld.
  const call = (id: string): HistoryEntry =>
    entry({
      id: `h-${id}`,
      role: "tool",
      kind: "tool_call",
      tool_name: "Bash",
      source_call_id: id,
      text: "",
      text_bytes: 40,
      text_hash: `hash-${id}`,
    });
  const answer = (id: string): HistoryEntry =>
    entry({
      id: `h-${id}-result`,
      role: "tool",
      kind: "tool_result",
      tool_name: "Bash",
      source_call_id: id,
      text: "",
      text_bytes: 4,
      text_hash: `hash-${id}-result`,
    });
  const shown = (history: HistoryEntry[], turn: LiveTurn, now: number) =>
    groupHistoryChatItems([
      ...history,
      ...liveTurnEntries(reconcileLiveTurn(turn, history, now)),
    ]);

  test("a command's output leaves once the transcript has it, by its record", () => {
    const turn = play([
      {
        type: "block_stop",
        message_id: "synthetic",
        index: 0,
        text: "Reloaded: 11 plugins",
        command_output: { uuid: "out-1" },
      },
      result,
    ]);
    expect(liveTurnEntries(turn)).toMatchObject([
      { uuid: "out-1", command_output: true, text: "Reloaded: 11 plugins" },
    ]);
    const history = [
      entry({ id: "c", role: "user", text: "/reload-plugins" }),
      entry({
        id: "o",
        text: "Reloaded: 11 plugins",
        uuid: "out-1",
        command_output: true,
      }),
    ];
    expect(reconcileLiveTurn(turn, history, 1000).items).toEqual([]);
  });

  test("what a finished turn left that the transcript never shows goes once it shows what came after", () => {
    // A reply the transcript never writes, its turn over.
    const turn = play([
      { type: "block_stop", message_id: "m0", index: 0, text: "Never kept" },
      result,
      { type: "user", uuid: "u1", text: "Next", images: 0 },
    ]);
    expect(reconcileLiveTurn(turn, [], 1000)).toBe(turn);
    const history = [
      entry({ id: "a", role: "user", text: "Next", uuid: "u1" }),
    ];
    expect(reconcileLiveTurn(turn, history, 1000).items).toEqual([]);
  });

  test("a running turn's item waits even when the transcript shows what came after", () => {
    const turn = play([
      { type: "user", uuid: "u1", text: "Go", images: 0 },
      {
        type: "tool_use",
        tool_use_id: "c1",
        name: "Bash",
        input: { command: "ls" },
        message_id: "m1",
        index: 0,
      },
    ]);
    const left = reconcileLiveTurn(turn, [call("c1")], 1000);
    expect(left.items.map((item) => item.key)).toEqual(["user:u1"]);
  });

  test("one block for the turn, in place under its question, as the transcript catches up", () => {
    // In the real order: a command whose output the transcript never
    // shows (a bridge that does not say it is one), then a question and
    // its calls, the history catching up after each event.
    const question = entry({
      id: "h-q",
      role: "user",
      text: "Is the mod running?",
      uuid: "q1",
    });
    const steps: { event?: AgentChatEvent; history?: HistoryEntry[] }[] = [
      {
        event: {
          type: "block_stop",
          message_id: "synthetic",
          index: 0,
          text: "Reloaded: 11 plugins",
        },
      },
      { event: result },
      {
        history: [
          entry({ id: "h-cmd", role: "user", text: "/reload-plugins" }),
        ],
      },
      { event: { type: "user", uuid: "q1", text: question.text, images: 0 } },
      { history: [question] },
    ];
    for (const [at, id] of ["c1", "c2", "c3", "c4", "c5"].entries())
      steps.push(
        {
          event: {
            type: "tool_use",
            tool_use_id: id,
            name: "Bash",
            input: { command: `step ${at}`, description: `Step ${at}` },
            message_id: `m${at}`,
            index: 0,
          },
        },
        { history: [call(id)] },
        {
          event: {
            type: "tool_result",
            tool_use_id: id,
            is_error: false,
            text: "ok",
          },
        },
        { history: [answer(id)] },
      );
    let turn = EMPTY_LIVE_TURN;
    let history: HistoryEntry[] = [];
    let now = 1000;
    let blocks = 0;
    for (const step of steps) {
      now += 500;
      if (step.event) turn = applyLiveEvent(turn, step.event, now);
      if (step.history) history = [...history, ...step.history];
      turn = reconcileLiveTurn(turn, history, now);
      const items = shown(history, turn, now);
      const tools = items.filter((item) => item.type === "tools");
      if (!tools.length) continue;
      blocks += 1;
      // The same block all along, the streamed calls or the transcript's.
      expect(tools.map((item) => item.id)).toEqual(["tools:call:c1"]);
      // Right under the question, and the last thing shown.
      const place = items.indexOf(tools[0]!);
      expect(items[place - 1]).toMatchObject({ entry: { uuid: "q1" } });
      expect(place).toBe(items.length - 1);
    }
    expect(blocks).toBe(20);
  });
});

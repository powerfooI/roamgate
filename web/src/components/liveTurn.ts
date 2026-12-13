import type {
  AgentChatEvent,
  AgentChatStreamedText,
} from "../../../shared/agentChat";
import {
  type InjectedNotice,
  parseInjectedMessage,
} from "../../../shared/injectedMessage";
import type { HistoryEntry } from "./agentHistory";
import { normalizedMessageText } from "./chatOutbox";

/**
 * What conversation mode streams of a turn before Claude Code's transcript
 * has it: the user messages it accepted, its reply text as it is written,
 * its tool calls and their results. Each item stays until the transcript's
 * own entry for it arrives (text by API message id and block index, tools
 * by tool_use id, user messages by uuid), so nothing flickers away nor
 * shows twice.
 */
export type LiveItem = (
  | {
      kind: "user";
      key: string;
      uuid: string;
      text: string;
      images: number;
      at: number;
      /**
       * What Claude Code put in the turn itself (a subagent's report, a
       * task ending), before the user's words (`text`, often none).
       */
      notices?: InjectedNotice[];
    }
  | {
      kind: "text";
      key: string;
      message_id: string;
      index: number;
      text: string;
      done: boolean;
      at: number;
      /**
       * What a command run in Claude Code itself printed: the transcript
       * shows it by this record's uuid, under its command.
       */
      command_output?: { uuid: string };
    }
  | {
      kind: "tool_call";
      key: string;
      tool_use_id: string;
      name: string;
      input: string;
      message_id: string;
      index: number;
      at: number;
    }
  | {
      kind: "tool_result";
      key: string;
      tool_use_id: string;
      text: string;
      is_error: boolean;
      at: number;
    }
  | {
      /**
       * A line Roamgate says in the turn (the permission reviewer's
       * decision, or why the agent's provider failed it): no transcript
       * has it, so it stays its grace.
       */
      kind: "notice";
      key: string;
      text: string;
      at: number;
      /** A failed turn's (a usage limit, a provider error, no answer). */
      failed?: boolean;
    }
) & {
  /**
   * When the turn the item came in ended: it waits for the transcript from
   * then on, whatever turns come after.
   */
  ended?: number;
};

export type LiveTurn = {
  items: readonly LiveItem[];
  /** Block types by `message_id:index`: only text blocks are drawn. */
  blocks: Readonly<Record<string, "text" | "thinking" | "tool_use">>;
  /** When the last turn ended (its result), null while one runs. */
  endedAt: number | null;
};

export const EMPTY_LIVE_TURN: LiveTurn = { items: [], blocks: {}, endedAt: 0 };

/**
 * How long an item of a finished turn waits for its transcript entry before
 * it is dropped anyway (a transcript that never records it, a missed push).
 */
export const LIVE_ITEM_GRACE_MS = 2 * 60_000;

const blockKey = (messageId: string, index: number) => `${messageId}:${index}`;

function withItems(turn: LiveTurn, items: readonly LiveItem[]): LiveTurn {
  return items === turn.items ? turn : { ...turn, items };
}

function inputText(input: unknown): string {
  if (typeof input === "string") return input;
  try {
    return JSON.stringify(input ?? {});
  } catch {
    return "";
  }
}

/** The turn with one more event of the stream; the same object if unchanged. */
export function applyLiveEvent(
  turn: LiveTurn,
  event: AgentChatEvent,
  now: number,
): LiveTurn {
  switch (event.type) {
    case "block_start": {
      const key = blockKey(event.message_id, event.index);
      const blocks = { ...turn.blocks, [key]: event.block };
      const next = { ...turn, blocks, endedAt: null };
      if (event.block !== "text" || turn.items.some((item) => item.key === key))
        return next;
      return {
        ...next,
        items: [
          ...turn.items,
          {
            kind: "text",
            key,
            message_id: event.message_id,
            index: event.index,
            text: "",
            done: false,
            at: now,
          },
        ],
      };
    }
    case "delta": {
      const key = blockKey(event.message_id, event.index);
      const type = turn.blocks[key];
      if (type && type !== "text") return turn;
      const at = turn.items.findIndex((item) => item.key === key);
      if (at < 0)
        return {
          ...turn,
          endedAt: null,
          items: [
            ...turn.items,
            {
              kind: "text",
              key,
              message_id: event.message_id,
              index: event.index,
              text: event.text,
              done: false,
              at: now,
            },
          ],
        };
      const item = turn.items[at]!;
      if (item.kind !== "text") return turn;
      const items = turn.items.slice();
      items[at] = { ...item, text: item.text + event.text };
      return { ...turn, items };
    }
    case "block_stop": {
      const key = blockKey(event.message_id, event.index);
      const at = turn.items.findIndex((item) => item.key === key);
      if (at < 0) {
        // A whole text block without deltas (the CLI's assistant message).
        if (
          event.text === undefined ||
          !event.text.trim() ||
          (turn.blocks[key] && turn.blocks[key] !== "text")
        )
          return turn;
        return {
          ...turn,
          items: [
            ...turn.items,
            {
              kind: "text",
              key,
              message_id: event.message_id,
              index: event.index,
              text: event.text,
              done: true,
              at: now,
              ...(event.command_output
                ? { command_output: event.command_output }
                : {}),
            },
          ],
        };
      }
      const item = turn.items[at]!;
      if (item.kind !== "text") return turn;
      const text = event.text ?? item.text;
      if (item.done && text === item.text) return turn;
      const items = turn.items.slice();
      items[at] = { ...item, text, done: true };
      return { ...turn, items };
    }
    case "abandoned":
      return withItems(
        turn,
        filterItems(
          turn.items,
          (item) =>
            !(
              (item.kind === "text" || item.kind === "tool_call") &&
              item.message_id === event.message_id &&
              item.index >= event.from_index
            ),
        ),
      );
    case "tool_use": {
      const key = `tool:${event.tool_use_id}`;
      const input = inputText(event.input);
      const at = turn.items.findIndex((item) => item.key === key);
      if (at >= 0) {
        const item = turn.items[at]!;
        if (item.kind !== "tool_call" || item.input === input) return turn;
        const items = turn.items.slice();
        items[at] = { ...item, input };
        return { ...turn, items };
      }
      return {
        ...turn,
        endedAt: null,
        items: [
          ...turn.items,
          {
            kind: "tool_call",
            key,
            tool_use_id: event.tool_use_id,
            name: event.name,
            input,
            message_id: event.message_id,
            index: event.index,
            at: now,
          },
        ],
      };
    }
    case "notice": {
      const failed =
        event.kind === "usage_limit" || event.kind === "turn_failed";
      if ((event.kind !== "reviewer" && !failed) || !event.text.trim())
        return turn;
      return {
        ...turn,
        items: [
          ...turn.items,
          {
            kind: "notice",
            key: `notice:${now}:${turn.items.length}`,
            text: event.text,
            at: now,
            ...(failed ? { failed: true } : {}),
          },
        ],
      };
    }
    case "tool_result": {
      const key = `result:${event.tool_use_id}`;
      if (turn.items.some((item) => item.key === key)) return turn;
      return {
        ...turn,
        items: [
          ...turn.items,
          {
            kind: "tool_result",
            key,
            tool_use_id: event.tool_use_id,
            text: event.text,
            is_error: event.is_error,
            at: now,
          },
        ],
      };
    }
    case "user": {
      const key = `user:${event.uuid || now}`;
      if (turn.items.some((item) => item.key === key)) return turn;
      const injected = parseInjectedMessage(event.text);
      const text = injected ? injected.rest : event.text;
      const notices = injected?.notices ?? [];
      if (!text.trim() && !event.images && !notices.length) return turn;
      return {
        ...turn,
        endedAt: null,
        items: [
          ...turn.items,
          {
            kind: "user",
            key,
            uuid: event.uuid,
            text,
            images: event.images,
            at: now,
            ...(notices.length ? { notices } : {}),
          },
        ],
      };
    }
    case "result": {
      // What was being written ends here: an interrupted block keeps its
      // partial text, as Claude Code does.
      const items = turn.items.map((item) => {
        const done =
          item.kind === "text" && !item.done ? { ...item, done: true } : item;
        return done.ended === undefined ? { ...done, ended: now } : done;
      });
      return {
        items: items.some((item, index) => item !== turn.items[index])
          ? items
          : turn.items,
        blocks: {},
        endedAt: now,
      };
    }
    case "session":
      // /clear: another conversation, another transcript.
      return { items: [], blocks: {}, endedAt: now };
    case "rewound":
      // What was streamed is the turns cut, or the transcript's already:
      // nothing of it may stay shown as the conversation's.
      return turn.items.length || turn.endedAt === null
        ? { items: [], blocks: {}, endedAt: now }
        : turn;
    default:
      return turn;
  }
}

/**
 * The turn with the reply text the bridge says it already streamed (a
 * subscription in the middle of a turn, after a reload or a reconnect): a
 * block drawn from the deltas since then only, or not drawn at all, gets
 * all of its text. The same object if unchanged.
 */
export function withStreamedText(
  turn: LiveTurn,
  streamed: readonly AgentChatStreamedText[] | undefined,
  now: number,
): LiveTurn {
  if (!streamed?.length) return turn;
  let items = turn.items;
  let blocks = turn.blocks;
  for (const block of streamed) {
    if (!block.text) continue;
    const key = blockKey(block.message_id, block.index);
    const at = items.findIndex((item) => item.key === key);
    const item = at >= 0 ? items[at]! : null;
    if (item && item.kind !== "text") continue;
    // What came here since: more than the bridge had then.
    if (item?.text.startsWith(block.text)) continue;
    if (blocks[key] !== "text") blocks = { ...blocks, [key]: "text" };
    const next: LiveItem = {
      kind: "text",
      key,
      message_id: block.message_id,
      index: block.index,
      text: block.text,
      done: block.done || !!item?.done,
      at: item?.at ?? now,
    };
    items = item
      ? items.map((each, index) => (index === at ? next : each))
      : [...items, next];
  }
  if (items === turn.items && blocks === turn.blocks) return turn;
  return { ...turn, items, blocks, endedAt: null };
}

function filterItems(
  items: readonly LiveItem[],
  keep: (item: LiveItem) => boolean,
): readonly LiveItem[] {
  const kept = items.filter(keep);
  return kept.length === items.length ? items : kept;
}

const textKey = (messageId: string, text: string) =>
  `${messageId}\u0000${text.trim()}`;

/** The transcript's assistant texts, by API message. */
function assistantTexts(history: readonly HistoryEntry[]): Set<string> {
  const texts = new Set<string>();
  for (const entry of history)
    if (entry.message_id !== undefined && entry.kind === "message")
      texts.add(textKey(entry.message_id, entry.text));
  return texts;
}

/**
 * The assistant messages of the transcript's last few turns, to match by
 * words for a transcript without message ids (AGY's). When `sinceLastUser`
 * is set, only those after the transcript's latest user turn count.
 */
function recentAssistantTexts(
  history: readonly HistoryEntry[],
  sinceLastUser: boolean,
): Set<string> {
  const texts = new Set<string>();
  let seen = 0;
  for (let at = history.length - 1; at >= 0 && seen < 12; at -= 1) {
    const entry = history[at]!;
    if (sinceLastUser && entry.kind === "message" && entry.role === "user")
      break;
    if (
      entry.kind !== "message" ||
      entry.role !== "assistant" ||
      entry.compact_summary ||
      entry.command_output
    )
      continue;
    seen += 1;
    const text = normalizedMessageText(entry.text);
    if (text) texts.add(text);
  }
  return texts;
}

/** The user messages of the transcript's last few turns, to match by text. */
function recentUserTexts(history: readonly HistoryEntry[]): Set<string> {
  const texts = new Set<string>();
  let seen = 0;
  for (let at = history.length - 1; at >= 0 && seen < 12; at -= 1) {
    const entry = history[at]!;
    if (entry.kind !== "message" || entry.role !== "user" || entry.injected)
      continue;
    seen += 1;
    texts.add(normalizedMessageText(entry.text));
  }
  return texts;
}

/**
 * The notices of the transcript's last few user turns (a conversation
 * continued from another agent...), by kind and words, for a transcript
 * without uuids (AGY's).
 */
function recentNoticeTexts(history: readonly HistoryEntry[]): Set<string> {
  const texts = new Set<string>();
  let seen = 0;
  for (let at = history.length - 1; at >= 0 && seen < 12; at -= 1) {
    const entry = history[at]!;
    if (entry.kind !== "message" || entry.role !== "user") continue;
    seen += 1;
    if (entry.injected) texts.add(noticeKey(entry.injected.kind, entry.text));
  }
  return texts;
}

const noticeKey = (kind: string, text: string) =>
  `${kind}\u0000${normalizedMessageText(text)}`;

/**
 * Drops the items the transcript now shows, and those of a finished turn it
 * never showed: in time, or before what came after them. The same object
 * when nothing changes.
 */
export function reconcileLiveTurn(
  turn: LiveTurn,
  history: readonly HistoryEntry[],
  now: number,
  graceMs = LIVE_ITEM_GRACE_MS,
): LiveTurn {
  if (!turn.items.length) return turn;
  const blocks = new Set<string>();
  const calls = new Set<string>();
  const results = new Set<string>();
  const uuids = new Set<string>();
  const outputs = new Set<string>();
  let hasMessageIds = false;
  for (const entry of history) {
    if (entry.message_id !== undefined) {
      hasMessageIds = true;
      if (entry.block_index !== undefined)
        blocks.add(blockKey(entry.message_id, entry.block_index));
    }
    if (entry.source_call_id)
      (entry.kind === "tool_result" ? results : calls).add(
        entry.source_call_id,
      );
    if (entry.uuid && entry.role === "user") uuids.add(entry.uuid);
    if (entry.uuid && entry.command_output) outputs.add(entry.uuid);
  }
  let userTexts: Set<string> | null = null;
  let noticeTexts: Set<string> | null = null;
  let messageTexts: Set<string> | null = null;
  let currentAssistantTexts: Set<string> | null = null;
  let plainAssistantTexts: Set<string> | null = null;
  // By the end of the item's own turn: the turns after it do not keep an
  // item the transcript never showed (a rewind cut it) on screen.
  const expired = (item: LiveItem) => {
    const end = item.ended ?? turn.endedAt;
    return end !== null && now - Math.max(item.at, end) > graceMs;
  };
  const userWaits = (item: Extract<LiveItem, { kind: "user" }>) => {
    if (item.uuid && uuids.has(item.uuid)) return false;
    // A transcript that carries uuids shows this one by its own: the
    // same words said earlier are another message.
    if (item.uuid && uuids.size) return true;
    // Notices only: a transcript that carries uuids has them by
    // uuid, or never; one without (AGY's) shows each by its words.
    if (!item.text.trim() && !item.images) {
      if (uuids.size || !item.notices?.length) return true;
      noticeTexts ??= recentNoticeTexts(history);
      const shown = noticeTexts;
      return !item.notices.every((notice) =>
        shown.has(noticeKey(notice.kind, notice.body.trim() || notice.label)),
      );
    }
    userTexts ??= recentUserTexts(history);
    return !userTexts.has(normalizedMessageText(item.text));
  };
  // For a transcript without message ids (AGY's), a reply block after a
  // user turn the transcript does not show yet cannot be in the transcript
  // either: wait rather than match an earlier turn with the same words.
  let firstWaitingUser = -1;
  let lastUser = -1;
  if (!hasMessageIds) {
    for (let at = 0; at < turn.items.length; at += 1) {
      const item = turn.items[at]!;
      if (item.kind !== "user") continue;
      lastUser = at;
      if (
        firstWaitingUser < 0 &&
        (item.text.trim().length > 0 || (item.notices?.length ?? 0) > 0) &&
        userWaits(item)
      )
        firstWaitingUser = at;
    }
  }
  const waits = (item: LiveItem, at: number) => {
    switch (item.kind) {
      case "text": {
        if (item.command_output) return !outputs.has(item.command_output.uuid);
        if (blocks.has(item.key)) return false;
        if (!item.done) return true;
        if (hasMessageIds) {
          // A block whose index went astray is still the transcript's by
          // its words, in the same API message.
          messageTexts ??= assistantTexts(history);
          return !messageTexts.has(textKey(item.message_id, item.text));
        }
        // A transcript without message ids (AGY's) shows each finished
        // reply block by its words.
        if (firstWaitingUser >= 0 && at > firstWaitingUser) return true;
        const latestTurn =
          item.ended === undefined || (lastUser >= 0 && at > lastUser);
        const shown = latestTurn
          ? (currentAssistantTexts ??= recentAssistantTexts(history, true))
          : (plainAssistantTexts ??= recentAssistantTexts(history, false));
        const text = normalizedMessageText(item.text);
        return !text || !shown.has(text);
      }
      case "tool_call":
        return !calls.has(item.tool_use_id);
      case "tool_result":
        return !results.has(item.tool_use_id);
      case "notice":
        return true;
      case "user":
        return userWaits(item);
    }
    return true;
  };
  // The transcript is written in the stream's order: once it shows an
  // item, it never writes those of a finished turn before it that it
  // does not show yet. Kept, they would sit after the transcript's
  // entries, between them and the live ones of the turn that runs,
  // splitting its tool calls in two blocks.
  const kept = new Set<LiveItem>();
  let passed = false;
  for (let at = turn.items.length - 1; at >= 0; at -= 1) {
    const item = turn.items[at]!;
    // A failed turn's notice is in no transcript: it stays until a later
    // turn is.
    const lasting = item.kind === "notice" && item.failed === true;
    if (!waits(item, at)) passed = true;
    else if (
      (lasting || !expired(item)) &&
      !(passed && item.ended !== undefined)
    )
      kept.add(item);
  }
  return withItems(
    turn,
    filterItems(turn.items, (item) => kept.has(item)),
  );
}

/**
 * The items as chat entries, after the transcript's: provisional ids
 * (`live:`) so a bubble never takes a transcript entry's place.
 */
export function liveTurnEntries(turn: LiveTurn): HistoryEntry[] {
  const entries: HistoryEntry[] = [];
  // A result names its call's tool: a notice between them (the reviewer's)
  // puts it in a group of its own, which otherwise reads "tool".
  const toolNames = new Map<string, string>();
  for (const item of turn.items)
    if (item.kind === "tool_call") toolNames.set(item.tool_use_id, item.name);
  for (const item of turn.items) {
    const sent_at = new Date(item.at).toISOString();
    switch (item.kind) {
      case "user":
        for (const [at, notice] of (item.notices ?? []).entries())
          entries.push({
            id: `live:${item.key}:${at}`,
            role: "user",
            kind: "message",
            text: notice.body.trim() || notice.label,
            sent_at,
            injected: { kind: notice.kind, label: notice.label },
            ...(item.uuid ? { uuid: item.uuid } : {}),
          });
        if (!item.text.trim() && !item.images) break;
        entries.push({
          id: `live:${item.key}`,
          role: "user",
          kind: "message",
          text:
            item.text ||
            (item.images === 1 ? "[an image]" : `[${item.images} images]`),
          sent_at,
          ...(item.uuid ? { uuid: item.uuid } : {}),
        });
        break;
      case "text":
        if (!item.text.trim()) break;
        entries.push({
          id: `live:${item.key}`,
          role: "assistant",
          kind: "message",
          text: item.text,
          sent_at,
          message_id: item.message_id,
          block_index: item.index,
          ...(item.command_output
            ? { uuid: item.command_output.uuid, command_output: true as const }
            : {}),
        });
        break;
      case "tool_call":
        entries.push({
          id: `live:${item.key}`,
          role: "tool",
          kind: "tool_call",
          text: item.input,
          sent_at,
          tool_name: item.name,
          source_call_id: item.tool_use_id,
        });
        break;
      case "tool_result":
        entries.push({
          id: `live:${item.key}`,
          role: "tool",
          kind: "tool_result",
          text: item.text,
          sent_at,
          source_call_id: item.tool_use_id,
          ...(toolNames.has(item.tool_use_id)
            ? { tool_name: toolNames.get(item.tool_use_id) }
            : {}),
          ...(item.is_error ? { is_error: true } : {}),
        });
        break;
      case "notice":
        entries.push(
          item.failed
            ? {
                id: `live:${item.key}`,
                role: "assistant",
                kind: "error",
                text: item.text,
                sent_at,
              }
            : {
                id: `live:${item.key}`,
                role: "user",
                kind: "message",
                text: item.text,
                sent_at,
                injected: { kind: "reviewer", label: item.text },
              },
        );
        break;
    }
  }
  return entries;
}

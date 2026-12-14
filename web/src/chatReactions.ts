import type { AgentChatReaction } from "../../shared/agentChat";

/** The emojis the reaction bar offers first, one tap away. */
export const QUICK_REACTIONS = ["👍", "❤️", "😂", "🎉", "🤔", "👀", "🙏", "👎"];

/** The rest of what the picker offers. */
export const MORE_REACTIONS = [
  "✅",
  "❌",
  "🔥",
  "💯",
  "🚀",
  "👏",
  "🙌",
  "💪",
  "😍",
  "😊",
  "😅",
  "🤣",
  "😮",
  "😢",
  "😡",
  "🤯",
  "😴",
  "🥳",
  "😬",
  "🙈",
  "🤷",
  "🤦",
  "👌",
  "✌️",
  "🤞",
  "👋",
  "💡",
  "⚠️",
  "🐛",
  "🛠️",
  "📌",
  "⭐",
  "🎯",
  "🧠",
  "☕",
  "🍕",
];

/** A message's reactions, oldest first, by its entry id. */
export function reactionsByEntry(
  list: readonly AgentChatReaction[] | undefined,
): ReadonlyMap<string, readonly string[]> {
  const byEntry = new Map<string, string[]>();
  for (const { entry_id, emoji } of list ?? []) {
    const emojis = byEntry.get(entry_id);
    if (!emojis) byEntry.set(entry_id, [emoji]);
    else if (!emojis.includes(emoji)) emojis.push(emoji);
  }
  return byEntry;
}

/**
 * Whether a message can take a reaction: one the transcript keeps (its id
 * stays the same after a reload), not one still being written, queued or on
 * its way.
 */
export function canReactTo(entry: {
  id: string;
  kind: string;
  queued?: boolean;
}): boolean {
  return (
    entry.kind === "message" && !entry.queued && !entry.id.startsWith("live:")
  );
}

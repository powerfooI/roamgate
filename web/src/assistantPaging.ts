import { useCallback, useMemo, useRef, useState } from "react";
import {
  isAssistantMessage,
  type AssistantMessage,
  type AssistantSnapshot,
  type AssistantToolActivity,
} from "../../shared/assistant";
import { bridge } from "./api";

/** How many earlier messages one "Show earlier" reads. */
export const EARLIER_PAGE = 30;

/** Ranger's chat as this page holds it: the earlier messages it read, then
 * the last ones each state carries. */
export type HeldMessages = {
  sessionId: string | undefined;
  older: AssistantMessage[];
  window: AssistantMessage[];
};

export const NO_MESSAGES: HeldMessages = {
  sessionId: undefined,
  older: [],
  window: [],
};

/**
 * The messages held after a new state: the ones its last messages moved
 * past stay on screen, before them, and none the chat no longer counts.
 */
export function slideMessages(
  held: HeldMessages,
  snapshot: AssistantSnapshot,
): HeldMessages {
  const sessionId = snapshot.session_id;
  const window = snapshot.messages;
  if (held.sessionId !== sessionId || held.window === window)
    return held.sessionId === sessionId
      ? held
      : { sessionId, older: [], window };
  const first = window[0];
  const at = first ? held.window.findIndex(({ id }) => id === first.id) : -1;
  // A window that moved past everything held: what lay between is unknown.
  const moved = at < 0 && held.window.length > 0 && window.length > 0;
  const shown = new Set(window.map(({ id }) => id));
  let older = moved
    ? []
    : [...held.older, ...held.window.slice(0, Math.max(at, 0))].filter(
        ({ id }) => !shown.has(id),
      );
  const earlier = snapshot.earlier_messages ?? 0;
  if (older.length > earlier) older = older.slice(older.length - earlier);
  return { sessionId, older, window };
}

/** The state with the earlier messages read before its own. */
export function heldSnapshot(
  snapshot: AssistantSnapshot,
  held: HeldMessages,
): AssistantSnapshot {
  if (!held.older.length) return snapshot;
  const remaining = (snapshot.earlier_messages ?? 0) - held.older.length;
  const shown: AssistantSnapshot = {
    ...snapshot,
    messages: [...held.older, ...snapshot.messages],
  };
  if (remaining > 0) shown.earlier_messages = remaining;
  else delete shown.earlier_messages;
  return shown;
}

/** Up to `limit` messages before `before` in the open chat. */
export async function getEarlierAssistantMessages(
  sessionId: string,
  before: string,
  limit = EARLIER_PAGE,
): Promise<AssistantMessage[]> {
  const value: unknown = await bridge.call("bridge.assistant.messages", {
    session_id: sessionId,
    before,
    limit,
  });
  const messages = (value as { messages?: unknown } | null)?.messages;
  if (!Array.isArray(messages) || !messages.every(isAssistantMessage))
    throw new Error("Invalid Ranger messages received from the bridge.");
  return messages;
}

/** A tool call's arguments and output, whole. */
export async function getAssistantToolDetails(
  messageId: string,
  toolId: string,
): Promise<AssistantToolActivity> {
  const value: unknown = await bridge.call("bridge.assistant.tool", {
    message_id: messageId,
    tool_id: toolId,
  });
  const tool = (value as { tool?: Record<string, unknown> } | null)?.tool;
  if (
    !tool ||
    typeof tool !== "object" ||
    tool.id !== toolId ||
    typeof tool.name !== "string" ||
    (tool.arguments !== undefined && typeof tool.arguments !== "string") ||
    (tool.output !== undefined && typeof tool.output !== "string")
  )
    throw new Error("Invalid Ranger tool call received from the bridge.");
  return tool as AssistantToolActivity;
}

/**
 * Ranger's state with the earlier messages this page read, and the read of
 * the next page of them.
 */
export function useEarlierAssistantMessages(
  snapshot: AssistantSnapshot | null,
  onError: (message: string) => void,
) {
  const held = useRef<HeldMessages>(NO_MESSAGES);
  const [pages, setPages] = useState(0);
  const [loading, setLoading] = useState(false);
  const shown = useMemo(() => {
    if (!snapshot) return null;
    held.current = slideMessages(held.current, snapshot);
    return heldSnapshot(snapshot, held.current);
    // `pages` changes when a page of earlier messages lands in `held`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [snapshot, pages]);
  const loadEarlier = useCallback(async () => {
    const from = held.current;
    const first = from.older[0] ?? from.window[0];
    if (!from.sessionId || !first) return;
    setLoading(true);
    try {
      const page = await getEarlierAssistantMessages(from.sessionId, first.id);
      const now = held.current;
      const currentFirst = now.older[0] ?? now.window[0];
      // A disjoint live window invalidates the old page's anchor.
      if (now.sessionId !== from.sessionId || currentFirst?.id !== first.id)
        return;
      const have = new Set([...now.older, ...now.window].map(({ id }) => id));
      held.current = {
        ...now,
        older: [...page.filter(({ id }) => !have.has(id)), ...now.older],
      };
      setPages((count) => count + 1);
    } catch (error) {
      onError(error instanceof Error ? error.message : String(error));
    } finally {
      setLoading(false);
    }
  }, [onError]);
  return { snapshot: shown, loading, loadEarlier };
}

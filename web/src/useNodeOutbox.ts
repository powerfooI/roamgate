import { useEffect, useMemo, useState } from "react";
import { bridge } from "./api";
import { type OutboxEntry, queuedReviewWrites } from "./nodeOffline";
import type { PendingWrite } from "./reviewPending";

/**
 * The writes a node page queued for its home (Mac node phase 4), kept
 * fresh by the node's pushes; none on any other page.
 */
export function useNodeOutbox(): readonly OutboxEntry[] {
  const [entries, setEntries] = useState(() => bridge.nodeOutbox);
  useEffect(() => {
    setEntries(bridge.nodeOutbox);
    return bridge.onNodeOutbox(() => setEntries(bridge.nodeOutbox));
  }, []);
  return entries;
}

/**
 * A review's comments and replies queued for the home, drawn as writes on
 * their way: `sessionId` names the review, `workItem` an item whose review
 * the first comment makes.
 */
export function useQueuedReviewWrites(where: {
  sessionId?: string;
  workItem?: string;
}): PendingWrite[] {
  const entries = useNodeOutbox();
  const { sessionId, workItem } = where;
  return useMemo(
    () =>
      entries.length
        ? queuedReviewWrites(entries, {
            ...(sessionId ? { sessionId } : {}),
            ...(workItem ? { workItem } : {}),
          })
        : [],
    [entries, sessionId, workItem],
  );
}

/** Sends a queued write again (without its check) or gives it up. */
export const queuedWriteActions = {
  retry: (id: string) => bridge.retryQueued(id, true),
  discard: (id: string) => bridge.discardQueued(id),
};

/**
 * The writes on their way with a review's queued ones in them (a queued
 * one replaces the page's own write of the same id): what its threads
 * draw, each queued one marked so until it is sent.
 */
export function useWithQueuedWrites(
  pending: readonly PendingWrite[],
  where: { sessionId?: string; workItem?: string },
): PendingWrite[] {
  const queued = useQueuedReviewWrites(where);
  return useMemo(() => {
    if (!queued.length) return pending as PendingWrite[];
    const ids = new Set(queued.map((write) => write.id));
    return [...pending.filter((write) => !ids.has(write.id)), ...queued];
  }, [pending, queued]);
}

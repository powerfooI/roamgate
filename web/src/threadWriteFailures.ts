import { useSyncExternalStore } from "react";

/*
 * Writes on a thread that failed (resolving, reopening, deleting), and why,
 * by thread: its card says it, so a click that did nothing never stays
 * silent. The next write on the thread clears it.
 */

const failures = new Map<string, string>();
const listeners = new Set<() => void>();

function publish() {
  for (const listener of listeners) listener();
}

/** Records why a write on a thread failed (null clears it). */
export function setThreadWriteFailure(thread: string, message: string | null) {
  if (
    message === null ? !failures.has(thread) : failures.get(thread) === message
  )
    return;
  if (message === null) failures.delete(thread);
  else failures.set(thread, message);
  publish();
}

/** Why the last write on a thread failed, if it did. */
export function threadWriteFailure(thread: string): string | null {
  return failures.get(thread) ?? null;
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** threadWriteFailure, kept current. */
export function useThreadWriteFailure(thread: string): string | null {
  return useSyncExternalStore(
    subscribe,
    () => threadWriteFailure(thread),
    () => null,
  );
}

/**
 * Runs a write on a thread: its failure, if any, recorded for its card
 * (what was tried and why it failed), a success clearing an earlier one.
 */
export function trackThreadWrite(
  thread: string,
  what: string,
  write: Promise<unknown>,
): Promise<void> {
  setThreadWriteFailure(thread, null);
  return write.then(
    () => setThreadWriteFailure(thread, null),
    (error: unknown) => {
      const reason = error instanceof Error ? error.message : String(error);
      setThreadWriteFailure(thread, `Could not ${what}: ${reason || "failed"}`);
    },
  );
}

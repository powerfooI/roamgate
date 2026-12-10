import { useEffect, useState } from "react";
import { workCall } from "./work";

/** An item's issue in the project's GitHub mirror. */
export type WorkMirrorIssue = { number: number; url: string };

/** A project's GitHub mirror, as `bridge.work.mirror.*` answer it. */
export type WorkMirrorSettings = {
  project: string;
  enabled: boolean;
  repo: string | null;
  lastSyncAt: string | null;
  error: string | null;
  stoppedAt: string | null;
  retryAfter: string | null;
  issues: Record<string, WorkMirrorIssue>;
};

/** What a mirror call answers (`report`: a run's, for `mirror.sync`). */
export type WorkMirrorAnswer = {
  mirror: WorkMirrorSettings;
  report?: {
    created: number;
    updated: number;
    comments: number;
    incoming: number;
    labels: number;
  };
};

/** How long a project's issues are reused before they are asked again. */
const FRESH_MS = 60_000;
const cache = new Map<
  string,
  { at: number; issues: Promise<Record<string, WorkMirrorIssue>> }
>();

/** The issues of a project's mirror, asked at most once a minute. */
export function mirroredIssues(
  project: string,
): Promise<Record<string, WorkMirrorIssue>> {
  const found = cache.get(project);
  if (found && Date.now() - found.at < FRESH_MS) return found.issues;
  const issues = workCall<WorkMirrorAnswer>("mirror.get", { project })
    .then((answer) => answer.mirror.issues ?? {})
    .catch(() => ({}));
  cache.set(project, { at: Date.now(), issues });
  return issues;
}

/** A mirror answer just read: its issues replace the cached ones. */
export function rememberMirror(answer: WorkMirrorAnswer) {
  cache.set(answer.mirror.project, {
    at: Date.now(),
    issues: Promise.resolve(answer.mirror.issues ?? {}),
  });
}

/** The GitHub issue an item is mirrored as, if any. */
export function useMirroredIssue(
  project: string | null | undefined,
  item: string,
): WorkMirrorIssue | null {
  const [issue, setIssue] = useState<WorkMirrorIssue | null>(null);
  useEffect(() => {
    setIssue(null);
    if (!project) return;
    let cancelled = false;
    void mirroredIssues(project).then((issues) => {
      if (!cancelled) setIssue(issues[item] ?? null);
    });
    return () => {
      cancelled = true;
    };
  }, [project, item]);
  return issue;
}

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  isReviewGoneCode,
  type ReviewCommit,
  type ReviewDiff,
  type ReviewGoneCode,
  type ReviewTarget,
} from "../../shared/review";
import { reviewDiffAsChanges, stepView, viewName } from "./changesViews";
import { reviewCall } from "./review";
import { ReviewDiffs, ViewLoad } from "./reviewDiffLoad";
import { followCommit } from "./reviewFollow";
import { type CommitChoice, commitChoices, searchCommits } from "./reviewModel";
import { findFile } from "./reviewNavigation";
import { readReviewPlace, writeReviewPlace } from "./reviewPlace";
import { store } from "./store";
import { useReloadOnReconnect } from "./useReloadOnReconnect";
import type { GitDiffEntry, GitDiffFile } from "./types";

/*
 * The review's views in Changes, on its commit bar: all the changes, or one
 * commit at a time (`<` `>`, `gc`, `:commit`, `:all`), oldest first, the
 * commit's message as a file; a branch with nothing of its own shows its
 * history, latest first. After a reload the commit shown is followed through
 * a rebase or a reword (reviewFollow.ts). The view shown is kept per review
 * (reviewPlace.ts). Reads only: a scope with no review yet is read by its
 * target (`review.diff` with no session), never opened.
 */

/** Where the views are read: the review's session, or the scope's target. */
export type ViewsSource =
  | { sessionId: string }
  | { workspaceId: string; path: string; target: ReviewTarget };

export type ChangesViews = {
  /** Whether the views apply (a review of commits shown). */
  active: boolean;
  /** The review's commits, oldest first; null until read (or none apply). */
  commits: ReviewCommit[] | null;
  /** The commits are the review shown's, read at its remembered view. */
  ready: boolean;
  /** A branch with nothing of its own: its history, latest first. */
  history: boolean;
  /** The commit shown; null for all the changes. */
  sha: string | null;
  current: ReviewCommit | null;
  /** How the bar names the view; null with no commits to step through. */
  name: { head: string; subject: string } | null;
  /**
   * The view's files when Changes' own are not what it shows (a commit, or
   * a review whose all-changes view is not the scope's).
   */
  shown: {
    entries: GitDiffEntry[];
    files: Record<string, GitDiffFile>;
    /** Files being read, and why one failed (by `branch:path`). */
    loadingKeys: string[];
    fileErrors: Record<string, string>;
  } | null;
  /**
   * The view `shown` is (a commit's sha, null for all the changes): the
   * one shown before while the next one is read; undefined with none.
   */
  shownSha: string | null | undefined;
  /**
   * A file of the view wanted now (picked, Load diff, Retry): its patch
   * read next, large or generated as it may be.
   */
  loadFile: (path: string) => void;
  /**
   * The file the reader was left in is listed but not read yet: the
   * place waits for it (it is read first).
   */
  placePending: boolean;
  /** The files near the reader (and the next few): read soon. */
  loadNearby: (paths: readonly string[]) => void;
  loading: boolean;
  /** What the views said last: loading a commit, why one failed. */
  status: string;
  /** The last read failed (Retry reads it again). */
  failed: boolean;
  /**
   * The last read failed as the review's code is gone from its checkout
   * (its base, head or checkout): nothing of it can be shown.
   */
  gone: ReviewGoneCode | null;
  /** The code changed since it was read: a reload shows it. */
  changed: boolean;
  /** The head the view's diff was read at (the review's, for all changes). */
  headSha: string | null;
  picker: { query: string; at: number; choices: CommitChoice[] } | null;
  /**
   * A view shown: all the changes (null) or a commit; `gone`: a commit no
   * longer in the review (a thread's, rewritten out), named as it was.
   */
  show: (
    sha: string | null,
    gone?: { subject?: string; parent?: string },
  ) => void;
  step: (direction: 1 | -1) => void;
  openPicker: (query?: string) => void;
  movePicker: (step: number) => void;
  setPickerQuery: (query: string) => void;
  pick: (choice: CommitChoice | undefined) => void;
  /** `:commit` and `:commits`: by number, words, or the picker. */
  command: (name: "commit" | "commits", argument: string) => void;
  reload: () => void;
  /**
   * A path found in no file of the view shown: the nearest other view
   * with a file whose path matches, gone to; false when none has.
   */
  searchElsewhere: (pattern: string) => Promise<string | null>;
  /**
   * A file as the view shows it (its new side: the commit's, the head's),
   * for the lines Changes reveals around a hunk.
   */
  readFile: (path: string) => Promise<string>;
};

const say = (message: string) => store.notify({ kind: "info", message });

export function useChangesViews({
  connectionId,
  source,
  enabled,
  native,
  placeKey,
  where,
}: {
  connectionId: string;
  source: ViewsSource | null;
  /** The views apply (a review of commits). */
  enabled: boolean;
  /** Changes' own files are the all-changes view (the Branch scope). */
  native: boolean;
  /** Where the view shown is remembered. */
  placeKey: string;
  where: { root: string; workspaceId: string };
}): ChangesViews {
  const active = enabled && !!source;
  const sourceKey = source ? JSON.stringify(source) : "";
  const [generation, setGeneration] = useState(0);
  const [commits, setCommits] = useState<ReviewCommit[] | null>(null);
  /** The place the commits were read for. */
  const [readFor, setReadFor] = useState("");
  const readForRef = useRef(readFor);
  readForRef.current = readFor;
  const [sha, setSha] = useState<string | null>(null);
  /** A commit shown that is no longer in the review (a thread's). */
  const [goneCommit, setGoneCommit] = useState<ReviewCommit | null>(null);
  /** The view shown's diff, read file by file; `drawn` its version. */
  const [diff, setDiff] = useState<ViewLoad | null>(null);
  /** The view `diff` is: its commit, null for all the changes. */
  const [diffSha, setDiffSha] = useState<string | null>(null);
  const [drawn, setDrawn] = useState(0);
  const [loading, setLoading] = useState(false);
  const [status, setStatus] = useState("");
  /** Why the last read failed; null once one succeeds. */
  const [failure, setFailure] = useState<string | null>(null);
  const [goneCode, setGoneCode] = useState<ReviewGoneCode | null>(null);
  /** A failed read: why, and whether it is a review whose code is gone. */
  const failWith = useCallback((error: unknown) => {
    const message = error instanceof Error ? error.message : String(error);
    const code = (error as { code?: unknown } | null)?.code;
    setFailure(message);
    setGoneCode(isReviewGoneCode(code) ? code : null);
    setStatus(`Cannot load the diff: ${message}`);
  }, []);
  const [changed, setChanged] = useState(false);
  const [pickerState, setPickerState] = useState<{
    query: string;
    at: number;
  } | null>(null);
  const diffs = useRef(new ReviewDiffs<ViewLoad>());
  /**
   * The view whose files are read: the one shown, or the one about to be
   * (shown once the reader's file is read); null for Changes' own.
   */
  const diffRef = useRef<ViewLoad | null>(null);
  /**
   * The view a review opens on, asked with its commits rather than after
   * them: its place, and the answer.
   */
  const firstRead = useRef<{
    source: string;
    /** By view: `first` (the oldest commit's, else all the changes),
     * `all`, or a commit's sha. */
    reads: Map<string, Promise<ReviewDiff | null>>;
  } | null>(null);
  /**
   * The commits read for a source, kept while its place is settled (an
   * Automatic base known after the read): asked once, not again.
   */
  const commitsRead = useRef<{
    source: string;
    follow: string | null;
    answer: Promise<{
      commits: ReviewCommit[];
      patchIds?: Record<string, string>;
    }>;
  } | null>(null);
  const shaRef = useRef(sha);
  shaRef.current = sha;
  const commitsRef = useRef(commits);
  commitsRef.current = commits;
  /** The place was read for this review: a reload follows the view. */
  const placeRead = useRef("");

  const call = useCallback(
    <T>(method: string, params: Record<string, unknown> = {}) => {
      const from = JSON.parse(sourceKey || "{}") as ViewsSource;
      return reviewCall<T>(connectionId, method, {
        ...("sessionId" in from
          ? { session_id: from.sessionId }
          : {
              workspace_id: from.workspaceId,
              checkout: from.path,
              target: from.target,
            }),
        ...params,
      });
    },
    [connectionId, sourceKey],
  );

  // A review shown anew: its views are read anew.
  // biome-ignore lint/correctness/useExhaustiveDependencies: by its key
  useEffect(() => {
    diffs.current.clear();
    // Read again when shown again: only a place settled while shown (an
    // Automatic base read since) follows the reads made.
    commitsRead.current = null;
    firstRead.current = null;
    diffRef.current = null;
    setDiff(null);
    setChanged(false);
    setPickerState(null);
    if (!active) {
      setCommits(null);
      setSha(null);
    }
  }, [active, sourceKey]);

  // The commits, the view: the one remembered, else the oldest commit; a
  // reload follows the commit shown.
  useEffect(() => {
    if (!active) return;
    let cancelled = false;
    const first = placeRead.current !== placeKey;
    const remembered = first ? readReviewPlace(placeKey) : null;
    const known = commitsRef.current;
    const was: {
      commit: string | null;
      subject?: string;
      index?: number;
      count?: number;
    } | null = first
      ? remembered
      : (() => {
          const shown = shaRef.current;
          const index = known?.findIndex((c) => c.sha === shown) ?? -1;
          return {
            commit: shown,
            ...(index >= 0
              ? {
                  subject: known![index]!.subject,
                  index,
                  count: known!.length,
                }
              : {}),
          };
        })();
    // The view it opens on is read with the commits, not after them:
    // nothing remembered, the oldest commit (else all the changes); else
    // the one remembered, which the commits most often still hold.
    const readKey = `${generation}\n${sourceKey}`;
    const view = was ? was.commit : undefined;
    const viewKey = view === undefined ? "first" : (view ?? "all");
    if (firstRead.current?.source !== readKey)
      firstRead.current = { source: readKey, reads: new Map() };
    const reads = firstRead.current.reads;
    // (All the changes of the Branch scope are Changes' own files.)
    if (
      first &&
      !reads.has(viewKey) &&
      !(view === null && native) &&
      !diffs.current.get(view ?? "")
    )
      reads.set(
        viewKey,
        (view === undefined
          ? call<ReviewDiff>("review.diff", { summary: true, first: true })
          : call<ReviewDiff>("review.diff", {
              summary: true,
              ...(view ? { commit: view } : {}),
            }).then((diff) => ({ ...diff, view }))
        ).catch(() => null),
      );
    // One read of the commits per source: a place settled after it (an
    // Automatic base read since) follows the same list, unless the commit
    // it follows is not in it and was not asked after.
    const follow = was?.commit ?? null;
    const asked = commitsRead.current;
    const reuse =
      asked && asked.source === readKey
        ? asked.answer.then((result) =>
            !follow ||
            asked.follow === follow ||
            result.commits.some((commit) => commit.sha === follow)
              ? result
              : null,
          )
        : Promise.resolve(null);
    void reuse
      .catch(() => null)
      .then((known) => {
        if (known) return known;
        const answer = call<{
          commits: ReviewCommit[];
          patchIds?: Record<string, string>;
        }>("review.commits", {
          recheck: true,
          ...(follow ? { follow } : {}),
        });
        commitsRead.current = { source: readKey, follow, answer };
        // A failed read is not kept: the next one asks again.
        answer.catch(() => {
          if (commitsRead.current?.answer === answer)
            commitsRead.current = null;
        });
        return answer;
      })
      .then(
        (result) => {
          if (cancelled) return;
          placeRead.current = placeKey;
          const list = result.commits;
          const start = list[0]?.sha ?? null;
          let next: string | null;
          if (!was) next = start;
          else if (was.commit === null)
            next = list[0]?.history === true ? start : null;
          else {
            const found = followCommit(
              {
                sha: was.commit,
                ...(was.subject !== undefined ? { subject: was.subject } : {}),
                ...(was.index !== undefined ? { index: was.index } : {}),
                ...(was.count !== undefined ? { count: was.count } : {}),
              },
              list,
              result.patchIds,
            );
            const label = found
              ? `${found.index + 1}/${list.length} ${found.sha.slice(0, 8)}`
              : "";
            // Gone, with nothing it became: all the changes (a branch's
            // history has no such view: the nearest commit).
            const lost = !found || found.how === "nearest";
            next =
              lost && list[0]?.history !== true ? null : (found?.sha ?? start);
            if (lost && next === null)
              say(
                `The commit you were on (${was.subject ?? was.commit.slice(0, 8)}) is gone; showing all the changes.`,
              );
            else if (lost)
              say(`The commit you were on is gone; showing ${label}.`);
            else if (found && found.how !== "same")
              say(`Following the rewritten commit: ${label}.`);
          }
          setCommits(list);
          setReadFor(placeKey);
          setSha(next);
        },
        (error: unknown) => {
          if (cancelled) return;
          // Read before: the review stays on the view it shows; not another
          // review's (the scope shown before), which it is not. Never read
          // (a reload while the server restarts): its remembered place is
          // kept, not written over, and read again with the next try.
          if (commitsRef.current === null || readForRef.current !== placeKey) {
            setCommits([]);
            setSha(null);
          }
          if (first) setReadFor("");
          else placeRead.current = placeKey;
          failWith(error);
        },
      );
    return () => {
      cancelled = true;
    };
  }, [active, call, generation, placeKey, sourceKey, native, failWith]);

  const index = commits?.findIndex((commit) => commit.sha === sha) ?? -1;
  const current =
    index >= 0
      ? commits![index]!
      : sha && goneCommit?.sha === sha
        ? goneCommit
        : null;
  const history = commits?.[0]?.history === true;
  /** The view comes from the review's diff, not Changes' own files. */
  const own = !active || commits === null || (sha === null && native);

  /**
   * Reads a view's files still to read while it is the one shown (and
   * `current` holds), drawing each answer.
   */
  const pumpView = useCallback(
    (
      view: ViewLoad,
      commit: string | null,
      current: () => boolean,
      read?: () => void,
    ) =>
      view.pump(
        (files) =>
          call<ReviewDiff>("review.diff", {
            ...(commit ? { commit } : {}),
            base: view.diff.baseSha,
            head: view.diff.headSha,
            files: files.map(({ path, oldPath }) => ({ path, oldPath })),
          }).then((read) => read.files),
        () => current() && diffRef.current === view,
        () => {
          read?.();
          if (diffRef.current === view) setDrawn(view.version);
        },
      ),
    [call],
  );

  // The view's diff, when not Changes' own; the latest request wins. Its
  // files are listed at once, their patches read a few at a time after.
  useEffect(() => {
    if (own) {
      diffRef.current = null;
      setDiff(null);
      setLoading(false);
      return;
    }
    const key = sha ?? "";
    const request = diffs.current.begin(key);
    const show = (view: ViewLoad) => {
      diffRef.current = view;
      // The file the reader was left in, read first; the view shows once it
      // is (a reload keeps the one read before till then), so the cursor
      // stays on its line.
      const left = readReviewPlace(placeKey)?.path;
      const waiting = left && view.ask(left) ? left : null;
      let shown = false;
      const reveal = () => {
        if (shown || diffRef.current !== view) return;
        if (waiting && !view.files.has(waiting) && !view.errors.has(waiting))
          return;
        shown = true;
        setDiff(view);
        setDiffSha(sha);
        setDrawn(view.version);
      };
      reveal();
      pumpView(view, sha, () => request.current(), reveal);
    };
    if (request.cached) {
      setLoading(false);
      show(request.cached);
      return;
    }
    setLoading(true);
    if (sha) setStatus(`Loading commit ${sha.slice(0, 8)}...`);
    const early =
      firstRead.current?.source === `${generation}\n${sourceKey}`
        ? (firstRead.current.reads.get(sha ?? "all") ??
          firstRead.current.reads.get("first"))
        : undefined;
    const answer = early
      ? early.then((first) =>
          first && (first.view ?? null) === (sha ?? null)
            ? first
            : call<ReviewDiff>("review.diff", {
                summary: true,
                ...(sha ? { commit: sha } : {}),
              }),
        )
      : call<ReviewDiff>("review.diff", {
          summary: true,
          ...(sha ? { commit: sha } : {}),
        });
    void answer.then(
      (loaded) => {
        const view = new ViewLoad(loaded);
        if (!request.done(view)) return;
        setStatus("");
        setFailure(null);
        setGoneCode(null);
        setLoading(false);
        show(view);
      },
      (error: unknown) => {
        if (!request.current()) return;
        setLoading(false);
        failWith(error);
      },
    );
  }, [call, own, sha, generation, failWith, placeKey, sourceKey, pumpView]);

  // The view shown is remembered with the review.
  useEffect(() => {
    if (!active || commits === null || placeRead.current !== placeKey) return;
    const at = commits.findIndex((commit) => commit.sha === sha);
    writeReviewPlace(placeKey, {
      ...(readReviewPlace(placeKey) ?? {}),
      commit: sha,
      ...(at >= 0
        ? { subject: commits[at]!.subject, index: at, count: commits.length }
        : {}),
    });
  }, [active, commits, sha, placeKey]);

  // The code as read, checked every few seconds: a change offers a reload.
  const loadedState = useRef<string | null>(null);
  const reloadRef = useRef<() => void>(() => {});
  useEffect(() => {
    if (!active) return;
    let cancelled = false;
    loadedState.current = null;
    setChanged(false);
    void call<{ state: string }>("review.state").then(
      (result) => {
        if (!cancelled) loadedState.current = result.state || null;
      },
      () => {},
    );
    let busy = false;
    const check = async () => {
      if (busy || document.hidden) return;
      busy = true;
      try {
        const { state } = await call<{ state: string }>("review.state");
        if (cancelled || !state) return;
        // None at first: a merge request read for the first time answers
        // once its record is read, the one its diff was read with.
        if (loadedState.current === null) {
          loadedState.current = state;
          return;
        }
        if (state === loadedState.current) return;
        // A merge request opens on the head last read and is read again
        // behind it: pushed since, its new head is read at once.
        if (state.startsWith("mr:") && loadedState.current.startsWith("mr:")) {
          say("The merge request was pushed: showing its new head.");
          reloadRef.current();
        } else setChanged(true);
      } catch {
      } finally {
        busy = false;
      }
    };
    // Soon after opening too: the merge request's read behind it.
    const soon = setTimeout(check, 3000);
    const timer = setInterval(check, 5000);
    return () => {
      cancelled = true;
      clearTimeout(soon);
      clearInterval(timer);
    };
  }, [active, call, generation]);

  // Drawn again as each file arrives (`drawn`, the view's version).
  const shown = useMemo(
    () =>
      own || !diff || drawn < 0
        ? null
        : reviewDiffAsChanges(diff.diff, where, current, diff),
    [own, diff, drawn, where, current],
  );

  const leftIn = diff && !own ? readReviewPlace(placeKey)?.path : undefined;
  const placePending =
    !!leftIn &&
    !!diff &&
    diff.diff.files.some((file) => file.path === leftIn) &&
    !diff.files.has(leftIn) &&
    !diff.errors.has(leftIn);

  const choices = useMemo(
    () => commitChoices(commits ?? [], !history),
    [commits, history],
  );
  const show = useCallback(
    (next: string | null, gone?: { subject?: string; parent?: string }) => {
      setPickerState(null);
      setGoneCommit(
        next && gone
          ? {
              sha: next,
              parent: gone.parent ?? null,
              author: "",
              date: "",
              subject: gone.subject ?? next.slice(0, 8),
              body: "",
            }
          : null,
      );
      setSha(next);
    },
    [],
  );
  const openPicker = (query = "") => {
    if (choices.length < 2) {
      say("This review has a single commit.");
      return;
    }
    const listed = searchCommits(choices, query);
    setPickerState({
      query,
      at: Math.max(
        0,
        listed.findIndex((choice) => choice.sha === sha),
      ),
    });
  };
  const picked = pickerState ? searchCommits(choices, pickerState.query) : [];

  const searchElsewhere = async (pattern: string): Promise<string | null> => {
    if (!active || !commits) return null;
    const views = commits
      .map((commit) => commit.sha as string | null)
      .filter((each) => each !== sha);
    if (sha !== null && !history) views.push(null);
    for (const view of views) {
      const request = diffs.current.begin(view ?? "", { shown: false });
      let viewDiff = request.cached?.diff;
      if (!viewDiff) {
        try {
          viewDiff = await call<ReviewDiff>("review.diff", {
            summary: true,
            ...(view ? { commit: view } : {}),
          });
        } catch {
          continue;
        }
        if (!request.done(new ViewLoad(viewDiff))) return null;
      }
      const at = findFile(
        viewDiff.files.map((file) => (file.commitMessage ? null : file.path)),
        pattern,
        -1,
      );
      if (at < 0) continue;
      const path = viewDiff.files[at]!.path;
      const position = commits.findIndex((c) => c.sha === view);
      show(view);
      say(
        view
          ? `${path}: in commit ${position + 1}/${commits.length}`
          : `${path}: in all changes`,
      );
      return path;
    }
    return null;
  };

  const shaNow = useRef(sha);
  shaNow.current = sha;
  const loadNearby = useCallback(
    (paths: readonly string[]) => {
      const view = diffRef.current;
      if (!view?.near(paths)) return;
      pumpView(view, shaNow.current, () => true);
    },
    [pumpView],
  );
  const loadFile = useCallback(
    (path: string) => {
      const view = diffRef.current;
      if (!view?.ask(path)) return;
      setDrawn(++view.version);
      pumpView(view, shaNow.current, () => true);
    },
    [pumpView],
  );

  // A read the lost connection failed: read again once it is back (one
  // try each time it comes back; another failure waits for Retry).
  const reloadViews = () => {
    diffs.current.clear();
    setChanged(false);
    setGeneration((value) => value + 1);
  };
  reloadRef.current = reloadViews;
  useReloadOnReconnect(active ? failure : null, connectionId, reloadViews);

  return {
    active,
    commits: active ? commits : null,
    history,
    sha: active ? sha : null,
    current: active ? current : null,
    ready: active && commits !== null && readFor === placeKey,
    name: active && commits?.length ? viewName(commits, current) : null,
    shown,
    shownSha: shown ? diffSha : undefined,
    loading,
    status,
    failed: active && failure !== null,
    gone: active && failure !== null ? goneCode : null,
    changed,
    picker: pickerState ? { ...pickerState, choices: picked } : null,
    show,
    step: (direction) => {
      if (!commits?.length) {
        say("This review has a single commit.");
        return;
      }
      const next = stepView(commits, sha, direction);
      if (next) show(next.sha);
    },
    openPicker,
    movePicker: (step) =>
      setPickerState((state) =>
        state
          ? {
              ...state,
              at: Math.max(0, Math.min(picked.length - 1, state.at + step)),
            }
          : state,
      ),
    setPickerQuery: (query) => setPickerState({ query, at: 0 }),
    pick: (choice) => {
      setPickerState(null);
      if (choice && choice.sha !== sha) show(choice.sha);
    },
    command: (name, argument) => {
      const words = argument.trim();
      if (name === "commit" && !words) {
        if (!history) show(null);
        return;
      }
      if (name === "commit" && /^\d+$/.test(words)) {
        const at = Number(words) - 1;
        if (commits?.[at]) show(commits[at]!.sha);
        return;
      }
      // A single match goes there; else the picker shows them.
      const matches = searchCommits(choices, words);
      if (words && matches.length === 1) {
        if (matches[0]!.sha !== sha) show(matches[0]!.sha);
      } else openPicker(words);
    },
    reload: reloadViews,
    searchElsewhere,
    headSha: diff?.diff.headSha ?? null,
    loadFile,
    loadNearby,
    placePending,
    readFile: async (path) => {
      // The view's head: a commit's own, else the review's head; with no
      // head read (Changes' own files, or a review of the working tree)
      // the checkout as it reads now, as Changes' own files are.
      const rev = diff?.diff.headSha ?? sha ?? "";
      const { text } = await call<{ text: string }>("review.file", {
        path,
        rev,
      });
      return text;
    },
  };
}

import type { ReviewHead, ReviewSummary } from "../../shared/review";
import type { Pane } from "./types";
import { paneDir, workspaceRepoDirs } from "./changesRepo";
import { insideRoot, sameRoot } from "./filesystemPaths";
import { workspaceRepos, scanRepos } from "./reviewRepos";

/*
 * The review toggle: it shows the
 * pinned review, else the one `openWorkspaceReview` picks (the repository
 * with work, its branch review against the base, or its uncommitted work),
 * in Changes' matching scope.
 * A workspace with several repositories (a series) shows
 * the one Changes showed last, else the review's, picked in Changes' scope
 * line. A range or compare opened by name, a step's review, a merge
 * request's review and a branch with nothing beyond its base (its history)
 * show as a review scope. A review of a repository
 * the workspace does not hold (its workspace gone, an agent's without one)
 * shows in this workspace's Changes all the same, marked "from elsewhere".
 * Only chats and rendered files keep their own homes.
 */

export type ChangesReviewChoice =
  | {
      kind: "changes";
      sessionId: string;
      /** Absent: as Changes last showed that repository. */
      scope?: "working" | "branch-main";
      /** A review shown as Changes' scope: its session. */
      review?: string;
      /** The repository, when another than the inspector's ("": its own). */
      root?: string;
      /** Of a repository this workspace does not hold. */
      elsewhere?: boolean;
    }
  /**
   * A review with a home of its own, never Changes: a chat's is
   * discussed in its chat, a rendered file's or site's in the Files
   * preview. `reason` says so.
   */
  | {
      kind: "home";
      sessionId: string;
      home: "chat" | "files" | "reviews";
      reason: string;
      /**
       * Its folder is no longer a repository (a worktree removed): not
       * shown, nor picked again by the toggle.
       */
      gone?: true;
    };

/** Where a picked review shows: Changes' scope, or its own home. */
export async function changesReviewChoice({
  snapshot,
  checkoutRoot,
  connectionId,
  panes,
  sessions,
  changed,
  lastRoot,
}: {
  snapshot: ReviewHead;
  /** The inspector's checkout, null when it is the workspace's own. */
  checkoutRoot: string | null;
  connectionId: string;
  /** The workspace's panes: their directories hold its repositories. */
  panes: readonly Pane[];
  /** Every review known: the workspace's others name repositories too. */
  sessions: Iterable<ReviewSummary>;
  /**
   * Whether a Changes scope holds anything (null: not known), in the
   * repository `root` (absent: the checkout's).
   */
  changed: (
    mode: "working" | "branch-main",
    root?: string,
  ) => Promise<boolean | null>;
  /** The repository Changes showed last here ("": the checkout's). */
  lastRoot?: string;
}): Promise<ChangesReviewChoice> {
  const { session } = snapshot;
  const { target } = session;
  if (target.kind === "chat")
    return {
      kind: "home",
      sessionId: session.id,
      home: "chat",
      reason: "A chat's review is discussed in its chat.",
    };
  if (target.kind === "rendered")
    return {
      kind: "home",
      sessionId: session.id,
      home: "files",
      reason: "A rendered file's review is discussed in the Files preview.",
    };
  if (target.kind === "effort")
    return {
      kind: "home",
      sessionId: session.id,
      home: "reviews",
      reason: "An effort's threads are discussed in its view in Reviews.",
    };
  if (target.kind === "work")
    return {
      kind: "home",
      sessionId: session.id,
      home: "reviews",
      reason: "A work item's thread is discussed on the Work board.",
    };
  // A workspace without a known checkout shows its focused pane's
  // repository in Changes.
  const focused = panes.find((pane) => pane.focused) ?? panes[0];
  const here = checkoutRoot
    ? sameRoot(session.root, checkoutRoot)
    : !!focused && insideRoot(paneDir(focused), session.root);
  const { dirs, agentDirs } = workspaceRepoDirs(panes);
  const scan = scanRepos(connectionId, [session.root, ...dirs], agentDirs);
  // Whether the branch has work, asked with the scan, not after it: the
  // review's own checkout's answer, which is the one wanted unless the scan
  // finds the review elsewhere or another repository shown last.
  // The scan reads every repository around, the branch's summary the
  // whole checkout (each seconds in a large one, cached after): the review
  // of this checkout waits for them only briefly. Without the scan it shows
  // in this checkout (not a repository Changes showed last); without the
  // summary its branch is taken to have work, as when it cannot be read.
  const deadline = here
    ? new Promise<null>((resolve) =>
        setTimeout(() => resolve(null), SCAN_WAIT_MS),
      )
    : null;
  const branchChanged =
    deadline &&
    target.kind === "range" &&
    !target.compare &&
    target.head === "HEAD"
      ? Promise.race([changed("branch-main", ""), deadline])
      : null;
  const scanned = deadline ? await Promise.race([scan, deadline]) : await scan;
  if (scanned === null) {
    const root = "";
    if (target.kind === "worktree")
      return { kind: "changes", sessionId: session.id, scope: "working", root };
    return ownScope(session.id, target, root, (mode) =>
      mode === "branch-main" && branchChanged
        ? branchChanged
        : changed(mode, root),
    );
  }
  // Its folder is scanned too: a review whose folder is no longer a
  // repository (a worktree removed since) is not drawn over Changes, which
  // could only say its folder is not a repository. Its threads stay in
  // Reviews. (An empty scan says nothing: none was possible.)
  if (
    target.kind !== "mr" &&
    scanned.length > 0 &&
    !scanned.some((repo) => sameRoot(repo.root, session.root))
  )
    return {
      kind: "home",
      sessionId: session.id,
      home: "reviews",
      reason: `${session.title}: its folder is gone (${session.root}). Its threads stay in Reviews.`,
      gone: true,
    };
  const repos = workspaceRepos(scanned, sessions, session);
  // Found in the workspace, not only listed for being this review's: the
  // review's root is scanned too, so a repository is the workspace's when
  // one of its panes' or agents' directories is in it (or holds it, a
  // subproject).
  const near = (dir: string, root: string) =>
    insideRoot(dir, root) || insideRoot(root, dir);
  const held = (root: string) =>
    scanned.some((repo) => sameRoot(repo.root, root)) &&
    [...dirs, ...agentDirs].some((dir) => near(dir, root));
  // A repository this workspace does not hold: shown here, marked.
  if (!here && !held(session.root))
    return target.kind === "worktree"
      ? {
          kind: "changes",
          sessionId: session.id,
          scope: "working",
          root: session.root,
          elsewhere: true,
        }
      : {
          kind: "changes",
          sessionId: session.id,
          review: session.id,
          root: session.root,
          elsewhere: true,
        };
  // Several repositories: the one shown last, as it was left. Not for a
  // review that is its own scope (a compare, a range of other ends, a
  // step's): left as it was, Changes would show the checkout's branch, not
  // the review asked for.
  if (
    !ownsScope(target) &&
    repos.length > 1 &&
    lastRoot !== undefined &&
    (lastRoot === "" || held(lastRoot))
  )
    return { kind: "changes", sessionId: session.id, root: lastRoot };
  // The checkout's own ("") when it is the review's: Changes comes back to
  // it from another repository shown last.
  const root = here ? "" : session.root;
  const at = { root };
  if (target.kind === "worktree")
    return { kind: "changes", sessionId: session.id, scope: "working", ...at };
  // A merge request's review: the review itself, its forge with it.
  if (target.kind === "mr")
    return {
      kind: "changes",
      sessionId: session.id,
      review: session.id,
      ...at,
    };
  return ownScope(session.id, target, root, (mode) =>
    mode === "branch-main" && branchChanged && root === ""
      ? branchChanged
      : changed(mode, root),
  );
}

/**
 * How long a review of the checkout waits for the repositories' scan and
 * its branch's summary.
 */
export const SCAN_WAIT_MS = 300;

/**
 * A review shown as the review itself, never as one of Changes' own
 * scopes: a merge request's, a step's, a range of other ends than the
 * checkout's head, two versions compared (a tree against a tree, with no
 * commit between them).
 */
function ownsScope(target: ReviewHead["session"]["target"]): boolean {
  if (target.kind === "worktree") return false;
  if (target.kind === "range")
    return !!target.compare || target.head !== "HEAD";
  return true;
}

/** A range's review in its own checkout's Changes: the scope that shows it. */
async function ownScope(
  sessionId: string,
  target: ReviewHead["session"]["target"],
  root: string,
  changed: (mode: "working" | "branch-main") => Promise<boolean | null>,
): Promise<ChangesReviewChoice> {
  // A step's review, a range of other ends, two versions compared: the
  // review itself as the scope, with its commits.
  const review = {
    kind: "changes" as const,
    sessionId,
    review: sessionId,
    root,
  };
  if (ownsScope(target)) return review;
  // Nothing beyond the base (the default branch itself, say): the
  // uncommitted work, else the review with the branch's history.
  if ((await changed("branch-main")) !== false)
    return { kind: "changes", sessionId, scope: "branch-main", root };
  if ((await changed("working")) !== false)
    return { kind: "changes", sessionId, scope: "working", root };
  return review;
}

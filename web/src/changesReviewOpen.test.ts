import { describe, expect, jest, spyOn, test } from "bun:test";
import { type ReviewSnapshot, summarizeReview } from "../../shared/review";
import { bridge } from "./api";
import { changesReviewChoice, SCAN_WAIT_MS } from "./changesReviewOpen";
import { clearRepoScans } from "./reviewRepos";

/** A review of the checkout /repo, of `target`. */
const review = (id: string, target: Record<string, unknown>) =>
  ({
    session: {
      id,
      connectionId: "desktop",
      workspaceId: "w1",
      root: "/repo",
      title: id,
      target,
      gitlab: false,
      summary: "",
      agent: {},
      createdAt: "2026-11-10",
      updatedAt: "2026-11-10",
    },
    threads: [],
  }) as unknown as ReviewSnapshot;

const choose = (snapshot: ReviewSnapshot) =>
  changesReviewChoice({
    snapshot,
    checkoutRoot: "/repo",
    connectionId: "no-such-connection",
    panes: [],
    sessions: [summarizeReview(snapshot)],
    changed: async () => true,
  });

describe("where a review shows", () => {
  test("a rendered file's or site's review is not shown in Changes: it is discussed in the Files preview", async () => {
    for (const target of [
      { kind: "rendered", path: "README.md" },
      { kind: "rendered", url: "https://example.org/" },
    ])
      expect(await choose(review("doc", target))).toEqual({
        kind: "home",
        sessionId: "doc",
        home: "files",
        reason: "A rendered file's review is discussed in the Files preview.",
      });
    // The checkout's own reviews do show there.
    const own = await choose(review("r1", { kind: "worktree" }));
    expect(own.kind).toBe("changes");
    expect(own.sessionId).toBe("r1");
  });
});

test("a branch review of the checkout shows without waiting for the slow scan of the repositories around nor its branch's slow summary, asked with the scan", async () => {
  clearRepoScans();
  const scan = spyOn(bridge, "callConnection").mockImplementation(
    () => new Promise(() => {}),
  );
  jest.useFakeTimers();
  try {
    const asked: string[] = [];
    const choice = changesReviewChoice({
      snapshot: review("b1", {
        kind: "range",
        base: "origin/main",
        head: "HEAD",
      }),
      checkoutRoot: "/repo",
      connectionId: "desktop",
      panes: [],
      sessions: [],
      changed: (mode, root) => {
        asked.push(`${mode}:${root ?? ""}`);
        return new Promise(() => {});
      },
    });
    // Asked with the scan, before any wait.
    expect(asked).toEqual(["branch-main:"]);
    jest.advanceTimersByTime(SCAN_WAIT_MS);
    expect(await choice).toEqual({
      kind: "changes",
      sessionId: "b1",
      scope: "branch-main",
      root: "",
    });
    expect(asked).toEqual(["branch-main:"]);
    expect(scan).toHaveBeenCalledTimes(1);
  } finally {
    jest.useRealTimers();
    scan.mockRestore();
    clearRepoScans();
  }
});

test("in a workspace of several repositories, a compare or a range of other ends shows itself, not the repository as Changes left it", async () => {
  clearRepoScans();
  const scan = spyOn(bridge, "callConnection").mockImplementation((() =>
    Promise.resolve({
      repos: [{ root: "/repo" }, { root: "/other" }],
    })) as unknown as typeof bridge.callConnection);
  try {
    const pick = (snapshot: ReviewSnapshot) =>
      changesReviewChoice({
        snapshot,
        checkoutRoot: "/repo",
        connectionId: "desktop",
        panes: [],
        sessions: [],
        changed: async () => true,
        lastRoot: "",
      });
    for (const target of [
      { kind: "range", base: "c205e64", head: "5b4d878", compare: true },
      { kind: "range", base: "before", head: "after" },
    ])
      expect(await pick(review("v1", target))).toEqual({
        kind: "changes",
        sessionId: "v1",
        review: "v1",
        root: "",
      });
    // The checkout's own branch review keeps the repository last shown.
    expect(
      await pick(
        review("b1", { kind: "range", base: "origin/main", head: "HEAD" }),
      ),
    ).toEqual({ kind: "changes", sessionId: "b1", root: "" });
  } finally {
    scan.mockRestore();
    clearRepoScans();
  }
});

test("a review whose folder is gone (a worktree removed) is not drawn over Changes: it says so, its threads kept in Reviews", async () => {
  clearRepoScans();
  const scan = spyOn(bridge, "callConnection").mockImplementation((() =>
    Promise.resolve({
      repos: [{ root: "/repo" }],
    })) as unknown as typeof bridge.callConnection);
  try {
    const gone = review("g1", {
      kind: "range",
      base: "before",
      head: "after",
    });
    gone.session.root = "/repo.worktrees/removed";
    gone.session.title = "Exact diff";
    expect(
      await changesReviewChoice({
        snapshot: gone,
        checkoutRoot: "/repo",
        connectionId: "desktop",
        panes: [],
        sessions: [],
        changed: async () => true,
      }),
    ).toEqual({
      kind: "home",
      sessionId: "g1",
      home: "reviews",
      reason:
        "Exact diff: its folder is gone (/repo.worktrees/removed). Its threads stay in Reviews.",
      gone: true,
    });
    // The checkout's own review, scanned, shows as before.
    expect(
      (
        await changesReviewChoice({
          snapshot: review("w1", { kind: "worktree" }),
          checkoutRoot: "/repo",
          connectionId: "desktop",
          panes: [],
          sessions: [],
          changed: async () => true,
        })
      ).kind,
    ).toBe("changes");
  } finally {
    scan.mockRestore();
    clearRepoScans();
  }
});

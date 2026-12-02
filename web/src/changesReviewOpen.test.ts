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

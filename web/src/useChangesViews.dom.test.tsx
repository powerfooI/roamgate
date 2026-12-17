import { inIsolatedChild } from "./testIsolated";
import { expect, jest, test } from "bun:test";

/**
 * How the review's views in Changes are read: the view remembered asked
 * with the commits, and the commits read once while the place settles (the
 * Automatic base, known after Changes' own summary).
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the review's views read in an isolated DOM runtime",
    "ROAMGATE_CHANGES_VIEWS_TEST",
    30_000,
  )
) {
  const { mock } = await import("bun:test");
  const calls: { method: string; params: Record<string, unknown> }[] = [];
  const pending: (() => void)[] = [];
  let reviewState = "s";
  const commits = [
    { sha: "a".repeat(40), subject: "One" },
    { sha: "b".repeat(40), subject: "Two" },
  ];
  mock.module("./review", () => ({
    reviewCall: (
      _connection: string,
      method: string,
      params: Record<string, unknown>,
    ) => {
      calls.push({ method, params });
      const answer =
        method === "review.commits"
          ? { commits }
          : method === "review.diff"
            ? {
                files: [],
                baseSha: "a".repeat(40),
                headSha: "b".repeat(40),
                truncated: false,
                summary: true,
                ...(params.first ? { view: commits[0]!.sha } : {}),
              }
            : { state: reviewState };
      // Answered when the test says so: what is asked before any answer.
      return new Promise((resolve) => pending.push(() => resolve(answer)));
    },
  }));
  const { installReviewDom } = await import(
    "./components/reviewSurface.testkit"
  );
  await installReviewDom();
  const React = await import("react");
  const { act } = React;
  const { createRoot } = await import("react-dom/client");
  const { useChangesViews } = await import("./useChangesViews");
  const { writeReviewPlace } = await import("./reviewPlace");

  const where = { root: "/repo", workspaceId: "w1" };
  let seen: ReturnType<typeof useChangesViews> | null = null;
  function Probe({ placeKey }: { placeKey: string }) {
    seen = useChangesViews({
      connectionId: "desktop",
      source: { sessionId: "s1" },
      enabled: true,
      native: true,
      placeKey,
      where,
    });
    return null;
  }
  const answerAll = async () => {
    while (pending.length)
      await act(async () => {
        pending.shift()!();
        await Promise.resolve();
      });
  };

  test("the commit remembered is read with the commits, and the commits once while the place settles", async () => {
    // The place under the scope's Automatic base, known later.
    writeReviewPlace("changes:desktop:/repo:origin/main", {
      commit: commits[1]!.sha,
      subject: "Two",
      index: 1,
      count: 2,
    });
    const container = document.createElement("div");
    const root = createRoot(container);
    await act(async () =>
      root.render(<Probe placeKey="changes:desktop:/repo:" />),
    );
    // Settled before any answer: the base is known.
    await act(async () =>
      root.render(<Probe placeKey="changes:desktop:/repo:origin/main" />),
    );
    const asked = () =>
      calls
        .filter((call) => call.method !== "review.state")
        .map((call) =>
          call.method === "review.diff"
            ? `diff ${call.params.first ? "first" : String(call.params.commit ?? "all").slice(0, 1)}`
            : `commits ${String(call.params.follow ?? "").slice(0, 1)}`,
        );
    // Nothing remembered under the first place: the oldest view, with the
    // commits; the remembered commit asked as soon as the place is known,
    // before any answer.
    expect(asked()).toEqual(["diff first", "commits ", "diff b"]);
    await answerAll();
    await answerAll();
    // Its commits followed the same list: not asked again; the remembered
    // commit shown from the read made early.
    expect(asked().filter((each) => each.startsWith("commits"))).toEqual([
      "commits ",
    ]);
    expect(seen!.sha).toBe(commits[1]!.sha);
    expect(asked().filter((each) => each === "diff b")).toEqual(["diff b"]);
    await act(async () => root.unmount());
  });

  test("all the changes of the Branch scope reveal lines from the checkout as it reads now", async () => {
    writeReviewPlace("changes:desktop:/repo:all", { commit: null });
    const container = document.createElement("div");
    const root = createRoot(container);
    await act(async () =>
      root.render(<Probe placeKey="changes:desktop:/repo:all" />),
    );
    await answerAll();
    await answerAll();
    expect(seen!.sha).toBeNull();
    // Changes' own files: no head read, and no pseudo-revision the
    // server refuses ("invalid revision"), but the working tree's file.
    calls.length = 0;
    const read = seen!.readFile("sub/dir/file.c");
    await answerAll();
    await read;
    const asked = calls.filter((call) => call.method === "review.file");
    expect(asked.map((call) => call.params.rev)).toEqual([""]);
    expect(asked[0]!.params.path).toBe("sub/dir/file.c");
    await act(async () => root.unmount());
  });
  test("a merge request pushed since its head was last read is read again at once", async () => {
    jest.useFakeTimers();
    try {
      reviewState = `mr:${"a".repeat(40)}:${"a".repeat(40)}:${"b".repeat(40)}`;
      writeReviewPlace("changes:desktop:/repo:mr", { commit: null });
      const container = document.createElement("div");
      const root = createRoot(container);
      await act(async () =>
        root.render(<Probe placeKey="changes:desktop:/repo:mr" />),
      );
      await answerAll();
      await answerAll();
      const commitReads = () =>
        calls.filter((call) => call.method === "review.commits").length;
      const before = commitReads();
      // The record read behind the open finds a new head.
      reviewState = `mr:${"a".repeat(40)}:${"a".repeat(40)}:${"c".repeat(40)}`;
      await act(async () => {
        jest.advanceTimersByTime(3000);
      });
      await answerAll();
      await answerAll();
      // Read again, not offered: no "changed" bar to click.
      expect(commitReads()).toBe(before + 1);
      expect(seen!.changed).toBe(false);
      await act(async () => root.unmount());
    } finally {
      jest.useRealTimers();
      reviewState = "s";
    }
  });

  test("a checkout changed since read offers a reload", async () => {
    jest.useFakeTimers();
    try {
      reviewState = "one";
      writeReviewPlace("changes:desktop:/repo:local", { commit: null });
      const container = document.createElement("div");
      const root = createRoot(container);
      await act(async () =>
        root.render(<Probe placeKey="changes:desktop:/repo:local" />),
      );
      await answerAll();
      await answerAll();
      reviewState = "two";
      await act(async () => {
        jest.advanceTimersByTime(3000);
      });
      await answerAll();
      expect(seen!.changed).toBe(true);
      await act(async () => root.unmount());
    } finally {
      jest.useRealTimers();
      reviewState = "s";
    }
  });
}

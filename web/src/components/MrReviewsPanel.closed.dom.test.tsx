import { expect, mock, test } from "bun:test";
import { inIsolatedChild } from "../testIsolated";

/**
 * Merged and closed requests leave the active lanes (Pinned, To review,
 * Mine's lanes, Suggested, the Local reviews of a merge request) for the
 * folded Merged / closed section, newest first; one whose move is the
 * user's stays and counts. za and a click unfold it, j / k walk it, a
 * search for state:merged unfolds it; the board draws it as its last
 * column, a phone as the list's last part.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the reviews' Merged / closed section, in an isolated DOM runtime",
    "ROAMGATE_MR_REVIEWS_CLOSED_TEST",
    30_000,
  )
) {
  const { installTestDom } = await import("../testDom");
  installTestDom({ url: "http://localhost/" });
  (
    window.HTMLElement.prototype as unknown as { scrollIntoView: () => void }
  ).scrollIntoView = () => {};
  let panelWidth = 420;
  const rect = window.HTMLElement.prototype.getBoundingClientRect;
  (
    window.HTMLElement.prototype as unknown as {
      getBoundingClientRect: () => DOMRect;
    }
  ).getBoundingClientRect = function (this: HTMLElement) {
    if (this.classList.contains("mr-reviews-panel"))
      return { width: panelWidth, height: 800, top: 0, left: 0 } as DOMRect;
    return rect.call(this);
  };
  const React = await import("react");
  const { act } = React;
  const { createRoot } = await import("react-dom/client");
  const { bridge } = await import("../api");
  const { store, __storeTesting } = await import("../store");
  const { updateLayoutPreferences } = await import("../layoutPreferences");
  const reviewModule = await import("../review");
  type Snapshot = import("../../../shared/review").ReviewSnapshot;
  mock.module("../review", () => ({
    ...reviewModule,
    reviewCall: (_connectionId: string, method: string) =>
      Promise.resolve(method === "review.activity" ? { activity: [] } : {}),
  }));

  const key = (n: number) => `gitlab:gitlab.example.org/group/app#${n}`;
  const url = (n: number) =>
    `https://gitlab.example.org/group/app/-/merge_requests/${n}`;
  const daysAgo = (days: number) =>
    new Date(Date.now() - days * 86_400_000).toISOString();
  const entry = (
    number: number,
    section: string,
    extra: Record<string, unknown> = {},
  ) => ({
    provider: "gitlab",
    host: "gitlab.example.org",
    project: "group/app",
    number,
    key: key(number),
    url: url(number),
    title: `Change ${number}`,
    author: section === "authored" ? "me" : "bob",
    draft: false,
    state: "open",
    updatedAt: daysAgo(number),
    headSha: "aaaaaaa1",
    sourceBranch: `topic-${number}`,
    targetBranch: "main",
    pipeline: null,
    notes: 0,
    reasons:
      section === "authored"
        ? ["authored"]
        : section === "suggested"
          ? []
          : ["review_requested"],
    section,
    unread: { newCommits: false, newNotes: 0, changed: false },
    isNew: false,
    ...(section === "authored"
      ? { lane: "waiting", next: { text: "Waiting", from: "rule" } }
      : {}),
    ...extra,
  });
  const merged = { state: "merged" };
  const entries = [
    // Pinned: one open, one merged 22 days ago, one closed lately.
    entry(1, "pinned"),
    entry(22, "pinned", merged),
    entry(3, "pinned", { state: "closed" }),
    // To review: open, and merged with a comment since (not the user's move).
    entry(4, "mine"),
    entry(5, "mine", {
      ...merged,
      unread: { newCommits: false, newNotes: 1, changed: true },
    }),
    // Mine: open, merged (done), and merged with the user's move set by hand.
    entry(6, "authored"),
    entry(7, "authored", { ...merged, lane: "done" }),
    entry(8, "authored", {
      ...merged,
      lane: "your_move",
      override: { whose: "me", at: daysAgo(1), by: "user", marker: "m" },
      next: { text: "Answer the comment", from: "override" },
    }),
    // Suggested: open and merged.
    entry(9, "suggested"),
    entry(10, "suggested", merged),
  ];
  (bridge as unknown as { call: (method: string) => unknown }).call = async (
    method: string,
  ) =>
    method === "bridge.mr_reviews.inbox"
      ? {
          entries,
          hosts: [
            { host: "gitlab.example.org", provider: "gitlab", state: "ok" },
          ],
          curation: { state: "idle" },
          refreshedAt: new Date().toISOString(),
          refreshing: false,
          hidden: [],
        }
      : method === "bridge.mr_reviews.links"
        ? { links: {} }
        : { ok: true };

  // Local reviews: a range, and the review of the merged pinned request.
  const review = (id: string, target: unknown): Snapshot =>
    ({
      session: {
        id,
        connectionId: "desk",
        workspaceId: "w1",
        root: "/repo/a",
        target,
        title: `Review ${id.slice(0, 1)}`,
        summary: "",
        updatedAt: daysAgo(0),
        agent: {},
        gitlab: false,
      },
      threads: [],
    }) as unknown as Snapshot;
  reviewModule.rememberReviewSnapshot(
    review("aaaaaaaaaaaaaaa1", { kind: "range", base: "main", head: "HEAD" }),
  );
  reviewModule.rememberReviewSnapshot(
    review("mmmmmmmmmmmmmmm2", { kind: "mr", url: `${url(22)}/` }),
  );
  __storeTesting.replaceState({
    ...store.get(),
    activeConnectionId: "desk",
    connections: [{ id: "desk", label: "Desktop", state: "ready" }],
    workspaces: [{ workspace_id: "w1", label: "roamgate", focused: true }],
    panes: [],
  } as unknown as ReturnType<typeof store.get>);

  const { MrReviewsPanel } = await import("./MrReviewsPanel");
  const host = document.createElement("div");
  document.body.append(host);
  let root = createRoot(host);
  const settle = (ms = 20) =>
    act(async () => {
      await new Promise((resolve) => setTimeout(resolve, ms));
    });
  const render = async () => {
    await act(async () => {
      root.render(<MrReviewsPanel mode="mr" onClose={() => {}} />);
    });
    await settle(40);
  };
  const remount = async () => {
    await act(async () => root.unmount());
    root = createRoot(host);
    await render();
  };
  const panel = () => host.querySelector<HTMLElement>(".mr-reviews-panel")!;
  const press = async (name: string) => {
    await act(async () => {
      panel().dispatchEvent(
        new KeyboardEvent("keydown", { key: name, bubbles: true }),
      );
    });
    await settle(5);
  };
  const keys = async (text: string) => {
    for (const each of text) await press(each);
  };
  const numbers = (node: Element | null | undefined) =>
    [...(node?.querySelectorAll("[data-mr-key]") ?? [])].map((row) => {
      const at = row.getAttribute("data-mr-key")!;
      return at.startsWith("local:")
        ? at.slice(0, 7)
        : Number(at.split("#")[1]);
    });
  const section = (name: string) =>
    host.querySelector(`section[aria-label='${name}']`);
  const closed = () => host.querySelector(".mr-reviews-closed");
  const closedTitle = () =>
    closed()?.querySelector<HTMLButtonElement>(".mr-reviews-lane-title");
  const selected = () =>
    host
      .querySelector(".mr-reviews-row.is-selected")
      ?.getAttribute("data-mr-key");
  const chip = (name: string) =>
    [...host.querySelectorAll(".mr-reviews-filter button")]
      .find((button) => button.textContent?.startsWith(name))
      ?.querySelector("span")?.textContent;

  test("merged and closed requests fold away from every lane, newest first", async () => {
    await render();
    // Each active lane keeps its open requests only.
    expect(numbers(section("Pinned"))).toEqual([1]);
    expect(numbers(section("To review"))).toEqual([4]);
    expect(numbers(section("Suggested"))).toEqual([9]);
    // Mine: the merged one waiting on the user stays, in its lane.
    expect(numbers(section("Mine"))).toEqual([8, 6]);
    expect(
      [...(section("Mine")?.querySelectorAll(".mr-reviews-lane-title") ?? [])]
        .map((node) => node.textContent)
        .join(" | "),
    ).not.toContain("Merged");
    // The local review of the merged request leaves Local reviews.
    expect(numbers(section("Local reviews"))).toEqual(["local:a"]);
    // Merged / closed: the list's last part, folded, its count.
    expect(closedTitle()?.textContent).toBe("Merged / closed6");
    expect(closedTitle()?.getAttribute("aria-expanded")).toBe("false");
    expect(closedTitle()?.title).toBe("Expand Merged / closed (za)");
    expect(numbers(closed())).toEqual([]);
    // The counts: what waits, the merged one on the user's move included.
    expect(chip("To review")).toBe("3");
    expect(chip("Mine")).toBe("2");

    // Unfolded by a click: newest first, with each one's state.
    await act(async () => closedTitle()!.click());
    // The local review of !22 goes with it.
    expect(numbers(closed())).toEqual([3, 5, 7, 10, 22, "local:m"]);
    expect(localStorage.getItem("roamgate:mrReviewsClosedOpen")).toBe("1");
    const row22 = closed()!.querySelector(`[data-mr-key='${key(22)}']`)!;
    expect(row22.textContent).toContain("merged");
    expect(row22.textContent).toContain("22 d ago");
    expect(
      closed()!.querySelector(`[data-mr-key='${key(3)}']`)!.textContent,
    ).toContain("closed");
    await act(async () => closedTitle()!.click());
    expect(numbers(closed())).toEqual([]);
    expect(localStorage.getItem("roamgate:mrReviewsClosedOpen")).toBeNull();
  });

  test("the keys walk it unfolded only; za unfolds and folds it", async () => {
    await remount();
    // Folded: G is the last active row.
    await press("G");
    expect(selected()).toBe(key(9));
    // za on a row with nothing of its own to fold: Merged / closed opens,
    // its newest selected.
    await keys("za");
    expect(closedTitle()?.getAttribute("aria-expanded")).toBe("true");
    expect(selected()).toBe(key(3));
    await press("j");
    expect(selected()).toBe(key(5));
    await press("G");
    expect(selected()).toBe("local:mmmmmmmmmmmmmmm2");
    // za in it folds it: the selection goes to the last row above.
    await keys("za");
    expect(closedTitle()?.getAttribute("aria-expanded")).toBe("false");
    expect(selected()).toBe(key(9));
    await press("j");
    expect(selected()).toBe(key(9));
  });

  test("a search for state:merged unfolds it; the board's last column; a phone", async () => {
    await remount();
    const search = host.querySelector<HTMLInputElement>(".mr-reviews-search")!;
    await act(async () => {
      const setter = Object.getOwnPropertyDescriptor(
        window.HTMLInputElement.prototype,
        "value",
      )!.set!;
      setter.call(search, "state:merged");
      search.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await settle(20);
    expect(closedTitle()?.getAttribute("aria-expanded")).toBe("true");
    expect(numbers(closed())).toEqual([5, 7, 10, 22, "local:m"]);
    // The merged one on the user's move: in Mine, where it waits.
    expect(numbers(section("Mine"))).toEqual([8]);
    await act(async () => {
      const setter = Object.getOwnPropertyDescriptor(
        window.HTMLInputElement.prototype,
        "value",
      )!.set!;
      setter.call(search, "");
      search.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await settle(20);
    await act(async () => closedTitle()!.click());
    expect(closedTitle()?.getAttribute("aria-expanded")).toBe("false");

    // The board: Merged / closed its last column, folded narrow.
    panelWidth = 2000;
    await remount();
    const board = host.querySelector(".mr-reviews-board")!;
    expect(board).not.toBeNull();
    const last = board.lastElementChild!;
    expect(last.classList.contains("mr-reviews-closed")).toBe(true);
    expect(last.className).toContain("is-folded");
    // The keys reach it once unfolded.
    await act(async () => closedTitle()!.click());
    await press("G");
    expect(selected()).toBe("local:mmmmmmmmmmmmmmm2");

    // A phone: the list, Merged / closed at its end.
    panelWidth = 420;
    updateLayoutPreferences({ mode: "mobile" });
    await remount();
    expect(host.querySelector(".mr-reviews-board")).toBeNull();
    expect(closed()?.parentElement?.className).toBe("mr-reviews-sections");
    expect(closed()?.parentElement?.lastElementChild).toBe(closed());
    expect(numbers(section("Pinned"))).toEqual([1]);
  });
}

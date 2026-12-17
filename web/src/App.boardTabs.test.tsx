import { expect, spyOn, test } from "bun:test";
import { inIsolatedChild } from "./testIsolated";

/**
 * The board is two of the workspace inspector's tabs, at the app level:
 * Alt+W opens the focused workspace's inspector on Work, Alt+M on Reviews,
 * either again on its own tab closes it; a notification's item link opens
 * Work on that item; the board stepping aside hides the inspector.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the board's inspector tabs, at the app level, in an isolated DOM runtime",
    "ROAMGATE_APP_BOARD_TABS_TEST",
    30_000,
  )
) {
  const { installAppReviewDom, mountAppWithReviews } = await import(
    "./App.review.testkit"
  );
  await installAppReviewDom("http://localhost/");
  const React = await import("react");
  const { bridge } = await import("./api");
  spyOn(bridge, "call").mockImplementation(async (method: string) =>
    method === "bridge.work.board" ? { projects: [], items: [] } : {},
  );
  spyOn(bridge, "onWork").mockImplementation(() => () => {});
  spyOn(bridge, "onStatus").mockImplementation(() => () => {});
  const { followWorkBoard, openWork } = await import("./workOpen");
  const { pendingBoardOpen } = await import("./mrReviewsOpen");

  test("collapsing Views keeps the inspector open and the workspace list available", async () => {
    const app = await mountAppWithReviews({ reviews: [] });
    try {
      const toggle = app.container.querySelector<HTMLButtonElement>(
        ".workspace-views-toggle",
      )!;
      const list = document.getElementById(
        toggle.getAttribute("aria-controls")!,
      )!;
      expect(toggle.getAttribute("aria-expanded")).toBe("true");
      await app.click(
        list.querySelector<HTMLButtonElement>("button[title^='Files']")!,
      );
      await app.click(toggle);
      expect(list.hidden).toBe(true);
      expect(toggle.getAttribute("aria-expanded")).toBe("false");
      expect(toggle.textContent).toContain("Files");
      expect(app.inspector()).toMatchObject({ open: true, view: "files" });
      expect(app.container.querySelector(".sidebar-hidden")).toBeNull();
      await app.click(toggle);
      expect(list.hidden).toBe(false);
      expect(list.querySelector("[aria-current]")?.textContent).toContain(
        "Files",
      );
    } finally {
      await app.unmount();
    }
  });

  test("workspace navigation switches the dock and returns to the current session without reselecting the original tab", async () => {
    const app = await mountAppWithReviews({ reviews: [] });
    const { store } = await import("./store");
    const focusTab = spyOn(store, "focusTab").mockResolvedValue(undefined);
    try {
      const view = (label: string) =>
        [
          ...app.container.querySelectorAll<HTMLButtonElement>(
            ".workspace-view-list button",
          ),
        ].find(
          (button) => button.querySelector("span")?.textContent === label,
        )!;
      const session = app.container.querySelector<HTMLButtonElement>(
        ".workspace-view-list button",
      )!;
      expect(session.getAttribute("aria-current")).toBe("page");
      for (const label of [
        "Files",
        "Changes",
        "Commits",
        "Work",
        "Reviews",
        "Activity",
      ]) {
        await app.click(view(label));
        expect(app.inspector()).toMatchObject({
          open: true,
          view: label.toLowerCase(),
          scope: { workspaceId: "w1" },
        });
        expect(view(label).getAttribute("aria-current")).toBe("page");
        expect(session.hasAttribute("aria-current")).toBe(false);
      }
      await app.click(session);
      expect(app.inspector()?.open).toBe(false);
      expect(session.getAttribute("aria-current")).toBe("page");
      expect(focusTab).not.toHaveBeenCalled();
      await app.click(view("Files"));
      await app.click(view("Files"));
      expect(app.inspector()?.open).toBe(false);
    } finally {
      focusTab.mockRestore();
      await app.unmount();
    }
  });

  test("Activity opens in the inspector from a shortcut or an Hours search", async () => {
    const app = await mountAppWithReviews({ reviews: [] });
    const { openActivityTimeline } = await import("./activityTimelineOpen");
    try {
      const toggle = () => app.key({ key: "a", code: "KeyA", altKey: true });
      await toggle();
      expect(app.inspector()).toMatchObject({ open: true, view: "activity" });
      await React.act(async () => openActivityTimeline("hours"));
      expect(app.inspector()).toMatchObject({
        open: true,
        view: "activity",
        activityRequest: { view: "hours" },
      });
      await toggle();
      expect(app.inspector()?.open).toBe(false);
    } finally {
      await app.unmount();
    }
  });

  test("Alt+W and Alt+M open the inspector on Work and Reviews, switch between them and close it; an item link opens Work on it", async () => {
    const app = await mountAppWithReviews({ reviews: [] });
    try {
      await app.settle(50);
      const alt = (key: string) =>
        app.key({ key, code: `Key${key.toUpperCase()}`, altKey: true });
      await alt("w");
      await app.settle(50);
      expect(app.inspector()).toMatchObject({ open: true, view: "work" });
      expect(app.inspector()?.scope.workspaceId).toBe("w1");
      // The other tab's shortcut switches; its own closes.
      await alt("m");
      await app.settle(50);
      expect(app.inspector()).toMatchObject({ open: true, view: "reviews" });
      await alt("m");
      await app.settle(50);
      expect(app.inspector()?.open).toBe(false);
      // A notification's link: Work, the item kept for the board to take.
      await React.act(async () => openWork("1234567890abcdef"));
      await app.settle(50);
      expect(app.inspector()).toMatchObject({ open: true, view: "work" });
      expect(pendingBoardOpen()?.item).toBe("1234567890abcdef");
      // A tab the inspector shows is remembered for the workspace: Alt+W
      // again closes it, the inspector's toggle brings Work back.
      await alt("w");
      await app.settle(50);
      expect(app.inspector()?.open).toBe(false);
      await alt("w");
      await app.settle(50);
      // The board stepping aside (a session opened over the window).
      await React.act(async () => app.inspectorProps().onStepAside?.());
      await app.settle(50);
      expect(app.inspector()?.open).toBe(false);
    } finally {
      await app.unmount();
    }
  });

  test("a project picked on the Work board keeps its Work tab, on that project, in its coordinator's workspace, which a plain switch would put away", async () => {
    const app = await mountAppWithReviews({ reviews: [] });
    try {
      await app.settle(50);
      const showWork = async () => {
        if (app.inspector()?.open && app.inspector()?.view === "work") return;
        await app.key({ key: "w", code: "KeyW", altKey: true });
        await app.settle(50);
      };
      await showWork();
      expect(app.inspector()).toMatchObject({ open: true, view: "work" });
      // A plain switch to a workspace that never showed it: put away.
      await app.focusWorkspace("w2");
      await app.settle(50);
      expect(app.inspector()?.open).toBe(false);
      await app.focusWorkspace("w1");
      await app.settle(50);
      await showWork();
      expect(app.inspector()?.scope.workspaceId).toBe("w1");
      // The board asks to follow to w2 (gim's coordinator's) and shows it.
      await React.act(async () =>
        followWorkBoard({
          connectionId: "local",
          workspaceId: "w2",
          project: "gim",
        }),
      );
      await app.focusWorkspace("w2");
      await app.settle(50);
      expect(app.inspector()).toMatchObject({ open: true, view: "work" });
      expect(app.inspector()?.scope.workspaceId).toBe("w2");
      expect(pendingBoardOpen()?.project).toBe("gim");
    } finally {
      await app.unmount();
    }
  });
}

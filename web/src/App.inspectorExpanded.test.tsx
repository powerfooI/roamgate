import { expect, spyOn, test } from "bun:test";
import { inIsolatedChild } from "./testIsolated";

/**
 * Open the inspector expanded (Preferences, Layout): every opening of the
 * inspector, by any way, is expanded; Restore docks it for that opening
 * only. Off, an opening keeps the inspector's remembered size.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the inspector opening expanded, at the app level, in an isolated DOM runtime",
    "ROAMGATE_APP_INSPECTOR_EXPANDED_TEST",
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
  const { openWork } = await import("./workOpen");
  const { updateLayoutPreferences } = await import("./layoutPreferences");

  test("on, each opening is expanded, Restore docks it until it closes; off, an opening keeps its remembered size", async () => {
    const app = await mountAppWithReviews({ reviews: [] });
    try {
      await app.settle(50);
      const alt = async (key: string) => {
        await app.key({ key, code: `Key${key.toUpperCase()}`, altKey: true });
        await app.settle(50);
      };
      // Off: docked, as today.
      await alt("w");
      expect(app.inspector()).toMatchObject({ open: true, expanded: false });
      await alt("w");
      expect(app.inspector()?.open).toBe(false);

      updateLayoutPreferences({ inspectorOpensExpanded: true });
      await alt("w");
      expect(app.inspector()).toMatchObject({
        open: true,
        view: "work",
        expanded: true,
      });
      // Restored for this opening: another tab keeps it docked.
      await app.run(() => app.inspectorExpand(false));
      await alt("m");
      expect(app.inspector()).toMatchObject({
        open: true,
        view: "reviews",
        expanded: false,
      });
      await alt("m");
      expect(app.inspector()?.open).toBe(false);
      // The next opening, here by a notification's link, is expanded again.
      await React.act(async () => openWork("1234567890abcdef"));
      await app.settle(50);
      expect(app.inspector()).toMatchObject({
        open: true,
        view: "work",
        expanded: true,
      });
      await alt("w");
      expect(app.inspector()?.open).toBe(false);

      // Off again: the last size it was left at, docked here.
      await alt("w");
      await app.run(() => app.inspectorExpand(false));
      await alt("w");
      updateLayoutPreferences({ inspectorOpensExpanded: false });
      await alt("w");
      expect(app.inspector()).toMatchObject({ open: true, expanded: false });
    } finally {
      updateLayoutPreferences({ inspectorOpensExpanded: false });
      await app.unmount();
    }
  });
}

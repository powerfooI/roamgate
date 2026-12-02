import { inIsolatedChild } from "../testIsolated";
import { expect, test } from "bun:test";
import * as React from "react";

if (
  inIsolatedChild(
    import.meta.path,
    "the profile menu's account usage in an isolated browser runtime",
    "ROAMGATE_PROFILE_MENU_DOM_TEST",
    30_000,
  )
) {
  const { Window } = await import("happy-dom");
  const browser = new Window({ url: "http://localhost/" });
  for (const [key, value] of Object.entries({
    window: browser,
    document: browser.document,
    navigator: browser.navigator,
    HTMLElement: browser.HTMLElement,
    Element: browser.Element,
    Node: browser.Node,
    Event: browser.Event,
    MouseEvent: browser.MouseEvent,
    localStorage: browser.localStorage,
    sessionStorage: browser.sessionStorage,
    IS_REACT_ACT_ENVIRONMENT: true,
  }))
    Object.defineProperty(globalThis, key, {
      value,
      configurable: true,
      writable: true,
    });
  const { profileMenu } = await import("./ProfileChip");
  const { ActionsMenu } = await import("./ActionsMenu");
  const { profileMenuFixture } = await import("../usageViewFixture");
  const { createRoot } = await import("react-dom/client");

  test("each account's row says its 5h and weekly use, the header the session's, and the Usage view is one click away", async () => {
    const now = new Date("2026-11-27T12:00:00Z");
    const calls: string[] = [];
    const { data, board } = profileMenuFixture(now.getTime());
    const { header, groups } = profileMenu({
      data,
      current: "work",
      usage: "",
      limitResets: null,
      switching: false,
      board,
      close: () => calls.push("close"),
      actions: {
        retry: () => calls.push("retry"),
        run: (name) => calls.push(`run ${name}`),
        pin: () => calls.push("pin"),
        move: (name) => calls.push(`move ${name}`),
        openUsage: () => calls.push("usage"),
      },
      now,
    });
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    await React.act(async () =>
      root.render(
        <ActionsMenu
          x={0}
          y={0}
          header={header}
          groups={groups}
          onClose={() => {}}
        />,
      ),
    );
    try {
      const meters = (scope: Element) =>
        [...scope.querySelectorAll('[role="meter"]')].map((meter) => ({
          label: meter.getAttribute("aria-label"),
          now: meter.getAttribute("aria-valuenow"),
          level: meter.closest(".usage-meter")!.getAttribute("data-level"),
        }));
      // The session's own account, under the header: its 5h and 7d bars.
      const head = container.querySelector(".context-menu-header")!;
      expect(meters(head)).toEqual([
        { label: "work 5h", now: "34", level: "ok" },
        { label: "work 7d", now: "61", level: "ok" },
      ]);
      expect(head.querySelector(".usage-meter-reset")!.textContent).toMatch(
        /^resets /,
      );
      const row = (label: string) =>
        [...container.querySelectorAll('[role="menuitem"]')].find(
          (item) =>
            item.querySelector(".context-menu-item-label")?.textContent ===
            label,
        )!;
      const perso = row("Move to perso");
      expect(
        perso.querySelector(".context-menu-item-detail")!.textContent,
      ).toBe("signed in");
      expect(meters(perso)).toEqual([
        { label: "perso 5h", now: "96", level: "high" },
        { label: "perso 7d", now: "40", level: "ok" },
      ]);
      expect(
        [...perso.querySelectorAll(".usage-meter-value")].map(
          (value) => value.textContent,
        ),
      ).toEqual(["96%", "40%"]);
      // Every window in the row's tooltip.
      expect(perso.getAttribute("title")).toContain("5h: 96%");
      expect(meters(row("Run with: codex"))[1]).toEqual({
        label: "codex 7d",
        now: "88",
        level: "warn",
      });
      // A profile without an account has no bars.
      expect(meters(row("Run with: Claude"))).toEqual([]);
      await React.act(async () =>
        (row("Open the Usage view") as HTMLElement).click(),
      );
      expect(calls).toContain("usage");
    } finally {
      await React.act(async () => root.unmount());
      container.remove();
    }
  });
}

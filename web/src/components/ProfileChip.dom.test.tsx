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
      const head = container.querySelector(".context-menu-header")!;
      const top = head.querySelector(".context-menu-item-meter")!;
      expect(top.textContent).toMatch(/^work: 5h 34% · 7d 61% · resets /);
      expect(top.getAttribute("data-level")).toBe("ok");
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
      const meter = perso.querySelector(".context-menu-item-meter")!;
      expect(meter.textContent).toMatch(/^5h 96% · 7d 40% · resets /);
      expect(meter.getAttribute("data-level")).toBe("high");
      expect(perso.getAttribute("title")).toContain("5h: 96%");
      const codex = row("Run with: codex");
      expect(
        codex
          .querySelector(".context-menu-item-meter")!
          .getAttribute("data-level"),
      ).toBe("warn");
      // A profile without an account has no usage line.
      expect(
        row("Run with: Claude").querySelector(".context-menu-item-meter"),
      ).toBeNull();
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

import { inIsolatedChild } from "../testIsolated";
import { expect, test } from "bun:test";
import * as React from "react";

if (
  inIsolatedChild(
    import.meta.path,
    "layout settings in an isolated browser runtime",
    "ROAMGATE_LAYOUT_SETTINGS_DOM_TEST",
    20_000,
  )
) {
  test("Open the inspector expanded: off by default, kept in the layout preferences, not on the phone", async () => {
    const { Window } = await import("happy-dom");
    const browser = new Window({
      url: "http://localhost/",
      width: 1400,
      height: 900,
    });
    for (const [key, value] of Object.entries({
      window: browser,
      document: browser.document,
      navigator: browser.navigator,
      localStorage: browser.localStorage,
      HTMLElement: browser.HTMLElement,
      Element: browser.Element,
      Node: browser.Node,
      Event: browser.Event,
      MouseEvent: browser.MouseEvent,
      IS_REACT_ACT_ENVIRONMENT: true,
    }))
      Object.defineProperty(globalThis, key, {
        value,
        configurable: true,
        writable: true,
      });
    const { LayoutSettings } = await import("./LayoutSettings");
    const { LAYOUT_PREFERENCES_STORAGE_KEY, updateLayoutPreferences } =
      await import("../layoutPreferences");
    const { roamgateLocalStorage } = await import("../browserStorage");
    const { createRoot } = await import("react-dom/client");
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const option = () =>
      [...container.querySelectorAll("label")]
        .find((label) =>
          label.textContent?.includes("Open the inspector expanded"),
        )
        ?.querySelector<HTMLInputElement>("input[type=checkbox]");
    try {
      await React.act(async () => root.render(<LayoutSettings />));
      expect(option()?.checked).toBe(false);
      await React.act(async () => option()?.click());
      expect(option()?.checked).toBe(true);
      expect(
        JSON.parse(
          roamgateLocalStorage.getItem(LAYOUT_PREFERENCES_STORAGE_KEY) ?? "{}",
        ).inspectorOpensExpanded,
      ).toBe(true);
      // The phone shows the inspector full screen already.
      await React.act(async () => updateLayoutPreferences({ mode: "mobile" }));
      expect(option()).toBeUndefined();
    } finally {
      await React.act(async () => root.unmount());
      await browser.happyDOM.close();
    }
  });
}

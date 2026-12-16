import { inIsolatedChild } from "../testIsolated";
import { expect, test } from "bun:test";
import * as React from "react";

if (
  inIsolatedChild(
    import.meta.path,
    "node redirect settings in an isolated browser runtime",
    "ROAMGATE_NODE_REDIRECT_SETTINGS_DOM_TEST",
    20_000,
  )
) {
  test("shows the server's choice and turns the redirect off", async () => {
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
      IS_REACT_ACT_ENVIRONMENT: true,
    }))
      Object.defineProperty(globalThis, key, {
        value,
        configurable: true,
        writable: true,
      });
    const saved: boolean[] = [];
    const { NodeRedirectSettings } = await import("./NodeRedirectSettings");
    const { createRoot } = await import("react-dom/client");
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const toggle = () =>
      container.querySelector<HTMLButtonElement>("#node-redirect-toggle")!;
    try {
      await React.act(async () =>
        root.render(
          <NodeRedirectSettings
            client={{
              load: async () => true,
              save: async (on) => {
                saved.push(on);
              },
            }}
          />,
        ),
      );
      await React.act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 0));
      });
      expect(toggle().getAttribute("aria-checked")).toBe("true");
      expect(container.textContent).toContain(
        "A browser on a node's machine goes to that node's page",
      );
      await React.act(async () => toggle().click());
      expect(saved).toEqual([false]);
      expect(toggle().getAttribute("aria-checked")).toBe("false");
      expect(container.textContent).toContain("Disabled");
    } finally {
      await React.act(async () => root.unmount());
      await browser.happyDOM.close();
    }
  });
}

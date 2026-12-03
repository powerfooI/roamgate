import { afterAll, beforeAll, expect, test } from "bun:test";
import { installTestDom } from "./testDom";
import { homeFrame, memoryStorage } from "./nodePreferencesFrame.testkit";

const HOME = "https://roamgate.example.ts.net";
const NODE = "https://mac-roamgate.example.ts.net";

let restore: () => Promise<void> | void = () => {};
beforeAll(() => {
  restore = installTestDom({ url: `${NODE}/` }).restore;
});
afterAll(async () => restore());

test("a node page sees the home page's browser state after its copy", async () => {
  const { applyHomeExport, lastHomeCopy } = await import("./homeCopy");
  const { roamgateLocalStorage } = await import("./browserStorage");
  roamgateLocalStorage.setItem("paneViewDefault", "250");
  const home = memoryStorage({
    "roamgate:paneViews": '{"p":"chat"}',
    "roamgate:tabPins.v1": '{"w":["a"]}',
    "roamgate:paneViewDefault": "320",
  });
  let exported: unknown = null;
  const frame = homeFrame(home, [NODE], (message) => {
    exported = message;
  });
  frame.deliver({ roamgate: "node-preferences", type: "export" }, NODE);
  await new Promise((resolve) => setTimeout(resolve, 0));
  await applyHomeExport(exported as never, false);
  expect(roamgateLocalStorage.getItem("paneViews")).toBe('{"p":"chat"}');
  expect(roamgateLocalStorage.getItem("tabPins.v1")).toBe('{"w":["a"]}');
  expect(roamgateLocalStorage.getItem("paneViewDefault")).toBe("250");
  expect(lastHomeCopy()?.kept).toEqual(["paneViewDefault"]);
  await applyHomeExport(exported as never, true);
  expect(roamgateLocalStorage.getItem("paneViewDefault")).toBe("320");
});

test("settings offer the copy again on a node page, and reload after it", async () => {
  const React = await import("react");
  const { createRoot } = await import("react-dom/client");
  const { act } = await import("react");
  const { HomeCopySettings } = await import("./components/HomeCopySettings");
  const container = document.createElement("div");
  document.body.appendChild(container);
  const root = createRoot(container);
  const asked: Array<[string, boolean]> = [];
  let reloaded = 0;
  await act(async () =>
    root.render(
      React.createElement(HomeCopySettings, {
        home: HOME,
        copy: async (home: string, replace: boolean) => {
          asked.push([home, replace]);
          return {
            at: 0,
            copied: [],
            merged: [],
            kept: [],
            replaced: ["paneViewDefault"],
            skipped: [],
            databases: {},
          };
        },
        reload: () => reloaded++,
      }),
    ),
  );
  const button = container.querySelector("button")!;
  expect(button.textContent).toBe("Copy again from the desktop page");
  await act(async () => {
    button.click();
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
  expect(asked).toEqual([[HOME, true]]);
  expect(reloaded).toBe(1);
  expect(container.querySelector("details")?.textContent).toContain(
    "Replaced: paneViewDefault",
  );
  await act(async () =>
    root.render(React.createElement(HomeCopySettings, { home: null })),
  );
  expect(container.querySelector("button")).toBeNull();
  await act(async () => root.unmount());
});

import { inIsolatedChild } from "../testIsolated";
import { expect, jest, mock, test } from "bun:test";

if (
  inIsolatedChild(
    import.meta.path,
    "a rendered page that shows nothing says so, in an isolated browser runtime",
    "ROAMGATE_RENDERED_FRAME_DOM_TEST",
    30_000,
  )
) {
  test("a silent frame and a page's first error show a notice", async () => {
    const { Window } = await import("happy-dom");
    const browser = new Window({
      url: "http://localhost/",
      settings: { disableIframePageLoading: true },
    });
    for (const [key, value] of Object.entries({
      window: browser,
      document: browser.document,
      navigator: browser.navigator,
      HTMLElement: browser.HTMLElement,
      HTMLIFrameElement: browser.HTMLIFrameElement,
      Element: browser.Element,
      Node: browser.Node,
      MutationObserver: browser.MutationObserver,
      Event: browser.Event,
      MessageEvent: browser.MessageEvent,
      getComputedStyle: browser.getComputedStyle.bind(browser),
      IS_REACT_ACT_ENVIRONMENT: true,
    }))
      Object.defineProperty(globalThis, key, {
        value,
        configurable: true,
        writable: true,
      });
    mock.module("../review", () => ({
      reviewCall: async () => ({
        src: "/rendered/0123456789abcdef0123456789abcdef/",
        mode: "site",
        site: "/pages/",
      }),
    }));
    const React = await import("react");
    const { act } = React;
    const { createRoot } = await import("react-dom/client");
    const { RenderedFrame, RENDERED_SILENT_MS } = await import(
      "./RenderedFrame"
    );
    jest.useFakeTimers();
    try {
      const host = document.createElement("div");
      document.body.append(host);
      const root = createRoot(host);
      const render = async (file: string) =>
        act(async () => {
          root.render(
            <RenderedFrame
              connectionId="local"
              file={file}
              name="page.html"
              pointMode={false}
              onMessage={() => {}}
            />,
          );
        });
      const notice = () =>
        host.querySelector(".rendered-frame-problem")?.textContent ?? null;
      const frame = () => host.querySelector("iframe")!;
      const load = async () =>
        act(async () => {
          frame().dispatchEvent(new Event("load"));
        });
      const say = async (data: unknown) =>
        act(async () => {
          // The frame does not load here: its window is null, as the
          // message's source.
          window.dispatchEvent(new MessageEvent("message", { data }));
        });

      // A frame whose page never speaks (a 404 from another server, a
      // refused frame): it says so once its time is up.
      await render("/pages/a.html");
      expect(frame().getAttribute("src")).toBe(
        "/rendered/0123456789abcdef0123456789abcdef/",
      );
      await load();
      expect(notice()).toBeNull();
      await act(async () => {
        jest.advanceTimersByTime(RENDERED_SILENT_MS + 1);
      });
      expect(notice()).toContain("did not load");

      // A page that speaks, then fails: its first error, and a count.
      await render("/pages/b.html");
      await say({
        roamgate: "rendered",
        type: "ready",
        url: "b.html",
        title: "",
      });
      await load();
      await say({
        roamgate: "rendered",
        type: "error",
        kind: "load",
        message: "Could not load script https://cdn.example/three.js",
      });
      await say({
        roamgate: "rendered",
        type: "error",
        kind: "script",
        message: "TypeError: x",
      });
      await act(async () => {
        jest.advanceTimersByTime(RENDERED_SILENT_MS + 1);
      });
      expect(notice()).toBe(
        "Could not load script https://cdn.example/three.js (and 1 more)",
      );
      await act(async () => root.unmount());
    } finally {
      jest.useRealTimers();
    }
  });

  test("a static page's blocked scripts are no error", async () => {
    const { renderedProblem } = await import("./RenderedFrame");
    const refused = {
      type: "error" as const,
      kind: "csp",
      message: "script-src-elem refused inline",
      directive: "script-src-elem",
    };
    expect(renderedProblem(refused, "static")).toBeNull();
    expect(renderedProblem(refused, "site")).toBe(
      "script-src-elem refused inline",
    );
    expect(
      renderedProblem(
        {
          ...refused,
          message: "img-src refused https://x/a.png",
          directive: "img-src",
        },
        "static",
      ),
    ).toBe("img-src refused https://x/a.png");
    expect(renderedProblem({ type: "blank" }, "static")).toBe(
      "This page shows nothing.",
    );
  });
}

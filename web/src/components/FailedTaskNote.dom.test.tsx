import { inIsolatedChild } from "../testIsolated";
import { expect, test } from "bun:test";
import * as React from "react";

if (
  inIsolatedChild(
    import.meta.path,
    "failed task note in an isolated browser runtime",
    "ROAMGATE_FAILED_TASK_NOTE_DOM_TEST",
    20_000,
  )
) {
  test("a subagent whose spawn failed shows its error, type and prompt, not an empty conversation", async () => {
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
    const { FailedTaskNote, showsFailure } = await import("./FailedTaskNote");
    const { createRoot } = await import("react-dom/client");
    const failed = {
      id: "t1",
      kind: "agent" as const,
      title: "Babysit the CI",
      detail: "ci-babysitter",
      status: "failed" as const,
      summary:
        "Agent type 'ci-babysitter' not found. Available agents: general-purpose, Explore",
      prompt: "Watch the pipeline of the merge request and retry flaky jobs.",
    };
    expect(showsFailure(failed)).toBe(true);
    // Nothing to tell: the empty conversation stays.
    expect(
      showsFailure({ ...failed, summary: undefined, prompt: undefined }),
    ).toBe(false);
    expect(showsFailure({ ...failed, status: "completed" })).toBe(false);
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    try {
      await React.act(async () =>
        root.render(<FailedTaskNote task={failed} />),
      );
      const text = container.textContent ?? "";
      expect(text).toContain("It never started.");
      expect(text).toContain("Agent type 'ci-babysitter' not found");
      expect(text).toContain("ci-babysitter");
      expect(text).toContain("Babysit the CI");
      const prompt = container.querySelector("details");
      expect(prompt?.open).toBe(false);
      expect(prompt?.textContent).toContain(
        "Watch the pipeline of the merge request",
      );
      expect(container.querySelector("[role=alert]")).not.toBeNull();
    } finally {
      await React.act(async () => root.unmount());
      await browser.happyDOM.close();
    }
  });
}

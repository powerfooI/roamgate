import { afterAll, expect, test } from "bun:test";
import { inIsolatedChild } from "../testIsolated";

if (
  inIsolatedChild(
    import.meta.path,
    "Native Chat renders and copies Markdown in an isolated DOM",
    "ROAMGATE_LOCAL_MESSAGE_DOM_TEST",
    30_000,
  )
) {
  const { installTestDom } = await import("../testDom");
  const dom = installTestDom();
  afterAll(() => dom.restore());
  const { act, StrictMode } = await import("react");
  const { createRoot } = await import("react-dom/client");
  const { LocalMessage } = await import("./LocalMessage");
  let clipboard = "";
  Object.defineProperty(navigator, "clipboard", {
    value: {
      writeText: async (value: string) => {
        clipboard = value;
      },
    },
  });
  document.execCommand = () => false;

  for (const user of [true, false]) {
    test(`${user ? "prompt" : "reply"} keeps source and copy targets through updates`, async () => {
      const container = document.createElement("section");
      document.body.appendChild(container);
      const root = createRoot(container);
      const draw = async (text: string) => {
        await act(async () => {
          root.render(
            <StrictMode>
              <LocalMessage
                user={user}
                agent="codex"
                label="Codex"
                text={text}
              />
            </StrictMode>,
          );
        });
      };
      const click = async (title: string) => {
        await act(async () => {
          container
            .querySelector<HTMLButtonElement>(`button[title="${title}"]`)!
            .click();
        });
      };
      try {
        const start = [
          "## Title",
          "",
          "**Bold**\nnext line",
          "",
          "| Key | Value |",
          "| --- | --- |",
          "| k | 1 |",
          "",
          "[unsafe](javascript:alert%281%29)",
          "",
          "```text",
          "  x < y",
        ].join("\n");
        await draw(start);
        expect(container.querySelector("h2")?.textContent).toBe("Title");
        expect(container.querySelector("strong + br")).not.toBeNull();
        expect(container.querySelector("tbody td")?.textContent).toBe("k");
        expect(container.querySelector("a[href]")).toBeNull();
        await click("Wrap lines");
        const end = start + " && z\n  line 2\n```\n\nDone";
        await draw(end);
        expect(container.querySelectorAll(".local-code-head")).toHaveLength(1);
        expect(
          container.querySelector('.local-code-head [aria-pressed="true"]'),
        ).not.toBeNull();
        await click("Copy code");
        expect(clipboard).toBe("  x < y && z\n  line 2");
        await click("Show raw Markdown");
        expect(container.querySelector(".local-raw")?.textContent).toBe(end);
        await draw(end + "!");
        expect(container.querySelector(".local-raw")?.textContent).toBe(
          end + "!",
        );
        await click("Show rendered Markdown");
        await click("Copy Markdown");
        expect(clipboard).toBe(end + "!");
        await draw("No fences left.");
        expect(container.querySelector(".local-code-head")).toBeNull();
      } finally {
        await act(async () => root.unmount());
        container.remove();
      }
    });
  }
}

import { expect, test } from "bun:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { build } from "vite";

test("speech controls follow Copy visibility except that Stop stays visible", async () => {
  const result = await build({
    configFile: fileURLToPath(new URL("../../vite.config.ts", import.meta.url)),
    root: fileURLToPath(new URL("../..", import.meta.url)),
    logLevel: "silent",
    build: {
      write: false,
      emptyOutDir: false,
      manifest: false,
      rolldownOptions: {
        input: fileURLToPath(
          new URL("./AgentHistoryChat.css", import.meta.url),
        ),
      },
    },
  });
  if (Array.isArray(result) || !("output" in result)) {
    throw new Error("Expected a single stylesheet build");
  }
  const css = result.output.find((file) => file.fileName.endsWith(".css"));
  if (!css || css.type !== "asset") throw new Error("Missing built stylesheet");
  for (const mobile of [false, true]) {
    const browser =
      new JSDOM(`<html data-layout="${mobile ? "mobile" : "desktop"}"><body>
      <article class="agent-history-chat-message">
        <div class="agent-history-chat-meta">
          <button class="agent-history-copy" id="copy">Copy</button>
          <button class="agent-history-copy agent-history-speak" id="speak">Speak</button>
          <button class="agent-history-copy agent-history-speak is-speaking" id="stop">Stop</button>
        </div>
      </article>
    </body></html>`);
    try {
      const { document, getComputedStyle } = browser.window;
      const style = document.createElement("style");
      style.textContent = String(css.source);
      document.head.append(style);
      const opacity = (id: string) =>
        getComputedStyle(document.getElementById(id)!).opacity;
      expect(opacity("copy")).toBe(mobile ? "1" : "0");
      expect(opacity("speak")).toBe(mobile ? "1" : "0");
      expect(opacity("stop")).toBe("1");
    } finally {
      browser.window.close();
    }
  }
});

test("standalone injected notices wrap instead of ellipsizing", async () => {
  const result = await build({
    configFile: fileURLToPath(new URL("../../vite.config.ts", import.meta.url)),
    root: fileURLToPath(new URL("../..", import.meta.url)),
    logLevel: "silent",
    build: {
      write: false,
      emptyOutDir: false,
      manifest: false,
      rolldownOptions: {
        input: fileURLToPath(
          new URL("./AgentHistoryChat.css", import.meta.url),
        ),
      },
    },
  });
  if (Array.isArray(result) || !("output" in result)) {
    throw new Error("Expected a single stylesheet build");
  }
  const css = result.output.find((file) => file.fileName.endsWith(".css"));
  if (!css || css.type !== "asset") throw new Error("Missing built stylesheet");
  const browser = new JSDOM(`<html data-layout="mobile"><body>
    <div class="agent-history-chat-injected">
      <div class="agent-history-chat-compacted"><span id="expandable">Summary</span></div>
    </div>
    <div class="agent-history-chat-injected is-full">
      <div class="agent-history-chat-compacted"><span id="standalone">Reviewer notice</span></div>
    </div>
  </body></html>`);
  try {
    const { document, getComputedStyle } = browser.window;
    const style = document.createElement("style");
    style.textContent = String(css.source);
    document.head.append(style);
    const expandable = getComputedStyle(document.getElementById("expandable")!);
    const standalone = getComputedStyle(document.getElementById("standalone")!);
    expect(expandable.whiteSpace).toBe("nowrap");
    expect(expandable.textOverflow).toBe("ellipsis");
    expect(standalone.whiteSpace).toBe("normal");
    expect(standalone.overflow).toBe("visible");
    expect(standalone.maxWidth).toBe("none");
  } finally {
    browser.window.close();
  }
});

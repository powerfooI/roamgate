import { expect, test } from "bun:test";

/**
 * Preferences > Keyboard shortcuts' Leader key: Space by default, chosen
 * among the usual leaders, saved at once and shown where it is used.
 */
if (process.env.ROAMGATE_LEADER_SETTING_DOM_TEST !== "1") {
  test("the leader key setting in an isolated DOM runtime", async () => {
    const child = Bun.spawn([process.execPath, "test", import.meta.path], {
      env: { ...process.env, ROAMGATE_LEADER_SETTING_DOM_TEST: "1" },
      stdout: "pipe",
      stderr: "pipe",
    });
    const [stdout, stderr, code] = await Promise.all([
      new Response(child.stdout).text(),
      new Response(child.stderr).text(),
      child.exited,
    ]);
    if (code !== 0) throw new Error(`${stdout}\n${stderr}`);
    expect(code).toBe(0);
  }, 20_000);
} else {
  const { Window } = await import("happy-dom");
  const browser = new Window({ url: "http://localhost/" });
  for (const [key, value] of Object.entries({
    window: browser,
    document: browser.document,
    navigator: browser.navigator,
    HTMLElement: browser.HTMLElement,
    HTMLInputElement: browser.HTMLInputElement,
    Element: browser.Element,
    Node: browser.Node,
    Event: browser.Event,
    KeyboardEvent: browser.KeyboardEvent,
    MouseEvent: browser.MouseEvent,
    PointerEvent: browser.PointerEvent ?? browser.MouseEvent,
    ResizeObserver: browser.ResizeObserver,
    MutationObserver: browser.MutationObserver,
    DOMRect: browser.DOMRect,
    getComputedStyle: browser.getComputedStyle.bind(browser),
    localStorage: browser.localStorage,
    requestAnimationFrame: (callback: () => void) => setTimeout(callback, 0),
    cancelAnimationFrame: (id: number) => clearTimeout(id),
    IS_REACT_ACT_ENVIRONMENT: true,
  })) {
    Object.defineProperty(globalThis, key, {
      value,
      configurable: true,
      writable: true,
    });
  }
  browser.HTMLElement.prototype.scrollIntoView = () => {};
  const { act, createElement: h } = await import("react");
  const { createRoot } = await import("react-dom/client");
  const { LeaderKeySetting } = await import("./KeyboardShortcutSettings");
  const { readLeader, writeLeader } = await import("../leaderKey");

  test("shows Space by default, follows a change and says what it starts", async () => {
    localStorage.clear();
    const host = document.createElement("div");
    document.body.append(host);
    const root = createRoot(host);
    await act(async () => root.render(h(LeaderKeySetting)));
    const trigger = () =>
      host.querySelector<HTMLButtonElement>('button[aria-label="Leader key"]')!;
    expect(host.textContent).toContain("Leader key");
    expect(trigger().textContent).toContain("Space");
    expect(host.textContent).toContain("Space e finds a file");
    expect(host.textContent).toContain("Space b switches among the open files");
    await act(async () => writeLeader(","));
    expect(readLeader()).toBe(",");
    expect(trigger().textContent).toContain(",");
    expect(host.textContent).toContain(", e finds a file");
    await act(async () => writeLeader("Space"));
    expect(readLeader()).toBe(" ");
    expect(trigger().textContent).toContain("Space");
    await act(async () => root.unmount());
    host.remove();
  });
}

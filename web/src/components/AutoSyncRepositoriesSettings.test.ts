import { expect, jest, mock, test } from "bun:test";
import { Window } from "happy-dom";

if (process.env.ROAMGATE_AUTO_SYNC_SETTINGS_TEST !== "1") {
  test("automatic update settings in an isolated runtime", async () => {
    const child = Bun.spawn([process.execPath, "test", import.meta.path], {
      env: { ...process.env, ROAMGATE_AUTO_SYNC_SETTINGS_TEST: "1" },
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
  }, 15_000);
} else {
  test("a slow initial request can finish and polling stops on unmount", async () => {
    const browser = new Window({ url: "http://localhost" });
    Object.assign(globalThis, {
      window: browser,
      document: browser.document,
      IS_REACT_ACT_ENVIRONMENT: true,
    });
    const first = Promise.withResolvers<unknown>();
    const call = mock(() => first.promise);
    const client = { call, isCurrent: () => true };
    mock.module("../useConnectionClient", () => ({
      useConnectionClient: () => client,
    }));
    const { act, createElement } = await import("react");
    const { createRoot } = await import("react-dom/client");
    const { AutoSyncRepositoriesSettings } = await import(
      "./AutoSyncRepositoriesSettings"
    );
    const root = createRoot(document.body);
    jest.useFakeTimers();
    try {
      await act(async () =>
        root.render(createElement(AutoSyncRepositoriesSettings)),
      );
      await act(async () => jest.advanceTimersByTime(12_000));
      expect(call).toHaveBeenCalledTimes(1);
      await act(async () => first.resolve({ configs: [], path: "" }));
      expect(document.body.textContent).toContain("No saved repositories");
      await act(async () => jest.advanceTimersByTime(5_000));
      expect(call).toHaveBeenCalledTimes(2);
      await act(async () => root.render(null));
      await act(async () => jest.advanceTimersByTime(5_000));
      expect(call).toHaveBeenCalledTimes(2);
    } finally {
      jest.useRealTimers();
      await act(async () => root.unmount());
      await browser.happyDOM.close();
    }
  });
}

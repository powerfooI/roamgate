import { expect, mock, test } from "bun:test";
import { foldersOf, trustedFromLabel } from "./TrustedFoldersSettings";

test("a reply's folders, sorted, with where each was trusted", () => {
  expect(
    foldersOf({
      folders: [
        { path: "/w/b", from: "codex", added_at: 2 },
        { path: "/w/a", from: "claude", added_at: 1 },
        { path: 3 },
      ],
      pending_removal: [],
    }).map((folder) => folder.path),
  ).toEqual(["/w/a", "/w/b"]);
  expect(() => foldersOf({})).toThrow("Invalid trusted folders");
  expect(trustedFromLabel("agy")).toBe("Trusted in AGY");
  expect(trustedFromLabel("other")).toBe("Trusted in other");
});

if (process.env.ROAMGATE_TRUSTED_FOLDERS_DOM_TEST !== "1") {
  test("trusted folders settings in an isolated runtime", async () => {
    const child = Bun.spawn([process.execPath, "test", import.meta.path], {
      env: { ...process.env, ROAMGATE_TRUSTED_FOLDERS_DOM_TEST: "1" },
      stdout: "pipe",
      stderr: "pipe",
    });
    const [out, error, code] = await Promise.all([
      new Response(child.stdout).text(),
      new Response(child.stderr).text(),
      child.exited,
    ]);
    if (code) throw new Error(`${out}\n${error}`);
    expect(code).toBe(0);
  }, 15000);
} else {
  test("lists the folders, removes one and turns sharing off", async () => {
    const { Window } = await import("happy-dom");
    const browser = new Window({ url: "http://localhost" });
    for (const key of [
      "window",
      "document",
      "navigator",
      "HTMLElement",
      "Element",
      "Node",
      "Event",
      "MouseEvent",
    ] as const)
      Object.defineProperty(globalThis, key, {
        value: key === "window" ? browser : browser[key],
        writable: true,
        configurable: true,
      });
    Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
    const requests: Array<{
      method: string;
      params: unknown;
      resolve: (value: any) => void;
    }> = [];
    const client = {
      isCurrent: () => true,
      call: (method: string, params: unknown) =>
        new Promise((resolve) => requests.push({ method, params, resolve })),
    };
    mock.module("../useConnectionClient", () => ({
      useConnectionClient: () => client,
      useConnectionReady: () => true,
    }));
    const { act, createElement: h } = await import("react");
    const { createRoot } = await import("react-dom/client");
    const { TrustedFoldersSettings } = await import("./TrustedFoldersSettings");
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const respond = (index: number, value: unknown) =>
      act(async () => requests[index].resolve(value));
    const toggle = () =>
      container.querySelector<HTMLButtonElement>('[role="switch"]')!;
    const paths = () =>
      [...container.querySelectorAll(".trusted-folder-path")].map(
        (each) => each.textContent,
      );
    const listed = (folders: Array<[string, string]>) => ({
      folders: folders.map(([path, from]) => ({ path, from, added_at: 1 })),
      pending_removal: [],
    });
    try {
      await act(async () => root.render(h(TrustedFoldersSettings)));
      expect(requests[0].method).toBe("settings.conversation.get");
      await respond(0, { share_trust: true });
      expect(requests[1].method).toBe("settings.trusted_folders.get");
      await respond(
        1,
        listed([
          ["/w/b", "codex"],
          ["/w/a", "claude"],
        ]),
      );
      expect(paths()).toEqual(["/w/a", "/w/b"]);
      expect(toggle().getAttribute("aria-checked")).toBe("true");
      const remove = container.querySelector<HTMLButtonElement>(
        '[aria-label="Remove /w/b"]',
      )!;
      await act(async () => remove.click());
      expect(requests[2]).toMatchObject({
        method: "settings.trusted_folders.remove",
        params: { path: "/w/b" },
      });
      await respond(2, listed([["/w/a", "claude"]]));
      expect(paths()).toEqual(["/w/a"]);
      await act(async () => toggle().click());
      expect(requests[3]).toMatchObject({
        method: "settings.conversation.update",
        params: { share_trust: false },
      });
      await respond(3, { share_trust: false });
      expect(toggle().getAttribute("aria-checked")).toBe("false");
      expect(requests).toHaveLength(4);
      // A machine that could not be reached says why, with the list kept.
      await act(async () => toggle().click());
      await respond(4, { share_trust: true });
      await respond(5, {
        ...listed([["/w/a", "claude"]]),
        error: "the probe exited 255",
      });
      expect(container.querySelector('[role="alert"]')?.textContent).toBe(
        "the probe exited 255",
      );
    } finally {
      await act(async () => root.unmount());
      await browser.happyDOM.close();
    }
  });
}

import { describe, expect, test } from "bun:test";
import { type WorkFilePlace, workFileOpen } from "./work";

const mac = "/Users/me/devel/misc/blog";
const place = (over: Partial<WorkFilePlace> = {}): WorkFilePlace => ({
  activeConnectionId: "local",
  workspaces: [
    { workspace_id: "w1", focused: true, cwd: "/Users/me/devel/other" },
    { workspace_id: "w19", cwd: "/Users/me/devel" },
  ],
  connections: [
    { id: "local", label: "Mac", state: "ready" },
    { id: "desktop", label: "Desktop", state: "ready" },
  ],
  workspacesOf: () => null,
  ...over,
});

describe("workFileOpen", () => {
  test("on the shown connection: the workspace holding it, rendered unless a line", () => {
    expect(
      workFileOpen(
        { connectionId: "local", root: mac, path: "content/post/index.md" },
        undefined,
        place(),
      ),
    ).toEqual({
      connectionId: "local",
      switching: false,
      workspaceId: "w19",
      file: `${mac}/content/post/index.md`,
      link: { root: mac, path: "content/post/index.md" },
    });
  });

  test("an absolute path keeps its own path, the line kept", () => {
    const plan = workFileOpen(
      { connectionId: "local", root: mac, path: `${mac}/a.md` },
      7,
      place(),
    );
    expect(plan).toMatchObject({
      file: `${mac}/a.md`,
      workspaceId: "w19",
      link: { root: mac, path: `${mac}/a.md`, line: 7 },
    });
  });

  test("on another connection that is up: switched to, its listed workspace chosen", () => {
    const plan = workFileOpen(
      { connectionId: "local", root: mac, path: "a.md" },
      undefined,
      place({
        activeConnectionId: "desktop",
        workspaces: [{ workspace_id: "w35", focused: true, cwd: "/var/x" }],
        workspacesOf: (id) =>
          id === "local" ? [{ workspace_id: "w19", cwd: mac }] : null,
      }),
    );
    expect(plan).toMatchObject({
      connectionId: "local",
      switching: true,
      workspaceId: "w19",
    });
  });

  test("on another connection never listed: switched to, the workspace chosen later", () => {
    expect(
      workFileOpen(
        { connectionId: "local", root: mac, path: "a.md" },
        undefined,
        place({ activeConnectionId: "desktop" }),
      ),
    ).toMatchObject({ switching: true, workspaceId: null });
  });

  test("on a connection that is down: said so, nothing opened", () => {
    expect(
      workFileOpen(
        { connectionId: "local", root: mac, path: "a.md" },
        undefined,
        place({
          activeConnectionId: "desktop",
          connections: [
            { id: "local", label: "Mac", state: "reconnecting" },
            { id: "desktop", label: "Desktop", state: "ready" },
          ],
        }),
      ),
    ).toBe("The file is on Mac, which is not reachable right now");
  });

  test("on a connection the page does not know, or no connection at all", () => {
    expect(
      workFileOpen(
        { connectionId: "nas", root: "/srv", path: "a.md" },
        undefined,
        place(),
      ),
    ).toBe("The file is on nas, which this page is not connected to");
    expect(
      workFileOpen(
        { connectionId: null, root: "/srv", path: "a.md" },
        undefined,
        place({ activeConnectionId: null }),
      ),
    ).toBe("Roamgate is not connected to Herdr");
  });

  test("no workspace on the shown connection: said so", () => {
    expect(
      workFileOpen(
        { connectionId: "local", root: mac, path: "a.md" },
        undefined,
        place({ workspaces: [] }),
      ),
    ).toBe("No workspace is open to show the file in");
  });
});

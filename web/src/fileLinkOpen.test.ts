import { expect, test } from "bun:test";
import {
  type FileLinkOpenRequest,
  onFileLinkOpen,
  requestFileLinkOpen,
} from "./fileLinkOpen";

const request = (connectionId: string): FileLinkOpenRequest => ({
  connectionId,
  workspaceId: "w1",
  link: { root: "/r", path: "a.md" },
  newTab: false,
});

test("a request no listener takes waits for the listener of its connection", () => {
  const taken: string[] = [];
  const listen = (connectionId: string) =>
    onFileLinkOpen((asked) => {
      if (asked.connectionId !== connectionId) return false;
      taken.push(`${connectionId}:${asked.link.path}`);
      return true;
    });
  const desktop = listen("desktop");
  try {
    expect(requestFileLinkOpen(request("local"))).toBe(true);
    expect(taken).toEqual([]);
    // The page switched to local: its listener takes it, once.
    desktop();
    const local = listen("local");
    expect(taken).toEqual(["local:a.md"]);
    local();
    const again = listen("local");
    expect(taken).toEqual(["local:a.md"]);
    again();
  } finally {
    desktop();
  }
});

test("no listener at all: false, nothing kept", () => {
  expect(requestFileLinkOpen(request("local"))).toBe(false);
  const taken: unknown[] = [];
  const stop = onFileLinkOpen((asked) => {
    taken.push(asked);
  });
  expect(taken).toEqual([]);
  stop();
});

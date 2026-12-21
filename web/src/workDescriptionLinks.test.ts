import { expect, test } from "bun:test";
import {
  descriptionLinkRoots,
  isFileStat,
  openDescriptionLink,
  remoteLinkRoots,
} from "./workDescriptionLinks";
import type { FileLink } from "./reviewFileLinks";

const checkout = "/home/u/gst2/gst2-gst-launch";
const roots = [
  { connectionId: "desktop", path: "/home/u/gst2/gstreamer/" },
  { connectionId: "desktop", path: "/home/u/gst2" },
  { connectionId: "mac", path: "/Users/u/gst2" },
];

test("a relative link is looked for in the checkout, then the project's roots on this connection", () => {
  expect(descriptionLinkRoots(checkout, roots, "desktop")).toEqual([
    checkout,
    "/home/u/gst2/gstreamer",
    "/home/u/gst2",
  ]);
  expect(descriptionLinkRoots(undefined, roots, "mac")).toEqual([
    "/Users/u/gst2",
  ]);
  expect(remoteLinkRoots(roots, "desktop")).toEqual([roots[2]!]);
});

async function opening(
  link: FileLink,
  files: readonly string[],
  projectRoots = roots,
) {
  const opened: FileLink[] = [];
  const elsewhere: string[] = [];
  const why = await openDescriptionLink({
    link,
    viewRoot: checkout,
    roots: projectRoots,
    connectionId: "desktop",
    isFile: async (path) => files.includes(path),
    open: (found) => opened.push(found),
    openElsewhere: async (path) => {
      elsewhere.push(path);
      return null;
    },
  });
  return { why, opened, elsewhere };
}

test("the workspace's checkout wins when it holds the file", async () => {
  const { opened } = await opening(
    { root: checkout, path: "core/gst/src/property.rs", line: 72 },
    [
      `${checkout}/core/gst/src/property.rs`,
      "/home/u/gst2/gstreamer/core/gst/src/property.rs",
    ],
  );
  expect(opened).toEqual([
    { root: checkout, path: "core/gst/src/property.rs", line: 72 },
  ]);
});

test("a path written from the project's parent folder opens from there", async () => {
  const { opened } = await opening(
    { root: checkout, path: "gst2-gst-launch/core/gst/src/property.rs" },
    ["/home/u/gst2/gst2-gst-launch/core/gst/src/property.rs"],
  );
  expect(opened).toEqual([
    { root: "/home/u/gst2", path: "gst2-gst-launch/core/gst/src/property.rs" },
  ]);
});

test("a file no root here holds goes to the server when the project spans another machine", async () => {
  const { opened, elsewhere, why } = await opening(
    { root: checkout, path: "only/on/the/mac.rs" },
    [],
  );
  expect(opened).toEqual([]);
  expect(elsewhere).toEqual(["only/on/the/mac.rs"]);
  expect(why).toBeNull();
});

test("a file no root holds says so, and opens nothing", async () => {
  const { opened, why } = await opening(
    { root: checkout, path: "nowhere.rs" },
    [],
    roots.slice(0, 2),
  );
  expect(opened).toEqual([]);
  expect(why).toBe(
    `nowhere.rs is in none of ${checkout}, /home/u/gst2/gstreamer, /home/u/gst2`,
  );
});

test("an absolute link, or one resolved elsewhere, opens as it is", async () => {
  const { opened } = await opening({ root: "/", path: "etc/hosts" }, []);
  expect(opened).toEqual([{ root: "/", path: "etc/hosts" }]);
});

test("file.stat's answer is a file by its type", () => {
  expect(isFileStat({ type: "file", size: 3, mtime_ms: 1 })).toBe(true);
  expect(isFileStat({ type: "directory", size: 0, mtime_ms: 1 })).toBe(false);
  expect(isFileStat({ kind: "file" })).toBe(false);
  expect(isFileStat(null)).toBe(false);
});

test("a chat's relative link: the workspace, the agent's folder, then the folders around them", async () => {
  const { chatLinkRoots, openLinkFromRoots } = await import(
    "./workDescriptionLinks"
  );
  const view = "/var/home/u/devel/gstreamer/2.0/gst2-gst-launch";
  const candidates = chatLinkRoots(`${view}/`, [view, "/var/home/u/scratch"]);
  expect(candidates).toEqual([
    view,
    "/var/home/u/scratch",
    "/var/home/u/devel/gstreamer/2.0",
    "/var/home/u/devel/gstreamer",
  ]);
  // Never wider than a top folder.
  expect(chatLinkRoots("/home/u/x", [])).toEqual(["/home/u/x"]);
  const opened: unknown[] = [];
  const why = await openLinkFromRoots({
    link: {
      root: view,
      path: "gst2-pad-lists/core/gst/src/element.rs",
      line: 1034,
    },
    viewRoot: view,
    candidates,
    isFile: async (absolute) =>
      absolute ===
      "/var/home/u/devel/gstreamer/2.0/gst2-pad-lists/core/gst/src/element.rs",
    open: (link) => opened.push(link),
  });
  expect(why).toBeNull();
  expect(opened).toEqual([
    {
      root: "/var/home/u/devel/gstreamer/2.0",
      path: "gst2-pad-lists/core/gst/src/element.rs",
      line: 1034,
    },
  ]);
  // None holds it: said, nothing opened.
  const missing = await openLinkFromRoots({
    link: { root: view, path: "nope.rs" },
    viewRoot: view,
    candidates: [view],
    isFile: async () => false,
    open: (link) => opened.push(link),
  });
  expect(missing).toBe(`nope.rs is in none of ${view}`);
  expect(opened).toHaveLength(1);
});

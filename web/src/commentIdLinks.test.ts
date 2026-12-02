import { afterAll, afterEach, beforeAll, expect, test } from "bun:test";
import { Window as BrowserWindow } from "happy-dom";
import {
  askCommentIds,
  type CommentPlace,
  commentIdsIn,
  commentLinkPlace,
  commentPlace,
  findCommentIdRefs,
  linkCommentIds,
  setCommentLinkDeps,
} from "./commentIdLinks";

/*
 * Thread and comment ids an agent writes, linked to their thread once the
 * server named their place (review.locate), plain text otherwise.
 */

const browser = new BrowserWindow({ url: "http://localhost:8787/" });
const globalsUsed = {
  NodeFilter: browser.NodeFilter,
  HTMLElement: browser.HTMLElement,
};
const saved = new Map<string, PropertyDescriptor | undefined>();

beforeAll(() => {
  for (const [key, value] of Object.entries(globalsUsed)) {
    saved.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
    Object.defineProperty(globalThis, key, {
      configurable: true,
      writable: true,
      value,
    });
  }
});

afterAll(() => {
  for (const [key, descriptor] of saved) {
    if (descriptor) Object.defineProperty(globalThis, key, descriptor);
    else Reflect.deleteProperty(globalThis, key);
  }
});

afterEach(() => setCommentLinkDeps(null));

const ids = (text: string) => findCommentIdRefs(text).map((ref) => ref.id);

test("bracketed ids, and bare ones named as a thread or a comment", () => {
  expect(ids("Answered in [1a2b3c4d] and [5E6F7A8B9C0D].")).toEqual([
    "1a2b3c4d",
    "5e6f7a8b9c0d",
  ]);
  expect(ids("see thread 1a2b3c4d, comment id deadbeef0")).toEqual([
    "1a2b3c4d",
    "deadbeef0",
  ]);
  expect(ids("replied on thread [1a2b3c4d]")).toEqual(["1a2b3c4d"]);
  // A commit, a short hex word, a longer word, a link's text: none.
  expect(ids("commit 1a2b3c4d")).toEqual([]);
  expect(ids("[1a2b3c]")).toEqual([]);
  expect(ids("thread 1a2b3c4dzz")).toEqual([]);
  expect(ids("[see](https://x/1a2b3c4d)")).toEqual([]);
  const [ref] = findCommentIdRefs("in [1a2b3c4d]");
  expect(ref).toEqual({ start: 4, end: 12, id: "1a2b3c4d" });
});

function rootWith(html: string) {
  const root = browser.document.createElement("div");
  root.innerHTML = html;
  return root as unknown as HTMLElement;
}

const PLACE: CommentPlace = {
  review: "aaaaaaaabbbbbbbb",
  thread: "1a2b3c4d00000000",
  comment: "9f9f9f9f11111111",
};

test("only ids with a place become links, undone as they were", () => {
  const html =
    "<p>Done in [9f9f9f9f] (not [00000000]), code <code>[9f9f9f9f]</code></p><pre>[9f9f9f9f]</pre><a href='x'>[9f9f9f9f]</a>";
  const root = rootWith(html);
  expect(commentIdsIn(root)).toEqual(["9f9f9f9f", "00000000"]);
  const undo = linkCommentIds(root, (id) => (id === "9f9f9f9f" ? PLACE : null));
  const links = [...root.querySelectorAll("a.comment-id-link")];
  expect(links.map((link) => link.textContent)).toEqual([
    "9f9f9f9f",
    "9f9f9f9f",
  ]);
  expect(links[0]!.getAttribute("href")).toBe(
    "#roamgate-review=aaaaaaaabbbbbbbb&thread=1a2b3c4d00000000&comment=9f9f9f9f11111111",
  );
  expect(commentLinkPlace(links[0]!)).toEqual(PLACE);
  expect(root.textContent).toContain("not [00000000]");
  expect(root.querySelector("pre")!.innerHTML).toBe("[9f9f9f9f]");
  undo();
  expect(root.innerHTML).toBe(rootWith(html).innerHTML);
  expect(root.querySelector("p")!.childNodes.length).toBe(2);
});

test("a bare id in inline code is one only after the word thread", () => {
  const root = rootWith(
    "<p>thread <code>1a2b3c4d</code> and <code>9f9f9f9f</code></p>",
  );
  expect(commentIdsIn(root)).toEqual(["1a2b3c4d"]);
});

test("ids are asked once, together, and an unknown one stays text", async () => {
  const asked: string[][] = [];
  setCommentLinkDeps({
    connection: () => "local",
    locate: async (_connection, list) => {
      asked.push(list);
      return { "9f9f9f9f": PLACE };
    },
  });
  const done = Promise.withResolvers<void>();
  let calls = 0;
  const both = () => {
    if (++calls === 2) done.resolve();
  };
  expect(askCommentIds("local", ["9f9f9f9f", "00000000"], both)).toBe(true);
  expect(askCommentIds("local", ["9f9f9f9f"], both)).toBe(true);
  await done.promise;
  expect(asked).toEqual([["9f9f9f9f", "00000000"]]);
  expect(commentPlace("local", "9f9f9f9f")).toEqual(PLACE);
  expect(commentPlace("local", "00000000")).toBeNull();
  expect(commentPlace("other", "9f9f9f9f")).toBeUndefined();
  expect(askCommentIds("local", ["9f9f9f9f", "00000000"], () => {})).toBe(
    false,
  );
});

test("a failed lookup leaves the ids as text", async () => {
  setCommentLinkDeps({
    connection: () => "local",
    locate: async () => {
      throw new Error("unknown review method: review.locate");
    },
  });
  const done = Promise.withResolvers<void>();
  askCommentIds("local", ["9f9f9f9f"], () => done.resolve());
  await done.promise;
  expect(commentPlace("local", "9f9f9f9f")).toBeNull();
});

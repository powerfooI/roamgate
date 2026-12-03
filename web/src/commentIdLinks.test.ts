import { afterAll, afterEach, beforeAll, expect, test } from "bun:test";
import { Window as BrowserWindow } from "happy-dom";
import {
  askCommentIds,
  askItemIds,
  type CommentPlace,
  commentIdsIn,
  commentLinkPlace,
  commentPlace,
  findCommentIdRefs,
  findIdRefs,
  type ItemPlace,
  itemIdsIn,
  itemLinkId,
  itemPlace,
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
    locateItems: async () => ({}),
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
    locateItems: async () => {
      throw new Error("unknown method bridge.work.locate");
    },
  });
  const done = Promise.withResolvers<void>();
  askCommentIds("local", ["9f9f9f9f"], () => done.resolve());
  await done.promise;
  expect(commentPlace("local", "9f9f9f9f")).toBeNull();
  const items = Promise.withResolvers<void>();
  askItemIds(["1a521a47"], () => items.resolve());
  await items.promise;
  expect(itemPlace("1a521a47")).toBeNull();
});

/*
 * Work item ids: after the word item (lists too), or any bare id of 8 to
 * 16 hex digits with a digit, linked to the board once the server named
 * the item (bridge.work.locate).
 */

const kinds = (text: string) =>
  findIdRefs(text).map((ref) => `${ref.kind}:${ref.id}`);

test("ids after the word item, in lists, and bare ones with a digit", () => {
  expect(kinds("pick one on item 1a521a47")).toEqual(["item:1a521a47"]);
  expect(kinds("items 1a2b3c4d, 5E6F7A8B and deadbeef")).toEqual([
    "item:1a2b3c4d",
    "item:5e6f7a8b",
    "item:deadbeef",
  ]);
  expect(kinds("Work item #abcdefab, item id: b672e09b44be3df3.")).toEqual([
    "item:abcdefab",
    "item:b672e09b44be3df3",
  ]);
  // Bare: with a digit, 8 to 16 hex digits, a word of its own.
  expect(kinds("see 1a2b3c4d; also deadbeef")).toEqual(["item:1a2b3c4d"]);
  expect(
    kinds("sha 81176fb0b09e0ac58805fbe220699d6ce2610a68, path a/1a2b3c4d"),
  ).toEqual([]);
  expect(kinds("1a2b3c4dzz x-1a2b3c4d 1a2b3c4")).toEqual([]);
  // A thread's or a comment's id is not asked as an item.
  expect(kinds("thread 1a2b3c4d, [5e6f7a8b], item 9f9f9f9f")).toEqual([
    "comment:1a2b3c4d",
    "comment:5e6f7a8b",
    "item:9f9f9f9f",
  ]);
});

const ITEM: ItemPlace = { item: "1a521a47aaaabbbb", title: "Pick a voice" };

test("an item id with an item becomes a link to the board, its title on hover", () => {
  const html =
    "<p>pick one on item 1a521a47 (not 00000000a), <code>1a521a47</code>, item <code>abcdefab</code></p><pre>1a521a47</pre>";
  const root = rootWith(html);
  expect(itemIdsIn(root)).toEqual(["1a521a47", "00000000a", "abcdefab"]);
  expect(commentIdsIn(root)).toEqual([]);
  const undo = linkCommentIds(
    root,
    () => null,
    (id) => (id === "1a521a47" || id === "abcdefab" ? ITEM : null),
  );
  const links = [...root.querySelectorAll("a.comment-id-link")];
  expect(links.map((link) => link.textContent)).toEqual([
    "1a521a47",
    "1a521a47",
    "abcdefab",
  ]);
  expect(links[0]!.getAttribute("href")).toBe(
    "#roamgate-work=1a521a47aaaabbbb",
  );
  expect(links[0]!.getAttribute("title")).toBe("Pick a voice");
  expect(itemLinkId(links[0]!)).toBe("1a521a47aaaabbbb");
  expect(commentLinkPlace(links[0]!)).toBeNull();
  expect(root.querySelector("pre")!.innerHTML).toBe("1a521a47");
  undo();
  expect(root.innerHTML).toBe(rootWith(html).innerHTML);
});

test("item ids are asked together, machine-wide, an unknown one stays text", async () => {
  const asked: string[][] = [];
  setCommentLinkDeps({
    connection: () => "local",
    locate: async () => ({}),
    locateItems: async (list) => {
      asked.push(list);
      return { "1a521a47": ITEM };
    },
  });
  const done = Promise.withResolvers<void>();
  let calls = 0;
  const both = () => {
    if (++calls === 2) done.resolve();
  };
  expect(askItemIds(["1a521a47", "00000000a"], both)).toBe(true);
  expect(askItemIds(["1a521a47"], both)).toBe(true);
  await done.promise;
  expect(asked).toEqual([["1a521a47", "00000000a"]]);
  expect(itemPlace("1a521a47")).toEqual(ITEM);
  expect(itemPlace("00000000a")).toBeNull();
  expect(askItemIds(["1a521a47"], () => {})).toBe(false);
});

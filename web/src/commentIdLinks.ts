import { type RefObject, useLayoutEffect } from "react";
import { openReviewAt } from "./reviewOpenAt";
import { openWork } from "./workOpen";
import "./components/commentIdLinks.css";

/*
 * Thread, comment and Work item ids an agent writes in a text (a chat
 * message, a review comment, a Work item's description). A thread or a
 * comment: `[1a2b3c4d]`, or a bare id it names as one ("thread 1a2b3c4d",
 * "comment 1a2b3c4d"). A Work item: an id after the word item ("item
 * 1a2b3c4d", "items 1a2b3c4d, 5e6f7a8b"), or any other id of 8 to 16 hex
 * digits with a digit in it. Each is asked of the server (review.locate,
 * bridge.work.locate), never guessed: one naming a thread or a comment of
 * the connection's reviews becomes a link opening the review where it
 * lives at that comment, one naming an item a link opening the Work board
 * on it; any other stays plain text.
 */

/** Where an id leads: its review, its thread, and the comment it names. */
export type CommentPlace = { review: string; thread: string; comment?: string };

/** The Work item an id names: its whole id and its title. */
export type ItemPlace = { item: string; title: string };

/** What an id written in a text is asked as. */
export type IdKind = "comment" | "item";

/** An id found in a text: its place there, and what it is asked as. */
export type CommentIdRef = {
  start: number;
  end: number;
  id: string;
  kind?: IdKind;
};

const HEX = "[0-9a-f]{8,32}";
/** `[1a2b3c4d]`, or an id after the word thread or comment (and id, #). */
const REFERENCE = new RegExp(
  `\\[(${HEX})\\]|\\b(?:thread|comment|reply|message)s?(?:\\s+id)?[\\s:#]+\\[?(${HEX})\\b`,
  "gi",
);
const WHOLE_ID = new RegExp(`^\\[?(${HEX})\\]?$`, "i");
/** The word item before an id, or a list of them (and id, #). */
const ITEM_WORD = /\bitems?(?:\s+ids?)?[\s:#]+$/i;
const ITEM_LIST = new RegExp(
  `\\bitems?(?:\\s+ids?)?[\\s:#]+\\[?${HEX}\\]?(?:(?:\\s*,\\s*|\\s+(?:and|or)\\s+|\\s*,\\s*(?:and|or)\\s+)\\[?${HEX}\\]?)*`,
  "gi",
);
const LIST_ID = new RegExp(HEX, "gi");
/** A list's words before its first id. */
const ITEM_HEAD = /^items?(?:\s+ids?)?[\s:#]+/i;
/** An id written alone: 8 to 16 hex digits, one at least a digit. */
const BARE = /(?<![\w/.\-=#@])(?=[a-f]*[0-9])[0-9a-f]{8,16}(?![\w/-])/gi;

/** A word in hex digits only (`deadbeefcafe` of a longer word) is not one. */
function endsWord(text: string, end: number) {
  return !/[0-9a-z]/i.test(text[end] ?? "");
}

/** The ids a text names as threads or comments, the id itself as the span. */
export function findCommentIdRefs(text: string): CommentIdRef[] {
  const found: CommentIdRef[] = [];
  for (const match of text.matchAll(REFERENCE)) {
    const id = match[1] ?? match[2];
    if (!id || match.index === undefined) continue;
    const start = match.index + match[0].lastIndexOf(id);
    if (!endsWord(text, start + id.length)) continue;
    found.push({ start, end: start + id.length, id: id.toLowerCase() });
  }
  return found;
}

/**
 * The ids a text may name as Work items, the id itself as the span: those
 * after the word item, and the other bare ones with a digit; not those
 * `taken` (a thread's or a comment's).
 */
export function findItemIdRefs(
  text: string,
  taken: readonly CommentIdRef[] = findCommentIdRefs(text),
): CommentIdRef[] {
  const found: CommentIdRef[] = [];
  const free = (start: number, end: number) =>
    ![...taken, ...found].some((ref) => start < ref.end && ref.start < end);
  const add = (start: number, id: string) => {
    const end = start + id.length;
    if (endsWord(text, end) && free(start, end))
      found.push({ start, end, id: id.toLowerCase(), kind: "item" });
  };
  for (const list of text.matchAll(ITEM_LIST)) {
    if (list.index === undefined) continue;
    const head = ITEM_HEAD.exec(list[0])?.[0].length ?? 0;
    for (const id of list[0].slice(head).matchAll(LIST_ID))
      if (id.index !== undefined) add(list.index + head + id.index, id[0]);
  }
  for (const bare of text.matchAll(BARE))
    if (bare.index !== undefined) add(bare.index, bare[0]);
  return found.sort((a, b) => a.start - b.start);
}

/** Every id of a text: threads and comments first, then items. */
export function findIdRefs(text: string): CommentIdRef[] {
  const comments = findCommentIdRefs(text).map(
    (ref): CommentIdRef => ({ ...ref, kind: "comment" }),
  );
  return [...comments, ...findItemIdRefs(text, comments)].sort(
    (a, b) => a.start - b.start,
  );
}

/** The link to a place: the page's own hash for a review (reviewOpenAt). */
export function commentPlaceHref(place: CommentPlace): string {
  return `#roamgate-review=${encodeURIComponent(place.review)}&thread=${encodeURIComponent(place.thread)}${
    place.comment ? `&comment=${encodeURIComponent(place.comment)}` : ""
  }`;
}

/** The link to an item: the page's own hash for the board (workOpen). */
export function itemPlaceHref(place: ItemPlace): string {
  return `#roamgate-work=${encodeURIComponent(place.item)}`;
}

/** What the links need: overridden in tests. */
export type CommentLinkDeps = {
  connection: () => string | null;
  locate: (
    connection: string,
    ids: string[],
  ) => Promise<Record<string, CommentPlace>>;
  /** The Work items ids name, machine-wide. */
  locateItems: (ids: string[]) => Promise<Record<string, ItemPlace>>;
};

async function storeDeps(): Promise<CommentLinkDeps> {
  const [{ store }, { reviewCall }, { workCall }] = await Promise.all([
    import("./store"),
    import("./review"),
    import("./work"),
  ]);
  return {
    connection: () => store.get().activeConnectionId,
    locate: async (connection, ids) =>
      (
        await reviewCall<{ found?: Record<string, CommentPlace> }>(
          connection,
          "review.locate",
          { ids },
        )
      ).found ?? {},
    locateItems: async (ids) =>
      (
        await workCall<{ found?: Record<string, ItemPlace> }>("locate", {
          ids,
        })
      ).found ?? {},
  };
}

let given: CommentLinkDeps | null = null;
let loaded: Promise<CommentLinkDeps> | null = null;
function deps(): Promise<CommentLinkDeps> {
  if (given) return Promise.resolve(given);
  loaded ??= storeDeps();
  return loaded;
}

/** An id that named nothing is asked again after this (its comment made since). */
export const UNKNOWN_ID_TTL_MS = 30_000;
/** Ids asked together: those a render finds, gathered for this long. */
const GATHER_MS = 30;
const MAX_IDS = 200;

/**
 * What the server said of ids, by scope (a connection) then id, and the
 * ids waiting to be asked, gathered from the renders for GATHER_MS.
 */
class IdLookup<P> {
  private known = new Map<
    string,
    Map<string, { place: P | null; at: number }>
  >();
  private asking = new Map<string, Set<string>>();
  private waiting: (() => void)[] = [];
  private timer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    private readonly locate: (
      deps: CommentLinkDeps,
      scope: string,
      ids: string[],
    ) => Promise<Record<string, P>>,
    private readonly valid: (place: P | undefined) => boolean,
  ) {}

  reset() {
    this.known.clear();
    this.asking.clear();
    this.waiting.length = 0;
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
  }

  private cached(scope: string, id: string, now = Date.now()) {
    const entry = this.known.get(scope)?.get(id);
    if (!entry) return undefined;
    if (!entry.place && now - entry.at > UNKNOWN_ID_TTL_MS) return undefined;
    return entry;
  }

  place(scope: string, id: string): P | null | undefined {
    const entry = this.cached(scope, id);
    return entry ? entry.place : undefined;
  }

  ask(scope: string, ids: readonly string[], then: () => void) {
    const missing = ids.filter((id) => !this.cached(scope, id));
    if (!missing.length) return false;
    const set = this.asking.get(scope) ?? new Set();
    for (const id of missing) set.add(id);
    this.asking.set(scope, set);
    this.waiting.push(then);
    this.timer ??= setTimeout(() => void this.flush(), GATHER_MS);
    return true;
  }

  private async flush() {
    this.timer = null;
    const batches = [...this.asking];
    this.asking.clear();
    const callbacks = this.waiting.splice(0);
    const current = await deps();
    await Promise.all(
      batches.map(async ([scope, set]) => {
        const ids = [...set];
        const byId = this.known.get(scope) ?? new Map();
        this.known.set(scope, byId);
        for (let at = 0; at < ids.length; at += MAX_IDS) {
          const part = ids.slice(at, at + MAX_IDS);
          // A server from before the lookup, or a failed call: plain text.
          const found = await this.locate(current, scope, part).catch(
            () => ({}) as Record<string, P>,
          );
          const now = Date.now();
          for (const id of part) {
            const place = found[id];
            byId.set(id, { place: this.valid(place) ? place! : null, at: now });
          }
        }
      }),
    );
    for (const callback of callbacks) callback();
  }
}

const comments = new IdLookup<CommentPlace>(
  (given, connection, ids) => given.locate(connection, ids),
  (place) => !!place && typeof place.review === "string" && !!place.thread,
);
/** Work items are the machine's, whatever the connection. */
const ITEMS_SCOPE = "work";
const items = new IdLookup<ItemPlace>(
  (given, _scope, ids) => given.locateItems(ids),
  (place) => !!place && typeof place.item === "string" && !!place.item,
);

/** Tests: the connection and the lookups used, and fresh caches. */
export function setCommentLinkDeps(next: CommentLinkDeps | null) {
  given = next;
  comments.reset();
  items.reset();
}

/** What the server said of an id on a connection, when asked lately. */
export function commentPlace(
  connection: string,
  id: string,
): CommentPlace | null | undefined {
  return comments.place(connection, id);
}

/**
 * Asks the ids not known yet, gathered with those other renders ask;
 * `then` runs once they are answered. False when all are known.
 */
export function askCommentIds(
  connection: string,
  ids: readonly string[],
  then: () => void,
) {
  return comments.ask(connection, ids, then);
}

/** The Work item an id names, when asked lately. */
export function itemPlace(id: string): ItemPlace | null | undefined {
  return items.place(ITEMS_SCOPE, id);
}

/** Asks the item ids not known yet, as askCommentIds. */
export function askItemIds(ids: readonly string[], then: () => void) {
  return items.ask(ITEMS_SCOPE, ids, then);
}

/** The text nodes ids are looked for in: not in code blocks nor links. */
function candidateTexts(root: HTMLElement): Text[] {
  const walker = root.ownerDocument.createTreeWalker(
    root,
    NodeFilter.SHOW_TEXT,
  );
  const texts: Text[] = [];
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    const parent = node.parentElement;
    if (!parent || parent.closest("a, pre, .forge-slot")) continue;
    texts.push(node);
  }
  return texts;
}

/** The ids of a text node: in inline code, its whole text, as named. */
function refsOf(node: Text): CommentIdRef[] {
  const refs = findIdRefs(node.data);
  if (node.parentElement?.tagName !== "CODE") return refs;
  if (refs.some((ref) => ref.kind === "comment")) return refs;
  // `[1a2b3c4d]`, or `1a2b3c4d` after "thread" or "item": the code's text.
  const whole = WHOLE_ID.exec(node.data.trim());
  if (!whole?.[1]) return refs;
  const bracketed = node.data.trim().startsWith("[");
  const before = node.parentElement.previousSibling?.textContent ?? "";
  const kind: IdKind | null =
    bracketed ||
    /\b(thread|comment|reply|message)s?(\s+id)?[\s:#]*$/i.test(before)
      ? "comment"
      : ITEM_WORD.test(before)
        ? "item"
        : null;
  if (!kind) return refs;
  const start = node.data.indexOf(whole[1]);
  return [
    { start, end: start + whole[1].length, id: whole[1].toLowerCase(), kind },
  ];
}

/** The ids under `root` asked as `kind` (what a render asks the server). */
function idsIn(root: HTMLElement, kind: IdKind): string[] {
  const ids = new Set<string>();
  for (const node of candidateTexts(root))
    for (const ref of refsOf(node)) if (ref.kind === kind) ids.add(ref.id);
  return [...ids];
}

/** The thread and comment ids under `root`. */
export function commentIdsIn(root: HTMLElement): string[] {
  return idsIn(root, "comment");
}

/** The ids under `root` that may name Work items. */
export function itemIdsIn(root: HTMLElement): string[] {
  return idsIn(root, "item");
}

/**
 * The ids under `root` with a place made links (a thread's or a comment's
 * by `placeOf`, an item's by `itemOf`); returns the undo (the text as it
 * was).
 */
export function linkCommentIds(
  root: HTMLElement,
  placeOf: (id: string) => CommentPlace | null | undefined,
  itemOf: (id: string) => ItemPlace | null | undefined = () => undefined,
): () => void {
  const made: { anchor: HTMLAnchorElement; text: Text }[] = [];
  const doc = root.ownerDocument;
  const anchorFor = (ref: CommentIdRef) => {
    const anchor = doc.createElement("a");
    anchor.className = "comment-id-link";
    if (ref.kind === "item") {
      const item = itemOf(ref.id);
      if (!item) return null;
      anchor.href = itemPlaceHref(item);
      anchor.dataset.itemLink = "";
      anchor.dataset.item = item.item;
      anchor.title = item.title || "Open this Work item";
      return anchor;
    }
    const place = placeOf(ref.id);
    if (!place) return null;
    anchor.href = commentPlaceHref(place);
    anchor.dataset.commentLink = "";
    anchor.dataset.review = place.review;
    anchor.dataset.thread = place.thread;
    if (place.comment) anchor.dataset.comment = place.comment;
    anchor.title = place.comment ? "Open this comment" : "Open this thread";
    return anchor;
  };
  for (const node of candidateTexts(root)) {
    const refs = refsOf(node)
      .map((ref) => ({ ref, anchor: anchorFor(ref) }))
      .filter(
        (each): each is { ref: CommentIdRef; anchor: HTMLAnchorElement } =>
          each.anchor !== null,
      );
    if (!refs.length) continue;
    const parts: Node[] = [];
    let at = 0;
    for (const { ref, anchor } of refs) {
      if (ref.start > at)
        parts.push(doc.createTextNode(node.data.slice(at, ref.start)));
      const text = doc.createTextNode(node.data.slice(ref.start, ref.end));
      anchor.append(text);
      parts.push(anchor);
      made.push({ anchor, text });
      at = ref.end;
    }
    if (at < node.data.length)
      parts.push(doc.createTextNode(node.data.slice(at)));
    node.replaceWith(...parts);
  }
  return () => {
    for (const { anchor, text } of made) {
      if (!anchor.parentNode) continue;
      anchor.replaceWith(text);
      text.parentNode?.normalize();
    }
  };
}

/** The place a link made by linkCommentIds leads to. */
export function commentLinkPlace(anchor: Element): CommentPlace | null {
  if (
    !(anchor instanceof HTMLElement) ||
    anchor.dataset.commentLink === undefined
  )
    return null;
  const { review, thread, comment } = anchor.dataset;
  if (!review || !thread) return null;
  return { review, thread, ...(comment ? { comment } : {}) };
}

/** The Work item a link made by linkCommentIds opens. */
export function itemLinkId(anchor: Element): string | null {
  if (!(anchor instanceof HTMLElement) || anchor.dataset.itemLink === undefined)
    return null;
  return anchor.dataset.item || null;
}

let clicks = false;
/**
 * A click on a link opens its review at the comment, or the Work board on
 * its item, in this page; with a modifier (or the middle button) the
 * browser opens its hash elsewhere. Taken before the views' own link
 * handling (the document's capture).
 */
function watchClicks(doc: Document) {
  if (clicks) return;
  clicks = true;
  doc.addEventListener(
    "click",
    (event) => {
      if (
        event.button !== 0 ||
        event.ctrlKey ||
        event.metaKey ||
        event.shiftKey
      )
        return;
      const anchor =
        event.target instanceof Element
          ? event.target.closest("a[data-comment-link], a[data-item-link]")
          : null;
      if (!anchor) return;
      const item = itemLinkId(anchor);
      if (item) {
        event.preventDefault();
        event.stopPropagation();
        openWork(item);
        return;
      }
      const place = commentLinkPlace(anchor);
      if (!place) return;
      event.preventDefault();
      event.stopPropagation();
      void deps().then(({ connection }) => {
        const id = connection();
        if (id)
          void openReviewAt(id, place.review, {
            thread: place.thread,
            ...(place.comment ? { comment: place.comment } : {}),
          });
      });
    },
    true,
  );
}

/**
 * The ids in the HTML drawn under `root`, as links once the server named
 * their place; redone when `html` changes.
 */
export function useCommentIdLinks(
  rootRef: RefObject<HTMLElement | null>,
  html: string,
  enabled = true,
) {
  useLayoutEffect(() => {
    const root = rootRef.current;
    if (!enabled || !root) return;
    const commentIds = commentIdsIn(root);
    const itemIds = itemIdsIn(root);
    if (!commentIds.length && !itemIds.length) return;
    watchClicks(root.ownerDocument);
    let undo = () => {};
    let gone = false;
    const draw = (connection: string | null) => {
      undo();
      undo = linkCommentIds(
        root,
        (id) => (connection ? commentPlace(connection, id) : undefined),
        itemPlace,
      );
    };
    const redraw = (connection: string | null) => () => {
      if (!gone) draw(connection);
    };
    void deps().then(({ connection: current }) => {
      const connection = current();
      if (gone) return;
      draw(connection);
      if (connection && commentIds.length)
        askCommentIds(connection, commentIds, redraw(connection));
      if (itemIds.length) askItemIds(itemIds, redraw(connection));
    });
    return () => {
      gone = true;
      undo();
    };
    // Redrawn when the HTML changes; the ref is stable.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [html, enabled]);
}

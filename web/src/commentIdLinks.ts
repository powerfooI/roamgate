import { type RefObject, useLayoutEffect } from "react";
import { openReviewAt } from "./reviewOpenAt";
import "./components/commentIdLinks.css";

/*
 * Thread and comment ids an agent writes in a text (a chat message, a
 * review comment, a Work item's description): `[1a2b3c4d]`, or a bare id
 * it names as one ("thread 1a2b3c4d", "comment 1a2b3c4d"). Each is asked
 * of the server (review.locate), never guessed: one naming a thread or a
 * comment of the connection's reviews becomes a link opening the review
 * where it lives at that comment; any other stays plain text.
 */

/** Where an id leads: its review, its thread, and the comment it names. */
export type CommentPlace = { review: string; thread: string; comment?: string };

/** An id found in a text: its place there. */
export type CommentIdRef = { start: number; end: number; id: string };

const HEX = "[0-9a-f]{8,32}";
/** `[1a2b3c4d]`, or an id after the word thread or comment (and id, #). */
const REFERENCE = new RegExp(
  `\\[(${HEX})\\]|\\b(?:thread|comment|reply|message)s?(?:\\s+id)?[\\s:#]+\\[?(${HEX})\\b`,
  "gi",
);
const WHOLE_ID = new RegExp(`^\\[?(${HEX})\\]?$`, "i");

/** The ids a text names as threads or comments, the id itself as the span. */
export function findCommentIdRefs(text: string): CommentIdRef[] {
  const found: CommentIdRef[] = [];
  for (const match of text.matchAll(REFERENCE)) {
    const id = match[1] ?? match[2];
    if (!id || match.index === undefined) continue;
    // A word in hex digits only (`deadbeefcafe` of a longer word) is not one.
    const start = match.index + match[0].lastIndexOf(id);
    if (/[0-9a-z]/i.test(text[start + id.length] ?? "")) continue;
    found.push({ start, end: start + id.length, id: id.toLowerCase() });
  }
  return found;
}

/** The link to a place: the page's own hash for a review (reviewOpenAt). */
export function commentPlaceHref(place: CommentPlace): string {
  return `#roamgate-review=${encodeURIComponent(place.review)}&thread=${encodeURIComponent(place.thread)}${
    place.comment ? `&comment=${encodeURIComponent(place.comment)}` : ""
  }`;
}

/** What the links need: overridden in tests. */
export type CommentLinkDeps = {
  connection: () => string | null;
  locate: (
    connection: string,
    ids: string[],
  ) => Promise<Record<string, CommentPlace>>;
};

async function storeDeps(): Promise<CommentLinkDeps> {
  const [{ store }, { reviewCall }] = await Promise.all([
    import("./store"),
    import("./review"),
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
  };
}

let given: CommentLinkDeps | null = null;
let loaded: Promise<CommentLinkDeps> | null = null;
function deps(): Promise<CommentLinkDeps> {
  if (given) return Promise.resolve(given);
  loaded ??= storeDeps();
  return loaded;
}

/** Tests: the connection and the lookup used, and a fresh cache. */
export function setCommentLinkDeps(next: CommentLinkDeps | null) {
  given = next;
  known.clear();
  asking.clear();
  waiting.length = 0;
  if (timer) clearTimeout(timer);
  timer = null;
}

/** An id that named nothing is asked again after this (its comment made since). */
export const UNKNOWN_ID_TTL_MS = 30_000;
/** Ids asked together: those a render finds, gathered for this long. */
const GATHER_MS = 30;
const MAX_IDS = 200;

type Known = { place: CommentPlace | null; at: number };
/** By connection then id: what the server said. */
const known = new Map<string, Map<string, Known>>();
/** By connection: the ids waiting to be asked, and who waits on them. */
const asking = new Map<string, Set<string>>();
const waiting: (() => void)[] = [];
let timer: ReturnType<typeof setTimeout> | null = null;

function cached(connection: string, id: string, now = Date.now()) {
  const entry = known.get(connection)?.get(id);
  if (!entry) return undefined;
  if (!entry.place && now - entry.at > UNKNOWN_ID_TTL_MS) return undefined;
  return entry;
}

/** What the server said of an id on a connection, when asked lately. */
export function commentPlace(
  connection: string,
  id: string,
): CommentPlace | null | undefined {
  const entry = cached(connection, id);
  return entry ? entry.place : undefined;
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
  const missing = ids.filter((id) => !cached(connection, id));
  if (!missing.length) return false;
  const set = asking.get(connection) ?? new Set();
  for (const id of missing) set.add(id);
  asking.set(connection, set);
  waiting.push(then);
  timer ??= setTimeout(() => void flush(), GATHER_MS);
  return true;
}

async function flush() {
  timer = null;
  const batches = [...asking];
  asking.clear();
  const callbacks = waiting.splice(0);
  const { locate } = await deps();
  await Promise.all(
    batches.map(async ([connection, set]) => {
      const ids = [...set];
      const byId = known.get(connection) ?? new Map<string, Known>();
      known.set(connection, byId);
      for (let at = 0; at < ids.length; at += MAX_IDS) {
        const part = ids.slice(at, at + MAX_IDS);
        // A server from before review.locate, or a failed call: plain text.
        const found = await locate(connection, part).catch(
          () => ({}) as Record<string, CommentPlace>,
        );
        const now = Date.now();
        for (const id of part) {
          const place = found[id];
          byId.set(id, {
            place:
              place && typeof place.review === "string" && place.thread
                ? place
                : null,
            at: now,
          });
        }
      }
    }),
  );
  for (const callback of callbacks) callback();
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

/** The ids of a text node: in inline code, only one named as such. */
function refsOf(node: Text): CommentIdRef[] {
  const refs = findCommentIdRefs(node.data);
  if (refs.length || node.parentElement?.tagName !== "CODE") return refs;
  // `[1a2b3c4d]`, or `1a2b3c4d` after "thread": the code's whole text.
  const whole = WHOLE_ID.exec(node.data.trim());
  if (!whole?.[1]) return refs;
  const bracketed = node.data.trim().startsWith("[");
  const before = node.parentElement.previousSibling?.textContent ?? "";
  if (
    !bracketed &&
    !/\b(thread|comment|reply|message)s?(\s+id)?[\s:#]*$/i.test(before)
  )
    return refs;
  const start = node.data.indexOf(whole[1]);
  return [{ start, end: start + whole[1].length, id: whole[1].toLowerCase() }];
}

/** The ids under `root` (what a render asks the server). */
export function commentIdsIn(root: HTMLElement): string[] {
  const ids = new Set<string>();
  for (const node of candidateTexts(root))
    for (const ref of refsOf(node)) ids.add(ref.id);
  return [...ids];
}

/**
 * The ids under `root` with a place made links; returns the undo (the
 * text as it was).
 */
export function linkCommentIds(
  root: HTMLElement,
  placeOf: (id: string) => CommentPlace | null | undefined,
): () => void {
  const made: { anchor: HTMLAnchorElement; text: Text }[] = [];
  const doc = root.ownerDocument;
  for (const node of candidateTexts(root)) {
    const refs = refsOf(node).filter((ref) => placeOf(ref.id));
    if (!refs.length) continue;
    const parts: Node[] = [];
    let at = 0;
    for (const ref of refs) {
      const place = placeOf(ref.id)!;
      if (ref.start > at)
        parts.push(doc.createTextNode(node.data.slice(at, ref.start)));
      const text = doc.createTextNode(node.data.slice(ref.start, ref.end));
      const anchor = doc.createElement("a");
      anchor.className = "comment-id-link";
      anchor.href = commentPlaceHref(place);
      anchor.dataset.commentLink = "";
      anchor.dataset.review = place.review;
      anchor.dataset.thread = place.thread;
      if (place.comment) anchor.dataset.comment = place.comment;
      anchor.title = place.comment ? "Open this comment" : "Open this thread";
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

let clicks = false;
/**
 * A click on a link opens its review at the comment, in this page; with
 * a modifier (or the middle button) the browser opens its hash elsewhere.
 * Taken before the views' own link handling (the document's capture).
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
          ? event.target.closest("a[data-comment-link]")
          : null;
      const place = anchor ? commentLinkPlace(anchor) : null;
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
    const ids = commentIdsIn(root);
    if (!ids.length) return;
    watchClicks(root.ownerDocument);
    let undo = () => {};
    let gone = false;
    const draw = (connection: string) => {
      undo();
      undo = linkCommentIds(root, (id) => commentPlace(connection, id));
    };
    void deps().then(({ connection: current }) => {
      const connection = current();
      if (gone || !connection) return;
      draw(connection);
      askCommentIds(connection, ids, () => {
        if (!gone) draw(connection);
      });
    });
    return () => {
      gone = true;
      undo();
    };
    // Redrawn when the HTML changes; the ref is stable.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [html, enabled]);
}

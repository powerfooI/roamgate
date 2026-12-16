import {
  type MutableRefObject,
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import {
  addOlderPage,
  canLoadOlder,
  endOlder,
  type OlderHistory,
  type OlderHistoryPage,
  type OlderWindow,
  oldestShownEntry,
} from "./agentHistory";
import { mountKeyOf } from "./chatMountWindow";
import "./olderHistory.css";

// How many entries scrolling to the top reads before what is shown.
export const OLDER_PAGE_SIZE = 50;
// How close to the top of the list counts as scrolled to it.
const OLDER_TRIGGER_PX = 48;

export type OlderHistoryPaging = {
  /** What scrolling up read before the window. */
  older: OlderHistory | null;
  olderRef: MutableRefObject<OlderHistory | null>;
  /** A page is being read. */
  loading: boolean;
  /** One page of what came before the oldest entry shown, put in front. */
  load: () => void;
  /** The older entries once the window changed (slideOlder). */
  setOlder: (next: OlderHistory | null) => void;
  /** Another conversation: nothing older read, nothing in flight. */
  reset: () => void;
  /** The next scroll is not the reader's: it reads nothing older. */
  skipNextScroll: (skip: boolean) => void;
};

/**
 * Earlier entries of a conversation shown by its last ones (a chat's
 * window, a subagent's last page), read a page at a time as the reader
 * scrolls to the top of `scrollerRef`; the entry first in view stays where
 * it was. `readPage` reads the entries before one (agent_history.older,
 * agent_task.get's before_id); `windowRef` holds the entries shown now.
 */
export function useOlderHistory({
  windowRef,
  readPage,
  isCurrent,
  scrollerRef,
  itemsRef,
}: {
  windowRef: RefObject<OlderWindow | null>;
  readPage: (beforeId: string, limit: number) => Promise<unknown>;
  isCurrent: () => boolean;
  scrollerRef: RefObject<HTMLElement | null>;
  itemsRef: RefObject<HTMLElement | null>;
}): OlderHistoryPaging {
  const [older, setOlderState] = useState<OlderHistory | null>(null);
  const olderRef = useRef<OlderHistory | null>(null);
  const [loading, setLoading] = useState(false);
  const loadingRef = useRef(false);
  const seqRef = useRef(0);
  // The first entry in view when older ones were asked for, and where it
  // was: it stays there once they are put in front of it.
  const anchorRef = useRef<{ element: Element; top: number } | null>(null);
  const readRef = useRef({ readPage, isCurrent });
  readRef.current = { readPage, isCurrent };

  const setOlder = useCallback((next: OlderHistory | null) => {
    if (next === olderRef.current) return;
    olderRef.current = next;
    setOlderState(next);
  }, []);

  const reset = useCallback(() => {
    olderRef.current = null;
    seqRef.current += 1;
    anchorRef.current = null;
    loadingRef.current = false;
    setOlderState(null);
    setLoading(false);
  }, []);

  const load = useCallback(() => {
    const live = windowRef.current;
    const { readPage: read, isCurrent: current } = readRef.current;
    if (
      !current() ||
      loadingRef.current ||
      !canLoadOlder(olderRef.current, live)
    )
      return;
    const before = oldestShownEntry(olderRef.current, live);
    if (!live || !before) return;
    const scroller = scrollerRef.current;
    const items = itemsRef.current;
    if (scroller && items) {
      const top = scroller.getBoundingClientRect().top;
      const first = [...items.children].find(
        (child) => child.getBoundingClientRect().bottom > top,
      );
      if (first)
        anchorRef.current = {
          element: first,
          top: first.getBoundingClientRect().top,
        };
    }
    const epoch = live.cursor.epoch;
    const seq = seqRef.current + 1;
    seqRef.current = seq;
    loadingRef.current = true;
    setLoading(true);
    const stillCurrent = () => seqRef.current === seq && current();
    read(before.id, OLDER_PAGE_SIZE)
      .then((page) => {
        if (!stillCurrent()) return;
        setOlder(
          addOlderPage(
            olderRef.current,
            epoch,
            page as OlderHistoryPage,
            windowRef.current?.messages ?? [],
          ),
        );
      })
      .catch((error: unknown) => {
        if (!stillCurrent()) return;
        // Gone from the history (a reset): nothing older for now.
        if (String(error).includes("no longer in the history"))
          setOlder(endOlder(olderRef.current, epoch));
      })
      .finally(() => {
        if (seqRef.current !== seq) return;
        loadingRef.current = false;
        setLoading(false);
      });
  }, [itemsRef, scrollerRef, setOlder, windowRef]);
  const loadRef = useRef(load);
  loadRef.current = load;

  // Older entries put in front: the entry that was first in view stays
  // where it was, the reader reading on from it.
  // The loading row coming and going moves nothing either.
  useLayoutEffect(() => {
    const anchor = anchorRef.current;
    if (!anchor) return;
    const scroller = scrollerRef.current;
    // A long chat draws an item away from the view as an empty box, and
    // the item come near in its place (chatMountWindow): the same item.
    if (!anchor.element.isConnected) {
      const id = mountKeyOf(anchor.element);
      const again = id
        ? itemsRef.current?.querySelector(
            `:scope > [data-bubble-id="${CSS.escape(id)}"], :scope > [data-place-id="${CSS.escape(id)}"]`,
          )
        : null;
      if (again) anchor.element = again;
    }
    if (scroller && anchor.element.isConnected) {
      scroller.scrollTop +=
        anchor.element.getBoundingClientRect().top - anchor.top;
      anchor.top = anchor.element.getBoundingClientRect().top;
    }
    if (!loading) anchorRef.current = null;
  }, [itemsRef, older, loading, scrollerRef]);

  // Scrolling to the top of the list reads one page more; nothing is read
  // before the reader goes there. The list element can change with the
  // view (chat, timeline), so it is checked after every render.
  const skipScrollRef = useRef(false);
  const scrollerListenerRef = useRef<{
    element: HTMLElement;
    stop: () => void;
  } | null>(null);
  useEffect(() => {
    const scroller = scrollerRef.current;
    if (scrollerListenerRef.current?.element === scroller) return;
    scrollerListenerRef.current?.stop();
    scrollerListenerRef.current = null;
    if (!scroller) return;
    const onScroll = () => {
      if (skipScrollRef.current) {
        skipScrollRef.current = false;
        return;
      }
      if (scroller.clientHeight > 0 && scroller.scrollTop <= OLDER_TRIGGER_PX)
        loadRef.current();
    };
    scroller.addEventListener("scroll", onScroll, { passive: true });
    scrollerListenerRef.current = {
      element: scroller,
      stop: () => scroller.removeEventListener("scroll", onScroll),
    };
  });
  useEffect(
    () => () => {
      scrollerListenerRef.current?.stop();
      scrollerListenerRef.current = null;
    },
    [],
  );
  const skipNextScroll = useCallback((skip: boolean) => {
    skipScrollRef.current = skip;
  }, []);

  return {
    older,
    olderRef,
    loading,
    load,
    setOlder,
    reset,
    skipNextScroll,
  };
}

/** Above the oldest entry shown: older ones loading, or none left. */
export function OlderHistoryRow({
  loading,
  end,
}: {
  loading: boolean;
  end: boolean;
}) {
  if (loading)
    return (
      <div className="agent-history-older" role="status">
        <span className="terminal-loading-dot" />
        Loading older messages
      </div>
    );
  if (end)
    return (
      <div className="agent-history-older is-end">
        Beginning of the conversation
      </div>
    );
  return null;
}

/** Whether every entry before the window has been read. */
export function olderEnd(
  older: OlderHistory | null,
  window: OlderWindow | null,
): boolean {
  return !!window && older?.epoch === window.cursor.epoch && !older.hasMore;
}

import { useEffect, useRef, useState } from "react";

/** How far a finger goes sideways for a swipe. */
const SWIPE_MIN_PX = 60;
/** A slower move is a drag or a scroll, not a swipe. */
const SWIPE_MAX_MS = 800;

/** Where a swipe never starts: boxes the user types in, sliders. */
const SWIPE_IGNORED =
  "input, textarea, select, [contenteditable]:not([contenteditable='false']), [role='slider']";

function startsOutsideSwipe(
  target: EventTarget | null,
  root: Element,
  ignore: string | undefined,
) {
  if (!(target instanceof Element)) return true;
  if (target.closest(ignore ? `${SWIPE_IGNORED}, ${ignore}` : SWIPE_IGNORED))
    return true;
  // Something that scrolls sideways keeps its own swipe.
  for (
    let node: Element | null = target;
    node && node !== root;
    node = node.parentElement
  ) {
    if (
      node.scrollWidth > node.clientWidth + 1 &&
      /(auto|scroll)/.test(getComputedStyle(node).overflowX)
    )
      return true;
  }
  return false;
}

/**
 * A quick sideways swipe on an element (a touch, or a pointer's drag):
 * `onSwipe(1)` for a swipe to the left (the next one), `onSwipe(-1)` to
 * the right (the previous one). One started in a box, on a slider, in
 * something that scrolls sideways, or in `ignore`, is theirs; a mostly
 * vertical move is a scroll, a selection made is kept. Returns the
 * callback ref to put on the element.
 */
export function useHorizontalSwipe({
  enabled,
  onSwipe,
  ignore,
}: {
  enabled: boolean;
  onSwipe: (direction: 1 | -1) => void;
  /** More places (a selector) a swipe never starts in. */
  ignore?: string;
}): (element: HTMLElement | null) => void {
  const [root, setRoot] = useState<HTMLElement | null>(null);
  const start = useRef<{ x: number; y: number; at: number } | null>(null);
  const state = useRef({ enabled, onSwipe, ignore });
  state.current = { enabled, onSwipe, ignore };

  useEffect(() => {
    if (!root) return;
    const begin = (target: EventTarget | null, x: number, y: number) => {
      start.current = null;
      const current = state.current;
      if (!current.enabled) return;
      if (startsOutsideSwipe(target, root, current.ignore)) return;
      start.current = { x, y, at: Date.now() };
    };
    const finish = (x: number, y: number) => {
      const from = start.current;
      start.current = null;
      if (!from) return;
      const dx = x - from.x;
      const dy = y - from.y;
      if (
        Math.abs(dx) < SWIPE_MIN_PX ||
        Math.abs(dx) < 2 * Math.abs(dy) ||
        Date.now() - from.at > SWIPE_MAX_MS ||
        window.getSelection()?.isCollapsed === false ||
        !state.current.enabled
      )
        return;
      state.current.onSwipe(dx < 0 ? 1 : -1);
    };
    // A touch device sends both touch and pointer events; the first end wins.
    const touchStart = (event: TouchEvent) => {
      if (event.touches.length !== 1) {
        start.current = null;
        return;
      }
      const touch = event.touches[0]!;
      begin(event.target, touch.clientX, touch.clientY);
    };
    const touchEnd = (event: TouchEvent) => {
      const touch = event.changedTouches[0];
      if (touch) finish(touch.clientX, touch.clientY);
    };
    const pointerDown = (event: PointerEvent) => {
      if (!event.isPrimary || event.button !== 0) return;
      if (event.pointerType === "touch" && start.current) return;
      begin(event.target, event.clientX, event.clientY);
    };
    const pointerUp = (event: PointerEvent) => {
      if (!event.isPrimary) return;
      finish(event.clientX, event.clientY);
    };
    root.addEventListener("touchstart", touchStart, { passive: true });
    root.addEventListener("touchend", touchEnd);
    root.addEventListener("pointerdown", pointerDown);
    root.addEventListener("pointerup", pointerUp);
    return () => {
      root.removeEventListener("touchstart", touchStart);
      root.removeEventListener("touchend", touchEnd);
      root.removeEventListener("pointerdown", pointerDown);
      root.removeEventListener("pointerup", pointerUp);
    };
  }, [root]);

  return setRoot;
}

/**
 * Something shown for a moment (a swipe's position): `flash()` shows it
 * for `ms`, again from the start at each call.
 */
export function useFlash(ms: number): [boolean, () => void] {
  const [until, setUntil] = useState(0);
  useEffect(() => {
    if (!until) return;
    const timer = window.setTimeout(
      () => setUntil(0),
      Math.max(0, until - Date.now()),
    );
    return () => window.clearTimeout(timer);
  }, [until]);
  return [until !== 0, () => setUntil(Date.now() + ms)];
}

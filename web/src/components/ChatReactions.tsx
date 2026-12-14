import { Plus } from "lucide-react";
import {
  type MouseEvent,
  type PointerEvent,
  useEffect,
  useRef,
  useState,
} from "react";
import { MORE_REACTIONS, QUICK_REACTIONS } from "../chatReactions";
import "./ChatReactions.css";

/** How long a finger rests on a message before its reactions open. */
export const LONG_PRESS_MS = 450;
/** A finger that moves this far scrolls: no long press. */
const LONG_PRESS_SLOP_PX = 10;

/**
 * A message's reactions: a round chip per emoji, on the bubble's lower
 * corner. A tap on one takes it back.
 */
export function MessageReactions({
  emojis,
  onRemove,
}: {
  emojis: readonly string[];
  onRemove?: (emoji: string) => void;
}) {
  if (!emojis.length) return null;
  return (
    <div className="chat-reactions" role="group" aria-label="Reactions">
      {emojis.map((emoji) => (
        <button
          key={emoji}
          type="button"
          className="chat-reaction"
          aria-pressed={true}
          aria-label={`${emoji}: take this reaction back`}
          title={onRemove ? "Take this reaction back" : undefined}
          disabled={!onRemove}
          onClick={() => onRemove?.(emoji)}
        >
          {emoji}
        </button>
      ))}
    </div>
  );
}

/**
 * The emojis to react with: the quick ones in a row, the rest a tap away.
 * Picking one already on the message takes it back.
 */
export function ReactionPicker({
  chosen,
  onPick,
  onClose,
}: {
  chosen: readonly string[];
  onPick: (emoji: string, on: boolean) => void;
  onClose: () => void;
}) {
  const [more, setMore] = useState(false);
  const ref = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    // A tap anywhere else closes it.
    const away = (event: Event) => {
      if (ref.current && !ref.current.contains(event.target as Node)) onClose();
    };
    document.addEventListener("pointerdown", away);
    return () => document.removeEventListener("pointerdown", away);
  }, [onClose]);
  useEffect(() => {
    ref.current?.querySelector<HTMLButtonElement>("button")?.focus();
  }, []);
  const pick = (emoji: string) => {
    onPick(emoji, !chosen.includes(emoji));
    onClose();
  };
  const button = (emoji: string) => (
    <button
      key={emoji}
      type="button"
      className="chat-reaction-pick"
      aria-pressed={chosen.includes(emoji)}
      aria-label={
        chosen.includes(emoji) ? `${emoji}: take it back` : `React ${emoji}`
      }
      onClick={() => pick(emoji)}
    >
      {emoji}
    </button>
  );
  return (
    <div
      ref={ref}
      className="chat-reaction-picker"
      role="group"
      aria-label="React to this message"
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.stopPropagation();
          onClose();
        }
      }}
    >
      <div className="chat-reaction-picker-row">
        {QUICK_REACTIONS.map(button)}
        <button
          type="button"
          className="chat-reaction-pick is-more"
          aria-expanded={more}
          aria-label="More reactions"
          title="More reactions"
          onClick={() => setMore((open) => !open)}
        >
          <Plus size={14} aria-hidden="true" />
        </button>
      </div>
      {more ? (
        <div className="chat-reaction-picker-grid">
          {MORE_REACTIONS.map(button)}
        </div>
      ) : null}
    </div>
  );
}

/**
 * A finger resting on a message (`onLongPress`), as a phone's chat apps
 * open their reactions; a mouse or a finger that scrolls does nothing.
 */
export function useLongPress(onLongPress: (() => void) | undefined) {
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const start = useRef<{ x: number; y: number } | null>(null);
  const fired = useRef(false);
  const clear = () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    start.current = null;
  };
  useEffect(() => clear, []);
  if (!onLongPress) return {};
  return {
    onPointerDown: (event: PointerEvent<HTMLElement>) => {
      fired.current = false;
      if (event.pointerType !== "touch") return;
      clear();
      start.current = { x: event.clientX, y: event.clientY };
      timer.current = setTimeout(() => {
        timer.current = null;
        fired.current = true;
        onLongPress();
      }, LONG_PRESS_MS);
    },
    onPointerMove: (event: PointerEvent<HTMLElement>) => {
      const from = start.current;
      if (
        from &&
        Math.hypot(event.clientX - from.x, event.clientY - from.y) >
          LONG_PRESS_SLOP_PX
      )
        clear();
    },
    onPointerUp: clear,
    onPointerCancel: clear,
    // The long press opened the reactions: not the browser's own menu too.
    onContextMenu: (event: MouseEvent<HTMLElement>) => {
      if (fired.current || timer.current) event.preventDefault();
    },
  };
}

import { useLayoutEffect, useRef, useState } from "react";
import type { InspectorCompletion } from "../inspectorCommands";
import "./CommandLine.css";

/*
 * The Vim-like prompt at a view's bottom edge: `:` for a command or `/` for
 * a search. A `:` lists the commands above it at once, every one on a bare
 * `:`, filtered as you type (a command's arguments once its name and a
 * space are typed); Tab / Shift+Tab, or Down / Up, go through them, a click
 * picks one. Enter runs what is typed; Esc, or Backspace on nothing, leaves.
 */
export function CommandLine({
  kind,
  completions = () => [],
  initial = "",
  onSubmit,
  onCancel,
  onBlur,
}: {
  kind: ":" | "/";
  /** What the prompt lists for what is typed (inspectorCompletions). */
  completions?: (typed: string) => readonly InspectorCompletion[];
  /** Typed already as it opens (a shortcut's `:symbol `). */
  initial?: string;
  /** Enter, with what is typed. */
  onSubmit: (text: string) => void;
  /** Esc, or Backspace on an empty line. */
  onCancel: () => void;
  /** The prompt lost the focus. */
  onBlur: () => void;
}) {
  const [line, setLine] = useState({
    text: initial,
    wild: -1,
    typed: initial,
  });
  const listRef = useRef<HTMLUListElement>(null);
  const shown = kind === ":" ? completions(line.typed) : [];
  useLayoutEffect(() => {
    if (line.wild < 0) return;
    listRef.current
      ?.querySelector<HTMLElement>(`[data-wild="${line.wild}"]`)
      ?.scrollIntoView?.({ block: "nearest" });
  }, [line.wild]);
  /** The completion at `wild` typed in, as Tab does. */
  const choose = (wild: number) => {
    const chosen = shown[wild]![0];
    // The one directory a path can go on in: into it, for the next
    // Tab to list what it has.
    if (shown.length === 1 && chosen.endsWith("/"))
      setLine({ text: chosen, typed: chosen, wild: -1 });
    else setLine({ ...line, wild, text: chosen });
  };
  const step = (by: 1 | -1) => {
    if (!shown.length) return;
    choose((line.wild + by + shown.length) % shown.length);
  };
  return (
    <div className="review-cmdline">
      {kind}
      <input
        className="review-cmd"
        // A Vim prompt: the page's Dictate (FieldDictation) stays off it.
        data-dictation="off"
        aria-label={kind === ":" ? "Command" : "Search"}
        // biome-ignore lint/a11y/noAutofocus: a Vim prompt takes the keys
        autoFocus
        value={line.text}
        onChange={(event) =>
          setLine({
            text: event.target.value,
            typed: event.target.value,
            wild: -1,
          })
        }
        onBlur={onBlur}
        onKeyDown={(event) => {
          event.stopPropagation();
          if (event.key === "Enter") {
            event.preventDefault();
            onSubmit(line.text);
          } else if (
            event.key === "Escape" ||
            (event.key === "Backspace" && !line.text)
          ) {
            event.preventDefault();
            onCancel();
          } else if (kind === ":" && event.key === "Tab") {
            event.preventDefault();
            step(event.shiftKey ? -1 : 1);
          } else if (
            kind === ":" &&
            (event.key === "ArrowDown" || event.key === "ArrowUp")
          ) {
            event.preventDefault();
            step(event.key === "ArrowDown" ? 1 : -1);
          }
        }}
      />
      {kind === ":" && shown.length ? (
        <ul
          ref={listRef}
          className="review-wild"
          role="listbox"
          aria-label="Commands"
          // A click picks without taking the focus from the prompt.
          onMouseDown={(event) => event.preventDefault()}
        >
          {shown.map(([name, description, usage], index) => (
            // biome-ignore lint/a11y/useKeyWithClickEvents: the prompt's Tab and arrows pick too
            <li
              key={name}
              data-wild={index}
              role="option"
              aria-selected={index === line.wild}
              className={`wild-item${index === line.wild ? " on" : ""}`}
              onClick={() => choose(index)}
            >
              <span className="wild-name">{name}</span>
              <span className="wild-usage">{usage ?? ""}</span>
              <span className="note">{description}</span>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}

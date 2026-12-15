import { useEffect, useRef, useState } from "react";
import {
  defaultShortcutBindings,
  formatShortcut,
  shortcutConflicts,
  shortcutFromEvent,
  shortcutWarning,
  validateShortcutKeys,
  type ShortcutId,
} from "../shortcutBindings";
import { SHORTCUT_CATALOG } from "../shortcutCatalog";
import {
  rebindShortcut,
  resetAllShortcuts,
  resetShortcut,
  useShortcutPreferences,
} from "../shortcutPreferences";

/*
 * Changing an action's keys from the shortcut list (`?`, `:map`): the keys
 * pressed are recorded, checked (the keys the app takes, the actions
 * already holding them, what the browser may keep) and given to the
 * action in the active preset, which the server keeps for every browser.
 */

const labels = new Map(SHORTCUT_CATALOG.map((item) => [item.id, item.label]));

/** Keys that are only modifiers: the combination is not complete yet. */
const MODIFIER_KEYS = new Set([
  "Control",
  "Alt",
  "AltGraph",
  "Meta",
  "Shift",
  "OS",
  "Hyper",
  "Super",
]);

/** What a recorded combination would do: refused, taken from others, or fine. */
export type RecordedCheck = {
  key: string;
  error: string | null;
  conflicts: ShortcutId[];
  warning: string | null;
};

/** Checks `key` for `id` against the bindings it would join. */
export function checkRecordedKey(
  id: ShortcutId,
  key: string,
  bindings: Record<ShortcutId, string[]>,
): RecordedCheck {
  let error: string | null = null;
  try {
    validateShortcutKeys(id, [key]);
  } catch (caught) {
    error = caught instanceof Error ? caught.message : String(caught);
  }
  return {
    key,
    error,
    conflicts: error ? [] : shortcutConflicts(id, [key], bindings),
    warning: error ? null : shortcutWarning([key]),
  };
}

export function ShortcutRecorder({
  id,
  label,
  onDone,
}: {
  id: ShortcutId;
  label: string;
  /** Saved, reset or cancelled: back to the list. */
  onDone: () => void;
}) {
  const { preset, platform } = useShortcutPreferences();
  const boxRef = useRef<HTMLDivElement>(null);
  const [recorded, setRecorded] = useState<RecordedCheck | null>(null);
  const [failure, setFailure] = useState("");
  useEffect(() => {
    boxRef.current?.focus({ preventScroll: true });
  }, []);
  const current = preset.bindings[id];
  const shown = (key: string) => formatShortcut(key, platform);
  const apply = (run: () => void) => {
    try {
      run();
      onDone();
    } catch (caught) {
      setFailure(caught instanceof Error ? caught.message : String(caught));
    }
  };
  const defaults = defaultShortcutBindings(preset.base)[id];
  const isDefault =
    defaults.length === current.length &&
    defaults.every((key, index) => current[index] === key);
  const usable = recorded && !recorded.error;
  return (
    <section className="shortcut-recorder" aria-label={`Keys for ${label}`}>
      <p className="shortcut-recorder-title">
        <strong>{label}</strong>
        <span className="shortcut-recorder-now">
          {current.length
            ? current.map((key) => <kbd key={key}>{shown(key)}</kbd>)
            : "Unassigned"}
        </span>
      </p>
      {/* biome-ignore lint/a11y/noNoninteractiveTabindex: it takes the keys pressed */}
      <div
        ref={boxRef}
        className="shortcut-recorder-box"
        role="textbox"
        aria-label="Press the new keys"
        tabIndex={0}
        onKeyDown={(event) => {
          event.preventDefault();
          event.stopPropagation();
          if (event.key === "Escape" && !recorded) {
            onDone();
            return;
          }
          if (MODIFIER_KEYS.has(event.key)) return;
          const key = shortcutFromEvent(event.nativeEvent, platform);
          setFailure("");
          setRecorded(
            key
              ? checkRecordedKey(id, key, preset.bindings)
              : {
                  key: "",
                  error: "That key cannot be a shortcut.",
                  conflicts: [],
                  warning: null,
                },
          );
        }}
      >
        {recorded?.key ? (
          <kbd>{shown(recorded.key)}</kbd>
        ) : (
          <span className="shortcut-recorder-hint">
            Press the new keys (Esc cancels)
          </span>
        )}
      </div>
      {recorded?.error ? (
        <p className="shortcut-recorder-error" role="alert">
          {recorded.error}
        </p>
      ) : null}
      {recorded?.conflicts.length ? (
        <p className="shortcut-recorder-error" role="alert">
          Already used by{" "}
          {recorded.conflicts
            .map((other) => `"${labels.get(other) ?? other}"`)
            .join(", ")}
          . Take it gives it to this action only.
        </p>
      ) : null}
      {recorded?.warning ? (
        <p className="shortcut-recorder-warning">{recorded.warning}</p>
      ) : null}
      {failure ? (
        <p className="shortcut-recorder-error" role="alert">
          {failure}
        </p>
      ) : null}
      <div className="shortcut-recorder-actions">
        {usable && recorded.conflicts.length ? (
          <button
            type="button"
            className="btn primary"
            onClick={() =>
              apply(() => rebindShortcut(id, [recorded.key], true))
            }
          >
            Take it
          </button>
        ) : (
          <button
            type="button"
            className="btn primary"
            disabled={!usable}
            onClick={() =>
              usable && apply(() => rebindShortcut(id, [recorded.key]))
            }
          >
            Use these keys
          </button>
        )}
        <button
          type="button"
          className="btn ghost"
          disabled={
            !usable ||
            recorded.conflicts.length > 0 ||
            current.length >= 3 ||
            current.includes(recorded.key)
          }
          title="Keep the current keys and add these (up to three)"
          onClick={() =>
            usable &&
            apply(() => rebindShortcut(id, [...current, recorded.key]))
          }
        >
          Add as another
        </button>
        <button
          type="button"
          className="btn ghost"
          disabled={isDefault}
          title={`Default: ${defaults.map(shown).join(" / ") || "Unassigned"}`}
          onClick={() => apply(() => resetShortcut(id))}
        >
          Reset
        </button>
        <button
          type="button"
          className="btn ghost"
          disabled={!current.length}
          onClick={() => apply(() => rebindShortcut(id, []))}
        >
          Unassign
        </button>
        <button type="button" className="btn ghost" onClick={onDone}>
          Cancel
        </button>
      </div>
    </section>
  );
}

/** The list's foot while changing keys: how, and every key back. */
export function ShortcutResetAll() {
  const { preferences } = useShortcutPreferences();
  const [asked, setAsked] = useState(false);
  return (
    <div className="shortcut-help-foot is-changing">
      <span>
        <kbd>Enter</kbd> or a click on a shortcut records its keys; Vim keys
        follow Vim. Changes reach every browser.
      </span>
      {!preferences.active.startsWith("custom-") ? null : asked ? (
        <span className="shortcut-reset-all">
          Every action to its default keys?{" "}
          <button
            type="button"
            className="btn danger"
            onClick={() => {
              resetAllShortcuts();
              setAsked(false);
            }}
          >
            Reset all
          </button>
          <button
            type="button"
            className="btn ghost"
            onClick={() => setAsked(false)}
          >
            Keep
          </button>
        </span>
      ) : (
        <button
          type="button"
          className="btn ghost"
          title="Back to the automatic defaults; your preset stays in Preferences"
          onClick={() => setAsked(true)}
        >
          Reset all
        </button>
      )}
    </div>
  );
}

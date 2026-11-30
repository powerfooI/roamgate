/**
 * A node's page (the Mac's, on its own origin) looks and behaves like the
 * home's page in the same browser: the appearance and behaviour
 * preferences a page keeps in its browser's storage are the home origin's,
 * read and written through a hidden frame of the home (`/node-preferences`,
 * which answers only the origins in `ROAMGATE_NODE_ORIGINS`). The
 * preferences the server keeps (shortcuts, Vim keys, wide diffs) already
 * come from the home over its socket.
 */
import {
  onLocalStorageWrite,
  roamgateLocalStorage,
  type RoamgateStorage,
} from "./browserStorage";
import { INSPECTOR_SHOWN_STORAGE_KEY } from "./inspectorShown";
import { LAYOUT_PREFERENCES_STORAGE_KEY } from "./layoutPreferences";
import { MOBILE_CONTROLS_PLACEMENT_STORAGE_KEY } from "./mobileControlsPlacement";
import {
  MOBILE_TERMINAL_SHORTCUTS_STORAGE_KEY,
  MOBILE_TERMINAL_SIDE_SHORTCUTS_STORAGE_KEY,
} from "./mobileTerminalShortcuts";
import { PANE_JUMP_SCOPE_STORAGE_KEY } from "./paneJumpScope";
import { PREFS_KEY as REVIEW_PREFS_KEY } from "./reviewPrefs";
import { TERMINAL_INPUT_MODE_STORAGE_KEY } from "./terminalInputMode";
import { TERMINAL_OPTION_AS_META_STORAGE_KEY } from "./terminalOptionKey";
import {
  CUSTOM_TERMINAL_THEMES_STORAGE_KEY,
  TERMINAL_THEME_SELECTION_STORAGE_KEY,
} from "./terminalThemes";

/** The preferences a node's page takes from its home's page. */
export const HOME_PREFERENCE_KEYS: readonly string[] = [
  // Appearance (App.tsx).
  "theme",
  "accentColor",
  "uiScale",
  "blackBackground",
  "zenMode",
  "terminalFontScale",
  "terminalFontFamily",
  TERMINAL_THEME_SELECTION_STORAGE_KEY,
  CUSTOM_TERMINAL_THEMES_STORAGE_KEY,
  "sidebarWidth",
  "annotationPanelMode",
  "assistantPanelMode",
  LAYOUT_PREFERENCES_STORAGE_KEY,
  INSPECTOR_SHOWN_STORAGE_KEY,
  MOBILE_CONTROLS_PLACEMENT_STORAGE_KEY,
  MOBILE_TERMINAL_SHORTCUTS_STORAGE_KEY,
  MOBILE_TERMINAL_SIDE_SHORTCUTS_STORAGE_KEY,
  // Behaviour.
  "terminalSubmitKeys.v1",
  TERMINAL_OPTION_AS_META_STORAGE_KEY,
  TERMINAL_INPUT_MODE_STORAGE_KEY,
  PANE_JUMP_SCOPE_STORAGE_KEY,
  REVIEW_PREFS_KEY,
  "speechPreferences",
  "voiceOutput",
];

/** The home frame's path. */
export const HOME_PREFERENCES_PATH = "/node-preferences";

const PREFIX = "roamgate:";

export type HomePreferenceMessage =
  | { roamgate: "node-preferences"; type: "read"; keys: string[] }
  | {
      roamgate: "node-preferences";
      type: "values" | "write";
      values: Record<string, string | null>;
    };

export function isHomePreferenceMessage(
  data: unknown,
): data is HomePreferenceMessage {
  if (!data || typeof data !== "object") return false;
  const message = data as Record<string, unknown>;
  if (message.roamgate !== "node-preferences") return false;
  if (message.type === "read") return Array.isArray(message.keys);
  if (message.type !== "values" && message.type !== "write") return false;
  const values = message.values;
  if (!values || typeof values !== "object" || Array.isArray(values))
    return false;
  return Object.values(values).every(
    (value) => value === null || typeof value === "string",
  );
}

export interface HomePreferencesDeps {
  storage?: RoamgateStorage;
  /** Posts to the home frame (its origin checked by the browser). */
  post: (message: HomePreferenceMessage) => void;
  /** Tells this page's listeners a preference changed. */
  notify: (key: string, value: string | null) => void;
  onWrite?: typeof onLocalStorageWrite;
  keys?: readonly string[];
}

/**
 * The page's side of the mirror: `ready` asks the home frame for the
 * preferences, `receive` applies what it answers (or pushes later), and
 * this page's own writes of those preferences go to the home.
 */
export function homePreferencesMirror(deps: HomePreferencesDeps) {
  const storage = deps.storage ?? roamgateLocalStorage;
  const keys = new Set(deps.keys ?? HOME_PREFERENCE_KEYS);
  let applying = false;
  const stopWrites = (deps.onWrite ?? onLocalStorageWrite)((key, value) => {
    if (applying || !keys.has(key)) return;
    deps.post({
      roamgate: "node-preferences",
      type: "write",
      values: { [key]: value },
    });
  });
  return {
    ready() {
      deps.post({
        roamgate: "node-preferences",
        type: "read",
        keys: [...keys],
      });
    },
    receive(data: unknown) {
      if (!isHomePreferenceMessage(data) || data.type !== "values") return;
      for (const [key, value] of Object.entries(data.values)) {
        if (!keys.has(key) || storage.getItem(key) === value) continue;
        applying = true;
        try {
          if (value === null) storage.removeItem(key);
          else storage.setItem(key, value);
        } catch {
          continue;
        } finally {
          applying = false;
        }
        deps.notify(key, value);
      }
    },
    stop: stopWrites,
  };
}

/**
 * Starts the mirror on a node's page at the home's site: a hidden frame of
 * the home answers with its preferences, which this page applies at once
 * (its `storage` listeners see them as another tab's writes).
 */
export function startHomePreferences(home: string): () => void {
  if (typeof document === "undefined") return () => {};
  const frame = document.createElement("iframe");
  frame.hidden = true;
  frame.setAttribute("aria-hidden", "true");
  frame.tabIndex = -1;
  frame.src = `${home}${HOME_PREFERENCES_PATH}`;
  const mirror = homePreferencesMirror({
    post: (message) => frame.contentWindow?.postMessage(message, home),
    notify: (key, value) => {
      try {
        window.dispatchEvent(
          new StorageEvent("storage", {
            key: PREFIX + key,
            newValue: value,
            storageArea: globalThis.localStorage,
          }),
        );
      } catch {
        /* A browser without StorageEvent init: applied at the next load. */
      }
    },
  });
  const onMessage = (event: MessageEvent) => {
    if (event.origin !== home || event.source !== frame.contentWindow) return;
    mirror.receive(event.data);
  };
  window.addEventListener("message", onMessage);
  frame.addEventListener("load", () => mirror.ready());
  document.body.appendChild(frame);
  return () => {
    mirror.stop();
    window.removeEventListener("message", onMessage);
    frame.remove();
  };
}

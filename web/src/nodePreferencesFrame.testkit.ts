import { readFileSync } from "node:fs";
import { join } from "node:path";

/** A Storage in memory. */
export function memoryStorage(initial: Record<string, string> = {}): Storage {
  const values = new Map(Object.entries(initial));
  return {
    get length() {
      return values.size;
    },
    key(index) {
      return [...values.keys()][index] ?? null;
    },
    getItem(key) {
      return values.get(key) ?? null;
    },
    setItem(key, value) {
      values.set(key, value);
    },
    removeItem(key) {
      values.delete(key);
    },
    clear() {
      values.clear();
    },
  };
}

const SCRIPT = readFileSync(
  join(
    import.meta.dir,
    "../../crates/roamgate-http/src/node_preferences_frame.js",
  ),
  "utf8",
);

type Handler = (event: Record<string, unknown>) => void;

/**
 * The home's frame script (the one the server serves) running on `storage`,
 * the home origin's: `deliver` is a message from its parent, `answer` gets
 * what it posts to its parent, and `otherTab` is another tab's write of the
 * home's storage.
 */
export function homeFrame(
  storage: Storage,
  origins: string[],
  answer: (message: unknown, origin: string) => void,
) {
  const handlers = new Map<string, Handler[]>();
  const parent = { postMessage: answer };
  new Function(
    "localStorage",
    "addEventListener",
    "parent",
    "indexedDB",
    SCRIPT.split("__ORIGINS__").join(JSON.stringify(origins)),
  )(
    storage,
    (type: string, handler: Handler) =>
      handlers.set(type, [...(handlers.get(type) ?? []), handler]),
    parent,
    undefined,
  );
  const fire = (type: string, event: Record<string, unknown>) => {
    for (const handler of handlers.get(type) ?? []) handler(event);
  };
  return {
    deliver(data: unknown, origin: string, source: unknown = parent) {
      fire("message", { data, origin, source });
    },
    otherTab(key: string, value: string | null) {
      if (value === null) storage.removeItem(key);
      else storage.setItem(key, value);
      fire("storage", { key, newValue: value, storageArea: storage });
    },
  };
}

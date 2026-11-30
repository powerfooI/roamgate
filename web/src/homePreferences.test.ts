import { expect, test } from "bun:test";
import { roamgateStorage } from "./browserStorage";
import {
  HOME_PREFERENCE_KEYS,
  type HomePreferenceMessage,
  homePreferencesMirror,
} from "./homePreferences";

function memoryStorage(initial: Record<string, string> = {}): Storage {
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

function setup(initial: Record<string, string> = {}) {
  const storage = roamgateStorage(memoryStorage(initial));
  const posted: HomePreferenceMessage[] = [];
  const notified: Array<[string, string | null]> = [];
  let writeListener: ((key: string, value: string | null) => void) | null =
    null;
  const mirror = homePreferencesMirror({
    storage,
    post: (message) => posted.push(message),
    notify: (key, value) => notified.push([key, value]),
    onWrite: (listener) => {
      writeListener = listener;
      return () => {
        writeListener = null;
      };
    },
  });
  // What the page's own writes go through (roamgateLocalStorage).
  const write = (key: string, value: string | null) => {
    if (value === null) storage.removeItem(key);
    else storage.setItem(key, value);
    writeListener?.(key, value);
  };
  return { storage, posted, notified, mirror, write };
}

test("asks the home for the appearance and behaviour preferences", () => {
  const { posted, mirror } = setup();
  mirror.ready();
  expect(posted).toEqual([
    {
      roamgate: "node-preferences",
      type: "read",
      keys: [...HOME_PREFERENCE_KEYS],
    },
  ]);
  expect(HOME_PREFERENCE_KEYS).toContain("theme");
  expect(HOME_PREFERENCE_KEYS).toContain("terminalThemeSelection.v1");
});

test("takes the home's values over its own and tells the page, without echoing them back", () => {
  const { storage, posted, notified, mirror } = setup({
    "roamgate:theme": "light",
    "roamgate:uiScale": "1",
  });
  mirror.receive({
    roamgate: "node-preferences",
    type: "values",
    values: { theme: "dark", uiScale: "1", accentColor: null, other: "x" },
  });
  expect(storage.getItem("theme")).toBe("dark");
  expect(storage.getItem("other")).toBeNull();
  // Unchanged and unknown keys say nothing.
  expect(notified).toEqual([["theme", "dark"]]);
  expect(posted).toEqual([]);
});

test("a preference the home removed is removed here", () => {
  const { storage, notified, mirror } = setup({ "roamgate:zenMode": "on" });
  mirror.receive({
    roamgate: "node-preferences",
    type: "values",
    values: { zenMode: null },
  });
  expect(storage.getItem("zenMode")).toBeNull();
  expect(notified).toEqual([["zenMode", null]]);
});

test("the page's own changes of a preference go to the home, others stay here", () => {
  const { posted, write } = setup();
  write("theme", "dark");
  write("connectionPaused", "true");
  expect(posted).toEqual([
    { roamgate: "node-preferences", type: "write", values: { theme: "dark" } },
  ]);
});

test("ignores anything that is not the home frame's answer", () => {
  const { storage, mirror } = setup();
  for (const data of [
    null,
    "theme",
    { roamgate: "other", type: "values", values: { theme: "dark" } },
    { roamgate: "node-preferences", type: "values", values: { theme: 3 } },
    { roamgate: "node-preferences", type: "write", values: { theme: "dark" } },
  ])
    mirror.receive(data);
  expect(storage.getItem("theme")).toBeNull();
});

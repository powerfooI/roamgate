import { expect, test } from "bun:test";
import { forgetLastReview } from "./reviewOpen";
import { readReviewMemory, writeReviewMemory } from "./reviewPins";

/** A browser's localStorage, in memory. */
function memoryStorage(): Storage {
  const items = new Map<string, string>();
  return {
    get length() {
      return items.size;
    },
    key: (index) => [...items.keys()][index] ?? null,
    getItem: (key) => items.get(key) ?? null,
    setItem: (key, value) => void items.set(key, String(value)),
    removeItem: (key) => void items.delete(key),
    clear: () => items.clear(),
  };
}

test("a review whose folder is gone is forgotten as Option+R's last one, in every workspace, the others kept", () => {
  const was = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  Object.defineProperty(globalThis, "localStorage", {
    value: memoryStorage(),
    configurable: true,
  });
  try {
    const key = "roamgate.review.last";
    writeReviewMemory(key, {
      "local\nw1": "gone",
      "local\nw2": "kept",
      "local\nw3": "gone",
    });
    forgetLastReview("gone");
    expect(readReviewMemory(key)).toEqual({ "local\nw2": "kept" });
    forgetLastReview("unknown");
    expect(readReviewMemory(key)).toEqual({ "local\nw2": "kept" });
  } finally {
    if (was) Object.defineProperty(globalThis, "localStorage", was);
    else delete (globalThis as { localStorage?: Storage }).localStorage;
  }
});

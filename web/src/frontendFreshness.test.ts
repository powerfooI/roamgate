import { afterEach, expect, test, jest } from "bun:test";
import { Window as BrowserWindow, Event as BrowserEvent } from "happy-dom";
import { entryScript, startFrontendFreshness } from "./frontendFreshness";
import { reviewDialogRole } from "./reviewDialog";

test("the entry script is the hashed index chunk", () => {
  expect(
    entryScript(
      '<script type="module" crossorigin src="/assets/index-WHsScV4q.js"></script>',
    ),
  ).toBe("/assets/index-WHsScV4q.js");
  expect(entryScript("http://host:8787/assets/index-a_b-C.js")).toBe(
    "/assets/index-a_b-C.js",
  );
  // Vite's development page has none.
  expect(entryScript('<script type="module" src="/src/main.tsx">')).toBeNull();
});

import {
  activateTerminalComposerDraftScope,
  beginTerminalComposerUpload,
  finishTerminalComposerUpload,
  terminalComposerDraftKey,
  writeTerminalComposerDraft,
} from "./terminalComposer";

const globalsUsed = [
  "document",
  "HTMLElement",
  "Element",
  "HTMLInputElement",
  "HTMLTextAreaElement",
] as const;
const saved = globalsUsed.map((key) =>
  Object.getOwnPropertyDescriptor(globalThis, key),
);
let stops: Array<() => void> = [];

afterEach(() => {
  for (const stop of stops) stop();
  stops = [];
  globalsUsed.forEach((key, index) => {
    const descriptor = saved[index];
    if (descriptor) Object.defineProperty(globalThis, key, descriptor);
    else Reflect.deleteProperty(globalThis, key);
  });
});

function page(
  entry: string | null,
  options: {
    voiceCall?: () => "none" | "safe" | "busy";
    trace?: (line: string) => void;
    resumeCompanion?: () => void;
  } = {},
) {
  const browser = new BrowserWindow({ url: "http://localhost:8787/" });
  for (const key of globalsUsed)
    Object.defineProperty(globalThis, key, {
      configurable: true,
      writable: true,
      value: key === "document" ? browser.document : browser[key],
    });
  if (entry) {
    const script = browser.document.createElement("script");
    script.type = "module";
    script.setAttribute("src", entry);
    browser.document.head.appendChild(script);
  }
  const box = browser.document.createElement("textarea");
  browser.document.body.appendChild(box);
  let served = entry ?? "";
  let connected = () => {};
  let reloads = 0;
  stops.push(
    startFrontendFreshness({
      onConnected: (callback) => {
        connected = callback;
        return () => {};
      },
      fetchIndex: async () =>
        `<script type="module" crossorigin src="${served}"></script>`,
      reload: () => {
        reloads += 1;
      },
      trace: () => {},
      ...options,
    }),
  );
  const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
  return {
    box,
    serve(next: string) {
      served = next;
    },
    async reconnect() {
      connected();
      await settle();
      await settle();
    },
    reloads: () => reloads,
    settle,
  };
}

test("a reconnect to a server with another build reloads the page", async () => {
  const tab = page("/assets/index-old.js");
  await tab.reconnect();
  expect(tab.reloads()).toBe(0);

  tab.serve("/assets/index-new.js");
  await tab.reconnect();
  expect(tab.reloads()).toBe(1);
});

test("unsent text delays the reload after blur until cleared", async () => {
  const tab = page("/assets/index-old.js");
  tab.box.value = "half a sentence";
  tab.box.dispatchEvent(new BrowserEvent("input", { bubbles: true }));
  tab.box.focus();
  tab.serve("/assets/index-new.js");
  await tab.reconnect();
  expect(tab.reloads()).toBe(0);

  tab.box.blur();
  await tab.settle();
  expect(tab.reloads()).toBe(0);
  tab.box.value = "";
  tab.box.dispatchEvent(new BrowserEvent("input", { bubbles: true }));
  await tab.settle();
  expect(tab.reloads()).toBe(1);
});

test("a development page without a hashed entry never reloads", async () => {
  const tab = page(null);
  tab.serve("/assets/index-new.js");
  await tab.reconnect();
  expect(tab.reloads()).toBe(0);
});

test("an unfocused API key survives a stale build until its dialog closes", async () => {
  const tab = page("/assets/index-old.js");
  const dialog = document.createElement("section");
  dialog.setAttribute("role", "dialog");
  const key = document.createElement("input");
  key.type = "password";
  key.value = "unsaved-key";
  dialog.append(key);
  document.body.append(dialog);
  fire(key, "input");
  tab.serve("/assets/index-new.js");
  await tab.reconnect();
  key.focus();
  key.blur();
  await tab.settle();
  expect(tab.reloads()).toBe(0);
  dialog.remove();
  jest.useFakeTimers();
  try {
    tab.box.dispatchEvent(new BrowserEvent("input", { bubbles: true }));
    jest.advanceTimersByTime(1);
    expect(tab.reloads()).toBe(1);
  } finally {
    jest.useRealTimers();
  }
});

test("a pinned review kept hidden does not hold back a reload", async () => {
  const tab = page("/assets/index-old.js");
  const review = document.createElement("div");
  const show = (hidden: boolean) => {
    review.hidden = hidden;
    const role = reviewDialogRole(hidden);
    if (role) review.setAttribute("role", role);
    else review.removeAttribute("role");
  };
  show(false);
  document.body.append(review);
  tab.serve("/assets/index-new.js");
  await tab.reconnect();
  // Shown: the review may hold unsaved work.
  expect(tab.reloads()).toBe(0);
  show(true);
  tab.box.dispatchEvent(new BrowserEvent("input", { bubbles: true }));
  await tab.settle();
  expect(tab.reloads()).toBe(1);
});

test("pending uploads delay a reload even with an empty composer", async () => {
  const tab = page("/assets/index-old.js");
  activateTerminalComposerDraftScope("freshness", 1);
  const key = terminalComposerDraftKey("freshness", 1, "pane");
  expect(beginTerminalComposerUpload(key)).toBe(true);
  jest.useFakeTimers();
  try {
    tab.serve("/assets/index-new.js");
    // reconnect settles with zero-delay timers, so drive those explicitly.
    const reconnect = tab.reconnect();
    await Promise.resolve();
    jest.advanceTimersByTime(1);
    await Promise.resolve();
    jest.advanceTimersByTime(1);
    await reconnect;
    expect(tab.reloads()).toBe(0);
    finishTerminalComposerUpload(key);
    jest.advanceTimersByTime(1000);
    expect(tab.reloads()).toBe(1);
  } finally {
    finishTerminalComposerUpload(key);
    jest.useRealTimers();
  }
});

test("a memory-only draft holds the reload even with its composer closed", async () => {
  const tab = page("/assets/index-old.js");
  activateTerminalComposerDraftScope("freshness", 1);
  const key = terminalComposerDraftKey("freshness", 1, "unmounted");
  writeTerminalComposerDraft(key, "still in memory");
  try {
    tab.serve("/assets/index-new.js");
    await tab.reconnect();
    expect(frontendFreshnessNotice()).toBe("unsaved text");
    expect(tab.reloads()).toBe(0);
    writeTerminalComposerDraft(key, "");
    tab.box.dispatchEvent(new BrowserEvent("focusout", { bubbles: true }));
    await tab.settle();
    expect(tab.reloads()).toBe(1);
  } finally {
    writeTerminalComposerDraft(key, "");
  }
});

test("cleanup prevents an in-flight check from reloading", async () => {
  page("/assets/index-old.js");
  for (const stop of stops.splice(0)) stop();
  let connect = () => {};
  let resolve!: (html: string) => void;
  let reloads = 0;
  const stop = startFrontendFreshness({
    onConnected: (callback) => {
      connect = callback;
      return () => {};
    },
    fetchIndex: () =>
      new Promise<string>((done) => {
        resolve = done;
      }),
    reload: () => {
      reloads++;
    },
  });
  connect();
  stop();
  resolve('<script src="/assets/index-new.js"></script>');
  await Promise.resolve();
  expect(reloads).toBe(0);
});

test("a page in a voice call reloads between turns only, and says why it waits", async () => {
  jest.useFakeTimers();
  try {
    let phase: "none" | "safe" | "busy" = "busy";
    const trace: string[] = [];
    const tab = page("/assets/index-old.js", {
      voiceCall: () => phase,
      trace: (line) => trace.push(line),
    });
    tab.serve("/assets/index-new.js");
    connectedNow(tab);
    await flushAll();
    expect(tab.reloads()).toBe(0);
    expect(trace).toEqual([
      "a newer build is available: the reload waits for a pause in the voice call",
    ]);
    jest.advanceTimersByTime(5000);
    expect(tab.reloads()).toBe(0);
    phase = "safe";
    jest.advanceTimersByTime(1000);
    expect(tab.reloads()).toBe(1);
    expect(trace[trace.length - 1]).toBe(
      "a newer build is available: reloading between turns",
    );
  } finally {
    jest.useRealTimers();
  }
});

test("a call with the companion goes on after a newer build's reload", () => {
  const kept = new Map<string, string>([
    [
      "roamgate.voiceCallReload",
      JSON.stringify({
        connectionId: "@companion",
        paneId: "@companion",
        at: Date.now(),
      }),
    ],
  ]);
  const saved = Object.getOwnPropertyDescriptor(globalThis, "sessionStorage");
  Object.defineProperty(globalThis, "sessionStorage", {
    configurable: true,
    value: {
      getItem: (key: string) => kept.get(key) ?? null,
      setItem: (key: string, value: string) => kept.set(key, value),
      removeItem: (key: string) => kept.delete(key),
    },
  });
  try {
    const trace: string[] = [];
    let resumed = 0;
    page("/assets/index-new.js", {
      trace: (line) => trace.push(line),
      resumeCompanion: () => {
        resumed += 1;
      },
    });
    expect(resumed).toBe(1);
    expect(trace).toEqual([
      "a newer build: the call with the companion goes on",
    ]);
  } finally {
    if (saved) Object.defineProperty(globalThis, "sessionStorage", saved);
    else Reflect.deleteProperty(globalThis, "sessionStorage");
  }
});

function connectedNow(tab: ReturnType<typeof page>) {
  void tab.reconnect();
}

async function flushAll() {
  for (let i = 0; i < 20; i += 1) await Promise.resolve();
}

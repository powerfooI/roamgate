import { bridge } from "./api";
import { isCompanionVoice } from "./companionCall";
import { callCompanion } from "./companionCallOpen";
import { terminalComposerBusy } from "./terminalComposer";
import {
  rememberCallForReload,
  takeCallAfterReload,
  voiceCallReloadState,
} from "./voiceCallReload";
import { voiceTrace } from "./voiceChat";
import { handOffVoice } from "./voiceRoute";

/** The hashed entry script an index page loads, e.g. `/assets/index-Ab12.js`. */
export function entryScript(html: string): string | null {
  return /\/assets\/index-[\w-]+\.js/.exec(html)?.[0] ?? null;
}

type FreshnessOptions = {
  /** Calls back each time the bridge connects; returns an unsubscribe. */
  onConnected?: (callback: () => void) => () => void;
  /** The index page the server serves now. */
  fetchIndex?: () => Promise<string | null>;
  reload?: () => void;
  /** The page's voice call: a reload waits for a moment between turns. */
  voiceCall?: () => "none" | "safe" | "busy";
  trace?: (line: string) => void;
  /** Starts a call with the companion again (companionCallOpen.ts). */
  resumeCompanion?: () => void;
};

/**
 * Why the reload waits: "wait" for a moment that comes by itself, "idle"
 * for the user to leave the page alone IDLE_RELOAD_MS (or hide it), "ask"
 * for the user only (the notice's button), as a reload would lose text.
 */
export type ReloadHold = { reason: string; until: "wait" | "idle" | "ask" };

/** What holds a reload back now; null: reload. */
export function reloadHold(situation: ReloadSituation): ReloadHold | null {
  if (situation.sending) return { reason: "sending to finish", until: "wait" };
  if (situation.unsaved) return { reason: "unsaved text", until: "ask" };
  if (situation.typing) return { reason: "a pause in typing", until: "wait" };
  if (situation.dialog) return { reason: "the dialog to close", until: "idle" };
  return null;
}

let notice: string | null = null;
const listeners = new Set<() => void>();
let reloadNow: (() => void) | null = null;
let checkNow: (() => void) | null = null;
let snoozeNotice: (() => void) | null = null;

function publish(next: string | null) {
  if (notice === next) return;
  notice = next;
  for (const listener of listeners) listener();
}

export function frontendFreshnessNotice(): string | null {
  return notice;
}

export function subscribeFrontendFreshness(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** The notice's button: reload now, whatever waits. */
export function reloadForNewerBuild() {
  reloadNow?.();
}

export function dismissFrontendFreshnessNotice() {
  snoozeNotice?.();
}

export function checkFrontendFreshness() {
  checkNow?.();
}

async function fetchServedIndex() {
  const response = await fetch("/", {
    cache: "no-store",
    credentials: "same-origin",
  });
  return response.ok ? response.text() : null;
}

/**
 * Why a reload would lose something now, or null. Blurring a field does
 * not save its contents.
 */
function writing(): string | null {
  if (terminalComposerBusy()) return "the composer is sending";
  if (document.querySelector('[role="dialog"], [role="alertdialog"]'))
    return "a dialog is open";
  const field = [
    ...document.querySelectorAll("input, textarea, [contenteditable]"),
  ].some((field) => {
    if (!typed.has(field) || field.closest("[data-composer-draft]"))
      return false;
    if (
      field instanceof HTMLInputElement ||
      field instanceof HTMLTextAreaElement
    ) {
      if (field.disabled || field.readOnly) return false;
      if (field instanceof HTMLInputElement && NOT_TEXT.test(field.type))
        return false;
      return field.value !== "";
    }
    return (
      field.getAttribute("contenteditable") !== "false" && !!editableText(field)
    );
  });
  return field ? "a field holds text" : null;
}

/** The field an event is about: the editor around its target. */
function fieldOf(target: EventTarget | null): Element | null {
  if (!(target instanceof Element)) return null;
  return target.closest(
    'input, textarea, [contenteditable]:not([contenteditable="false"])',
  );
}

type FreshnessOptions = {
  /** Calls back each time the bridge connects; returns an unsubscribe. */
  onConnected?: (callback: () => void) => () => void;
  /** The index page the server serves now. */
  fetchIndex?: () => Promise<string | null>;
  reload?: () => void;
  now?: () => number;
};

/**
 * Reloads the page when the server now serves another frontend build. Without
 * it an open page keeps running the old code against the new server after an
 * upgrade made outside this page (another browser, a package manager, a
 * development deploy that keeps the version). Checked when the bridge
 * reconnects (a restart drops it), when the page comes back to the
 * foreground (a phone reopening its installed app restores the page without
 * reloading it). A field holding unsent text delays the reload until it is
 * emptied or saved. Uploads and submissions must also finish first. A page
 * in a voice call reloads between turns only, and the call goes on in the
 * reloaded page (voiceCallReload.ts).
 */
export function startFrontendFreshness({
  onConnected = (callback) =>
    bridge.onStatus((status) => {
      if (status === "connected") callback();
    }),
  fetchIndex = fetchServedIndex,
  reload = () => window.location.reload(),
  voiceCall = voiceCallReloadState,
  trace = voiceTrace,
  resumeCompanion = callCompanion,
}: FreshnessOptions = {}): () => void {
  // A call cut by the last reload goes on, once its pane shows.
  const back = takeCallAfterReload();
  if (back && isCompanionVoice(back)) {
    // A call with the companion belongs to no pane: it starts again.
    trace("a newer build: the call with the companion goes on");
    resumeCompanion();
  } else if (back) {
    trace(`a newer build: the voice call goes on in ${back.paneId}`);
    handOffVoice({ ...back, message: null });
  }
  const running = entryScript(
    document.querySelector<HTMLScriptElement>(
      'script[type="module"][src*="/assets/index-"]',
    )?.src ?? "",
  );
  // A development server (Vite) has no hashed entry: nothing to compare.
  if (!running) return () => {};
  let checking = false;
  let staleSince: number | null = null;
  let reloading = false;
  let disposed = false;
  let retry: ReturnType<typeof setInterval> | undefined;
  let waitingFor: string | null = null;
  const reloadWhenFree = () => {
    if (disposed || reloading) return;
    const call = voiceCall();
    const reason = call === "busy" ? "a pause in the voice call" : writing();
    if (reason) {
      if (reason !== waitingFor)
        trace(`a newer build is available: the reload waits for ${reason}`);
      waitingFor = reason;
      stale = true;
      retry ??= setInterval(reloadWhenFree, 1000);
      return;
    }
    clearInterval(retry);
    reloading = true;
    if (call === "safe") {
      rememberCallForReload();
      trace("a newer build is available: reloading between turns");
    } else trace("a newer build is available: reloading");
    reload();
  };

  const reloadWhenFree = () => {
    if (disposed || reloading || staleSince === null) return;
    const hold = reloadHold(situation());
    if (!hold) {
      doReload();
      return;
    }
    const idle =
      document.visibilityState === "hidden" ||
      now() - lastActive >= IDLE_RELOAD_MS;
    if (hold.until === "idle" && idle) {
      doReload();
      return;
    }
    publish(
      now() >= snoozedUntil &&
        (hold.until !== "wait" || now() - staleSince >= NOTICE_AFTER_MS)
        ? hold.reason
        : null,
    );
    retry ??= setInterval(reloadWhenFree, 1000);
  };

  const onActive = () => {
    lastActive = now();
  };
  const onWritingEnds = () => {
    if (staleSince !== null) setTimeout(reloadWhenFree, 0);
  };
  const onEdit = (event: Event) => {
    onActive();
    const field = fieldOf(event.target);
    if (field) typed.add(field);
    if (event.type === "keydown") lastKey = lastActive;
    else onWritingEnds();
  };
  const events = Object.entries({
    keydown: onEdit,
    input: onEdit,
    paste: onEdit,
    pointerdown: onActive,
    wheel: onActive,
    focusout: onWritingEnds,
  });
  for (const [event, handler] of events)
    document.addEventListener(event, handler, { capture: true, passive: true });

  const check = async () => {
    if (disposed || checking || reloading) return;
    checking = true;
    try {
      const html = await fetchIndex();
      const served = html ? entryScript(html) : null;
      if (disposed) return;
      if (served && served !== running) {
        staleSince ??= now();
        reloadWhenFree();
      }
    } catch {
      // Unreachable for now: the next reconnect checks again.
    } finally {
      checking = false;
    }
  };
  const offConnected = onConnected(() => void check());
  const onVisible = () => {
    if (document.visibilityState === "visible") void check();
    // Hidden, nobody looks at a dialog any more.
    else if (staleSince !== null) reloadWhenFree();
  };
  document.addEventListener("visibilitychange", onVisible);
  const poll = setInterval(() => void check(), POLL_MS);
  reloadNow = doReload;
  checkNow = check;
  snoozeNotice = () => {
    snoozedUntil = now() + 10 * 60_000;
    publish(null);
  };
  return () => {
    disposed = true;
    clearInterval(retry);
    clearInterval(poll);
    reloadNow = null;
    checkNow = null;
    snoozeNotice = null;
    publish(null);
    offConnected();
    document.removeEventListener("visibilitychange", onVisible);
    for (const [event, handler] of events)
      document.removeEventListener(event, handler, true);
  };
}

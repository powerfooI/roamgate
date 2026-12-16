/**
 * A node's page (the Mac's, on its own origin) starts with what the home's
 * page kept in this browser: once, on its first visit, it takes every key
 * of the home origin's storage and the entries of its databases through a
 * hidden frame of the home (`/node-preferences`, which only
 * `ROAMGATE_NODE_ORIGINS` may frame and which answers only them), keeping
 * what it set itself; settings offer to copy again, the home's values then
 * replacing its own. The preferences of `HOME_PREFERENCE_KEYS` are not
 * copied: the page follows the home's live (homePreferences.ts).
 */
import { roamgateLocalStorage, type RoamgateStorage } from "./browserStorage";
import { HOME_PREFERENCE_KEYS, HOME_PREFERENCES_PATH } from "./homePreferences";

/** This origin's record of the copy: when, and what it took. */
export const HOME_COPY_KEY = "homeCopy.v1";

/** The keys never copied, and why. */
export const NOT_COPIED: Readonly<Record<string, string>> = {
  [HOME_COPY_KEY]: "this page's own record of the copy",
  taskNotificationTransport:
    "whether this origin's service worker holds a Web Push subscription",
  debugLatency: "a devtools switch of one origin",
  "roamgate.androidApp": "the Android app's launch note, kept on the home",
  terminalComposerLogout:
    "the home page's logout marker: copied, it would clear this page's terminal drafts",
  "connectionStorageLegacyMigration:v1": "this origin's own migration marker",
  "keyboardShortcuts.pending.v1":
    "a shortcut change the home page has still to send its server",
  "keyboardShortcuts.serverSeen.v1":
    "what the home page last heard from its server",
  "vimKeys.pending": "a change the home page has still to send its server",
  "wideDiffs.pending": "a change the home page has still to send its server",
};

const LIVE = new Set(HOME_PREFERENCE_KEYS);

/** Why a key is not copied, or null when it is. */
export function notCopiedReason(key: string): string | null {
  if (LIVE.has(key)) return "shared live with the home page";
  return NOT_COPIED[key] ?? null;
}

/** The databases the page keeps (name: store), as they create them. */
export const COPIED_DATABASES: Readonly<Record<string, string>> = {
  "roamgate-draft-images": "images",
  "roamgate-agent-history": "histories",
  "roamgate-review-list": "lists",
};

export type HomeExport = {
  values: Record<string, string>;
  databases: Record<string, Array<[IDBValidKey, unknown]>>;
};

export type HomeCopyReport = {
  at: number;
  /** Taken: this page had no value. */
  copied: string[];
  /** Objects whose entries this page lacked were added to its own. */
  merged: string[];
  /** This page's own value kept (an automatic copy only). */
  kept: string[];
  /** The home's value replaced this page's (a copy asked for again). */
  replaced: string[];
  /** Not copied: key and reason. */
  skipped: Array<[string, string]>;
  /** Database entries taken, by database. */
  databases: Record<string, number>;
};

function plainObject(raw: string): Record<string, unknown> | null {
  try {
    const value = JSON.parse(raw) as unknown;
    return value && typeof value === "object" && !Array.isArray(value)
      ? (value as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

export function isHomeExport(data: unknown): data is HomeExport {
  if (!data || typeof data !== "object") return false;
  const { values, databases } = data as Record<string, unknown>;
  if (!values || typeof values !== "object" || Array.isArray(values))
    return false;
  if (!Object.values(values).every((value) => typeof value === "string"))
    return false;
  if (!databases || typeof databases !== "object" || Array.isArray(databases))
    return false;
  return Object.values(databases).every(
    (entries) =>
      Array.isArray(entries) &&
      entries.every((entry) => Array.isArray(entry) && entry.length === 2),
  );
}

/**
 * Applies the home's keys to `storage`: a key this page has no value for is
 * taken; with `replace` the home's value wins; otherwise this page keeps
 * its own, an object gaining the entries it lacks.
 */
export function applyHomeValues(
  storage: Pick<RoamgateStorage, "getItem" | "setItem">,
  values: Record<string, string>,
  replace: boolean,
): Omit<HomeCopyReport, "at" | "databases"> {
  const report = {
    copied: [] as string[],
    merged: [] as string[],
    kept: [] as string[],
    replaced: [] as string[],
    skipped: [] as Array<[string, string]>,
  };
  for (const [key, value] of Object.entries(values)) {
    const reason = notCopiedReason(key);
    if (reason) {
      report.skipped.push([key, reason]);
      continue;
    }
    const own = storage.getItem(key);
    if (own === value) continue;
    let next = value;
    let list = report.copied;
    if (own !== null && replace) list = report.replaced;
    else if (own !== null) {
      const mine = plainObject(own);
      const theirs = plainObject(value);
      const missing =
        mine && theirs
          ? Object.keys(theirs).filter((entry) => !(entry in mine))
          : [];
      if (!mine || !theirs || !missing.length) {
        report.kept.push(key);
        continue;
      }
      for (const entry of missing) mine[entry] = theirs[entry];
      next = JSON.stringify(mine);
      list = report.merged;
    }
    try {
      storage.setItem(key, next);
      list.push(key);
    } catch {
      report.skipped.push([key, "this browser's storage is full"]);
    }
  }
  return report;
}

/** Puts the home's entries in this origin's database (absent ones only, unless `replace`). */
function copyDatabase(
  name: string,
  entries: Array<[IDBValidKey, unknown]>,
  replace: boolean,
): Promise<number> {
  const storeName = COPIED_DATABASES[name];
  if (!storeName || !entries.length || typeof indexedDB === "undefined")
    return Promise.resolve(0);
  return new Promise((resolve) => {
    try {
      const request = indexedDB.open(name, 1);
      request.onupgradeneeded = () =>
        request.result.createObjectStore(storeName);
      request.onerror = () => resolve(0);
      request.onblocked = () => resolve(0);
      request.onsuccess = () => {
        try {
          const transaction = request.result.transaction(
            storeName,
            "readwrite",
          );
          const store = transaction.objectStore(storeName);
          let copied = 0;
          for (const [key, value] of entries) {
            if (replace) {
              store.put(value, key);
              copied++;
              continue;
            }
            const found = store.getKey(key);
            found.onsuccess = () => {
              if (found.result !== undefined) return;
              store.put(value, key);
              copied++;
            };
          }
          transaction.oncomplete = () => resolve(copied);
          transaction.onerror = () => resolve(copied);
          transaction.onabort = () => resolve(copied);
        } catch {
          resolve(0);
        }
      };
    } catch {
      resolve(0);
    }
  });
}

/** Applies a home's export to this origin, and records it. */
export async function applyHomeExport(
  data: HomeExport,
  replace: boolean,
  storage: RoamgateStorage = roamgateLocalStorage,
): Promise<HomeCopyReport> {
  const values = applyHomeValues(storage, data.values, replace);
  const databases: Record<string, number> = {};
  for (const [name, entries] of Object.entries(data.databases))
    if (name in COPIED_DATABASES)
      databases[name] = await copyDatabase(name, entries, replace);
  const report: HomeCopyReport = { at: Date.now(), ...values, databases };
  try {
    storage.setItem(HOME_COPY_KEY, JSON.stringify(report));
  } catch {
    // Storage full: the copy runs again at the next load, keeping what it took.
  }
  return report;
}

/** This page's last copy, when it made one. */
export function lastHomeCopy(
  storage: Pick<RoamgateStorage, "getItem"> = roamgateLocalStorage,
): HomeCopyReport | null {
  const raw = storage.getItem(HOME_COPY_KEY);
  if (!raw) return null;
  try {
    const report = JSON.parse(raw) as HomeCopyReport;
    return typeof report.at === "number" ? report : null;
  } catch {
    return null;
  }
}

/** Whether a copy took anything the page reads at its load. */
export function copyChangedSomething(report: HomeCopyReport): boolean {
  return (
    report.copied.length + report.merged.length + report.replaced.length > 0 ||
    Object.values(report.databases).some((count) => count > 0)
  );
}

const EXPORT_TIMEOUT_MS = 15_000;

/**
 * Asks the home's frame for its export: null when the home does not answer
 * (away, or no session there).
 */
export function readHomeExport(home: string): Promise<HomeExport | null> {
  if (typeof document === "undefined") return Promise.resolve(null);
  return new Promise((resolve) => {
    const frame = document.createElement("iframe");
    frame.hidden = true;
    frame.setAttribute("aria-hidden", "true");
    frame.tabIndex = -1;
    frame.src = `${home}${HOME_PREFERENCES_PATH}`;
    const finish = (answer: HomeExport | null) => {
      clearTimeout(timer);
      window.removeEventListener("message", onMessage);
      frame.remove();
      resolve(answer);
    };
    const timer = setTimeout(() => finish(null), EXPORT_TIMEOUT_MS);
    const onMessage = (event: MessageEvent) => {
      if (event.origin !== home || event.source !== frame.contentWindow) return;
      const data = event.data as Record<string, unknown> | null;
      if (data?.roamgate !== "node-preferences" || data.type !== "export")
        return;
      finish(isHomeExport(data) ? data : null);
    };
    window.addEventListener("message", onMessage);
    frame.addEventListener("load", () =>
      frame.contentWindow?.postMessage(
        { roamgate: "node-preferences", type: "export" },
        home,
      ),
    );
    document.body.appendChild(frame);
  });
}

/** Copies the home page's browser state into this page's. */
export async function copyFromHome(
  home: string,
  replace: boolean,
): Promise<HomeCopyReport | null> {
  const data = await readHomeExport(home);
  return data ? applyHomeExport(data, replace) : null;
}

/**
 * A node page's first visit: copies once, then reloads when the copy took
 * anything, so the app starts from it.
 */
export function copyFromHomeOnce(home: string): void {
  if (lastHomeCopy()) return;
  void copyFromHome(home, false).then((report) => {
    if (report && copyChangedSomething(report)) window.location.reload();
  });
}

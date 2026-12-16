import { isMobileLayout } from "./layoutPreferences";

/**
 * Download strategy for file URLs. Plain anchor downloads navigate the
 * current browsing context, which iOS replaces with the system document
 * handler; in a PWA there is no way back without force-quitting the app.
 * Mobile layout prefers the native share sheet on iOS when available and
 * opens a new context on iOS/standalone so the in-app browser offers a way
 * back. Desktop layout always uses a classic anchor download.
 *
 * Every strategy starts within the tap: a window opened after an await has
 * lost the tap's user activation and is blocked without a word.
 */
export type FileDownloadStrategy = "share" | "new-context" | "anchor";

/** How a download was delivered, or that it could not start. */
export type FileDownloadResult = "shared" | "opened" | "anchored" | "blocked";

/** Share sheets need the whole blob in memory; open large files instead. */
export const MAX_SHARE_FILE_BYTES = 64 * 1024 * 1024;

export type FileDownloadEnvironment = {
  canShareFiles: boolean;
  standalone: boolean;
  ios: boolean;
};

export function isIosDevice(
  nav: Pick<Navigator, "userAgent" | "maxTouchPoints">,
): boolean {
  return (
    /iP(hone|ad|od)/.test(nav.userAgent) ||
    (nav.userAgent.includes("Macintosh") && nav.maxTouchPoints > 1)
  );
}

export function isStandaloneDisplay(
  matchesStandaloneMedia: boolean,
  navigatorStandalone: boolean | undefined,
): boolean {
  return matchesStandaloneMedia || navigatorStandalone === true;
}

/**
 * Device fallback policy for Mobile layout; Desktop bypasses it. `size`,
 * when known, keeps a file too large for the share sheet out of it before
 * anything is fetched.
 */
export function chooseFileDownloadStrategy(
  env: FileDownloadEnvironment,
  size?: number,
): FileDownloadStrategy {
  // Desktop browsers can share files too (macOS Safari pops the system
  // share sheet), but there the classic anchor download is the expected
  // behavior. Only iOS traps anchor downloads in the system document
  // handler, so only iOS uses the share sheet.
  if (
    env.canShareFiles &&
    env.ios &&
    !(typeof size === "number" && size > MAX_SHARE_FILE_BYTES)
  )
    return "share";
  if (env.standalone || env.ios) return "new-context";
  return "anchor";
}

/** What to tell the user of a download's start, or null (a share sheet). */
export function fileDownloadNotice(result: FileDownloadResult): {
  kind: "info" | "error";
  message: string;
  detail?: string;
} | null {
  switch (result) {
    case "shared":
      return null;
    case "blocked":
      return {
        kind: "error",
        message: "The download did not start",
        detail: "The browser blocked opening it. Tap Download again.",
      };
    default:
      return { kind: "info", message: "Download started" };
  }
}

/**
 * The server is the filename authority: prefer its Content-Disposition name
 * over client-side guesses. Handles both filename*=UTF-8'' and filename="".
 */
export function filenameFromContentDisposition(
  header: string | null | undefined,
): string | null {
  if (!header) return null;
  const extended = /filename\*=UTF-8''([^;]+)/i.exec(header);
  if (extended) {
    try {
      const decoded = decodeURIComponent(extended[1].trim());
      if (decoded) return decoded;
    } catch {
      // Fall through to the plain filename.
    }
  }
  const plain = /filename="([^"]*)"/i.exec(header);
  return plain?.[1] || null;
}

function probeCanShareFiles(): boolean {
  try {
    return (
      typeof navigator.canShare === "function" &&
      navigator.canShare({
        files: [new File([""], "probe.txt", { type: "text/plain" })],
      })
    );
  } catch {
    return false;
  }
}

function currentDownloadEnvironment(): FileDownloadEnvironment {
  return {
    canShareFiles: probeCanShareFiles(),
    standalone: isStandaloneDisplay(
      typeof window.matchMedia === "function" &&
        window.matchMedia("(display-mode: standalone)").matches,
      (navigator as { standalone?: boolean }).standalone,
    ),
    ios: isIosDevice(navigator),
  };
}

/**
 * Opens the URL in a new context; false when the browser blocked it. The
 * window is opened with its opener, so that a blocked one is told (a
 * `noopener` open always returns null), then cut from it.
 */
function openInNewContext(url: string): boolean {
  const opened = window.open(url, "_blank");
  if (!opened) return false;
  try {
    opened.opener = null;
  } catch {
    // Cross-origin by now: nothing to cut.
  }
  return true;
}

function anchorDownload(url: string, filename: string) {
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  link.rel = "noopener";
  document.body.appendChild(link);
  link.click();
  link.remove();
}

/**
 * Downloads a same-origin file URL without trapping the current context.
 * Resolves to how the download was delivered: "shared" (native share sheet,
 * including a dismissed sheet), "opened" (new browsing context),
 * "anchored" (classic browser download), or "blocked" (the browser refused
 * the new context). Call it from the tap itself: everything but the
 * share sheet starts before its first await.
 */
export async function downloadFileFromUrl(args: {
  url: string;
  /** Fallback name; the server's Content-Disposition name wins when present. */
  filename: string;
  /** The file's size when known: a large one skips the share sheet. */
  size?: number;
}): Promise<FileDownloadResult> {
  // Use the app's resolved layout, including explicit preferences and URL
  // overrides. Sharing support or standalone display does not imply Mobile.
  const env = isMobileLayout() ? currentDownloadEnvironment() : null;
  const strategy = env ? chooseFileDownloadStrategy(env, args.size) : "anchor";
  if (strategy === "share") {
    try {
      const response = await fetch(args.url, { credentials: "same-origin" });
      if (!response.ok) {
        throw new Error(`download failed (${response.status})`);
      }
      const size = Number(response.headers.get("content-length") ?? 0);
      if (size > MAX_SHARE_FILE_BYTES) {
        return openInNewContext(args.url) ? "opened" : "blocked";
      }
      const blob = await response.blob();
      if (blob.size > MAX_SHARE_FILE_BYTES) {
        return openInNewContext(args.url) ? "opened" : "blocked";
      }
      const filename =
        filenameFromContentDisposition(
          response.headers.get("content-disposition"),
        ) ||
        args.filename ||
        "download";
      const file = new File([blob], filename, {
        type: blob.type || "application/octet-stream",
      });
      await navigator.share({ files: [file], title: filename });
      return "shared";
    } catch (error) {
      if ((error as Error).name === "AbortError") return "shared";
      // Past the awaits the tap's activation may be gone: say so when the
      // browser blocks the new context rather than claim a download.
      return openInNewContext(args.url) ? "opened" : "blocked";
    }
  }
  if (strategy === "new-context") {
    if (openInNewContext(args.url)) return "opened";
    // iOS would trap an anchor download in the system document handler;
    // elsewhere (an installed PWA on Android) the anchor downloads in place.
    if (env?.ios) return "blocked";
  }
  anchorDownload(args.url, args.filename);
  return "anchored";
}

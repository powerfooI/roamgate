import {
  type RefObject,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  parseFrameMessage,
  type RenderedFrameMessage,
  type RenderedMode,
  type RenderedParentMessage,
  type RenderedRootMap,
  type RenderedStorageWrite,
  strayTarget,
} from "../../../shared/renderedPage";
import { createPortal } from "react-dom";
import { routeHttpUrl } from "../httpRoute";
import { reviewCall } from "../review";

/** What a frame's page says that its parent acts on (RenderedFrame keeps the rest). */
export type RenderedPageMessage = Exclude<
  RenderedFrameMessage,
  {
    type:
      | "ready"
      | "size"
      | "stray"
      | "storage"
      | "missing"
      | "home"
      | "error"
      | "blank";
  }
>;

/** How long after its load a frame has to say it is there. */
export const RENDERED_SILENT_MS = 2500;

/**
 * What to say about a page that showed nothing or went wrong: its first
 * error, or null when there is nothing to say. A static page's scripts are
 * blocked on purpose: their refusals are not errors.
 */
export function renderedProblem(
  message:
    | { type: "error"; kind: string; message: string; directive?: string }
    | { type: "blank" }
    | { type: "silent" },
  mode: RenderedMode,
): string | null {
  if (message.type === "silent")
    return "Nothing came back from this page: it did not load here.";
  if (message.type === "blank") return "This page shows nothing.";
  if (
    mode === "static" &&
    message.kind === "csp" &&
    message.directive?.startsWith("script-src")
  )
    return null;
  return message.message;
}

/*
 * An HTML page or a site's page in the Files preview, served from
 * /rendered/<token>/ in an opaque-origin sandbox. What its script says is
 * trusted only as far as parseFrameMessage checks it.
 */
export function RenderedFrame({
  connectionId,
  file,
  url,
  svg,
  color,
  name,
  pointMode,
  onMessage,
  onPage,
  onMissing,
  scripts = false,
  autoHeight = false,
  frameRef: givenRef,
  className = "file-preview-html",
  bannerIn = null,
}: {
  connectionId: string;
  /** Absolute path on the host, or the site's URL. */
  file?: string;
  url?: string;
  /** An SVG drawn as a page of its own, static, in the same sandbox. */
  svg?: string;
  color?: string;
  name: string;
  /** The user asked for this page's scripts to run. */
  scripts?: boolean;
  /** The frame is as tall as its content (an HTML block of a document). */
  autoHeight?: boolean;
  pointMode: boolean;
  onMessage: (
    message: RenderedPageMessage,
    box: DOMRect,
    frame: HTMLIFrameElement,
  ) => void;
  /**
   * A page is shown in the frame: `url` under its token, `first` for the
   * first page of the frame's source (not a navigation of its own), `root`
   * its token's root map (with the frame's home under it).
   */
  onPage?: (url: string, first: boolean, root?: RenderedRootMap) => void;
  /**
   * The frame went to a page that is not there (`url` under its token):
   * Roamgate's not-found page shows, with a link back to the frame's own.
   */
  onMissing?: (url: string) => void;
  frameRef?: RefObject<HTMLIFrameElement | null>;
  className?: string;
  /**
   * Where the banner goes instead of its own row above the page: the
   * preview's Review only bar, one line with its controls.
   */
  bannerIn?: HTMLElement | null;
}) {
  const ownRef = useRef<HTMLIFrameElement | null>(null);
  const frameRef = givenRef ?? ownRef;
  const [page, setPage] = useState<{
    src: string;
    mode: RenderedMode;
    site?: string;
  } | null>(null);
  const [error, setError] = useState("");
  const [shown, setShown] = useState("");
  const [height, setHeight] = useState<number | null>(null);
  /** The first thing that went wrong in the page shown, and how many. */
  const [problem, setProblem] = useState<{
    first: string;
    count: number;
    blank: boolean;
  } | null>(null);
  /** Loads of the frame, and the last load its page spoke for. */
  const loads = useRef(0);
  const answered = useRef(0);
  const modeRef = useRef<RenderedMode>("static");
  modeRef.current = page?.mode ?? "static";
  const report = useCallback(
    (message: Parameters<typeof renderedProblem>[0], mode: RenderedMode) => {
      const text = renderedProblem(message, mode);
      if (!text) return;
      const blank = message.type !== "error";
      // An error says more than "shows nothing": it takes its place.
      setProblem((was) =>
        !was || (was.blank && !blank)
          ? { first: text, count: 1, blank }
          : blank
            ? was
            : { ...was, count: was.count + 1 },
      );
    },
    [],
  );
  /** A page of this source was shown already: the next is a navigation. */
  const shownOnce = useRef(false);
  useEffect(() => {
    let cancelled = false;
    shownOnce.current = false;
    setPage(null);
    setError("");
    setProblem(null);
    loads.current = 0;
    answered.current = 0;
    void reviewCall<{ src: string; mode: RenderedMode; site?: string }>(
      connectionId,
      "review.rendered.page",
      {
        ...(scripts ? { scripts: true } : {}),
        ...(svg !== undefined
          ? { svg, ...(color ? { color } : {}) }
          : file
            ? { file }
            : { target: { kind: "rendered", url } }),
      },
    ).then(
      (next) => {
        if (!cancelled) setPage(next);
      },
      (failure) => {
        if (!cancelled)
          setError(
            failure instanceof Error ? failure.message : String(failure),
          );
      },
    );
    return () => {
      cancelled = true;
    };
  }, [connectionId, file, url, svg, color, scripts]);
  const toFrame = useCallback(
    (message: RenderedParentMessage) =>
      frameRef.current?.contentWindow?.postMessage(message, "*"),
    [frameRef],
  );
  useEffect(() => {
    toFrame({ roamgate: "rendered", type: "pointMode", on: pointMode });
  }, [pointMode, toFrame]);
  const onMessageRef = useRef(onMessage);
  onMessageRef.current = onMessage;
  const onPageRef = useRef(onPage);
  onPageRef.current = onPage;
  const onMissingRef = useRef(onMissing);
  onMissingRef.current = onMissing;
  const pointRef = useRef(pointMode);
  pointRef.current = pointMode;
  // Where the page shown last sends its root-absolute URLs: a navigation
  // its script made off the token comes back here once (renderedStray).
  const rootRef = useRef<RenderedRootMap | null>(null);
  // The token of the page framed, which the page cannot name itself.
  const tokenRef = useRef<string | null>(null);
  tokenRef.current =
    page?.mode === "site"
      ? (/^\/rendered\/([0-9a-f]{32})\//.exec(page.src)?.[1] ?? null)
      : null;
  const connectionIdRef = useRef(connectionId);
  connectionIdRef.current = connectionId;
  useEffect(() => {
    const listen = (event: MessageEvent) => {
      const frame = frameRef.current;
      if (!frame || event.source !== frame.contentWindow) return;
      const message = parseFrameMessage(event.data);
      if (!message) return;
      // The page of the coming load spoke (its helper runs before it ends).
      answered.current = loads.current + 1;
      if (message.type === "error" || message.type === "blank") {
        report(message, modeRef.current);
        return;
      }
      if (message.type === "size") {
        setHeight(message.height);
        return;
      }
      if (message.type === "storage") {
        // A listed site's page wrote to its localStorage: the server keeps
        // it, under the frame's token (its site is the token's).
        const token = tokenRef.current;
        if (token) {
          const write: RenderedStorageWrite =
            message.op === "clear"
              ? { op: "clear" }
              : message.op === "remove"
                ? { op: "remove", key: message.key }
                : { op: "set", key: message.key, value: message.value };
          void reviewCall(connectionIdRef.current, "review.rendered.storage", {
            token,
            write,
          }).catch(() => undefined);
        }
        return;
      }
      if (message.type === "stray") {
        const root = rootRef.current;
        rootRef.current = null;
        const target = root ? strayTarget(message.url, root) : null;
        if (target && root) {
          // The frame's origin: the page's, or its home's on a node's page.
          const next = new URL(routeHttpUrl(target), window.location.href);
          if (
            next.origin === new URL(frame.src, window.location.href).origin &&
            next.pathname.startsWith(root.to)
          )
            frame.contentWindow?.location.replace(next.href);
        }
        return;
      }
      if (message.type === "missing") {
        onMissingRef.current?.(message.url);
        return;
      }
      if (message.type === "home") {
        // The not-found page's link: the page the frame was opened on.
        frame.contentWindow?.location.replace(frame.src);
        return;
      }
      if (message.type === "ready") {
        // A page that speaks: "nothing showed" was another load's.
        setProblem((was) => (was?.blank ? null : was));
        rootRef.current = message.root ?? null;
        setShown(message.url);
        const first = !shownOnce.current;
        shownOnce.current = true;
        onPageRef.current?.(message.url, first, message.root);
        toFrame({
          roamgate: "rendered",
          type: "pointMode",
          on: pointRef.current,
        });
      } else
        onMessageRef.current(message, frame.getBoundingClientRect(), frame);
    };
    window.addEventListener("message", listen);
    return () => window.removeEventListener("message", listen);
  }, [frameRef, toFrame, report]);
  // A frame whose page never speaks (an error page, a refused frame, a
  // page that never ran Roamgate's script) says so rather than stay blank.
  const silentTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (silentTimer.current) clearTimeout(silentTimer.current);
    },
    [page],
  );
  const onLoad = useCallback(() => {
    loads.current += 1;
    const load = loads.current;
    if (silentTimer.current) clearTimeout(silentTimer.current);
    silentTimer.current = setTimeout(() => {
      silentTimer.current = null;
      if (answered.current < load && loads.current === load)
        report({ type: "silent" }, modeRef.current);
    }, RENDERED_SILENT_MS);
  }, [report]);
  if (error) return <div className="file-preview-state is-error">{error}</div>;
  if (!page) return null;
  const frame = (
    <iframe
      ref={frameRef}
      key={page.src}
      className={className}
      style={autoHeight && height !== null ? { height } : undefined}
      data-inline-svg={svg !== undefined ? "1" : undefined}
      sandbox={
        page.mode === "site" ? "allow-scripts allow-forms" : "allow-scripts"
      }
      referrerPolicy="no-referrer"
      src={routeHttpUrl(page.src)}
      onLoad={onLoad}
      aria-label={`Page: ${name}`}
    />
  );
  const notice = problem
    ? `${problem.first}${problem.count > 1 ? ` (and ${problem.count - 1} more)` : ""}`
    : "";
  if (svg !== undefined) return frame;
  const banner = `${
    page.mode === "site"
      ? `Scripts on${page.site ? `: ${page.site} is in Sites we work on` : " for this page"}. Sandboxed, without access to Roamgate.`
      : "Static preview: scripts are blocked."
  }${shown ? ` (${shown})` : ""}`;
  return (
    <>
      {bannerIn ? (
        createPortal(
          <span className="file-preview-zen-banner" title={banner}>
            {banner}
            {notice ? (
              <span className="rendered-frame-problem" role="status">
                {` ${notice}`}
              </span>
            ) : null}
          </span>,
          bannerIn,
        )
      ) : (
        <>
          <div className="file-preview-banner">{banner}</div>
          {notice ? (
            <div
              className="file-preview-banner rendered-frame-problem"
              role="status"
              title={notice}
            >
              {notice}
            </div>
          ) : null}
        </>
      )}
      {frame}
    </>
  );
}

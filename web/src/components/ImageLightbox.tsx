import "./ImageLightbox.css";
import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ExternalLink, Maximize2, X, ZoomIn, ZoomOut } from "lucide-react";

const MIN_ZOOM = 1;
const MAX_ZOOM = 6;
const ZOOM_STEP = 1.5;

function clampZoom(value: number): number {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, Math.round(value * 100) / 100));
}

function touchDistance(touches: React.TouchList): number {
  const a = touches[0];
  const b = touches[1];
  if (!a || !b) return 0;
  return Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
}

/**
 * An image over the whole app, fitted to the window by default, with
 * fullscreen zoom controls (-, Fit/%, +, click-to-zoom, Ctrl/Cmd+wheel,
 * and two-finger pinch-to-zoom on touch screens). Esc, the backdrop or
 * the close button put it away and give the focus back to what had it.
 */
export function ImageLightbox({
  src,
  name,
  onClose,
}: {
  src: string;
  name: string;
  onClose: () => void;
}) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const imgRef = useRef<HTMLImageElement>(null);
  // null = fitted to the window; number = explicit scale multiplier relative to fitted size.
  const [zoom, setZoom] = useState<number | null>(null);
  const [fitSize, setFitSize] = useState<{ w: number; h: number } | null>(null);
  const pinchRef = useRef<{ dist: number; startZoom: number } | null>(null);
  const zoomed = zoom !== null;

  // What has the focus as it opens, before its close button takes it.
  const [opener] = useState(() =>
    document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null,
  );

  const captureFitSize = useCallback(() => {
    const img = imgRef.current;
    if (!img) return;
    const w = img.clientWidth || img.naturalWidth;
    const h = img.clientHeight || img.naturalHeight;
    if (w > 0 && h > 0) setFitSize({ w, h });
  }, []);

  const applyZoom = useCallback(
    (next: number | null) => {
      if (zoom === null && next !== null) captureFitSize();
      const stage = stageRef.current;
      const prevRatio = zoom ?? 1;
      const nextRatio = next ?? 1;
      setZoom(next);
      if (stage && next !== null && prevRatio !== nextRatio) {
        const cx = (stage.scrollLeft + stage.clientWidth / 2) / prevRatio;
        const cy = (stage.scrollTop + stage.clientHeight / 2) / prevRatio;
        window.requestAnimationFrame?.(() => {
          stage.scrollLeft = Math.max(
            0,
            cx * nextRatio - stage.clientWidth / 2,
          );
          stage.scrollTop = Math.max(
            0,
            cy * nextRatio - stage.clientHeight / 2,
          );
        });
      }
    },
    [captureFitSize, zoom],
  );

  const zoomIn = useCallback(() => {
    const base = zoom ?? 1;
    const next = zoom === null ? 2 : clampZoom(base * ZOOM_STEP);
    applyZoom(next);
  }, [applyZoom, zoom]);

  const zoomOut = useCallback(() => {
    if (zoom === null) return;
    const next = zoom / ZOOM_STEP;
    if (next <= 1.05) applyZoom(null);
    else applyZoom(clampZoom(next));
  }, [applyZoom, zoom]);

  const resetZoom = useCallback(() => {
    applyZoom(null);
  }, [applyZoom]);

  const toggleClickZoom = useCallback(() => {
    if (zoom === null) applyZoom(2);
    else applyZoom(null);
  }, [applyZoom, zoom]);

  useLayoutEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (typeof dialog.showModal === "function") dialog.showModal();
    else dialog.setAttribute("open", "");
    // Enter right after opening must not leave for a tab: showModal() puts
    // the focus on the first control, so the close button takes focus once
    // the dialog shows (React's autoFocus ran before).
    closeRef.current?.focus({ preventScroll: true });
    return () => {
      if (dialog.open) dialog.close?.();
      opener?.focus({ preventScroll: true });
    };
    // Once, as it opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const imgStyle =
    zoom !== null && fitSize
      ? {
          width: `${Math.round(fitSize.w * zoom)}px`,
          height: `${Math.round(fitSize.h * zoom)}px`,
        }
      : undefined;

  return createPortal(
    <dialog
      ref={dialogRef}
      className="modal-backdrop image-lightbox"
      aria-label={`Image: ${name}`}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onKeyDown={(event) => {
        // The app's shortcuts stay out while the image is shown.
        event.stopPropagation();
        if (event.key === "Escape") {
          event.preventDefault();
          onClose();
        } else if (event.key === "+" || event.key === "=") {
          event.preventDefault();
          zoomIn();
        } else if (event.key === "-") {
          event.preventDefault();
          zoomOut();
        } else if (event.key === "0") {
          event.preventDefault();
          resetZoom();
        }
      }}
      onClick={(event) => {
        // Not to the chat it is drawn from (React passes portal clicks up).
        event.stopPropagation();
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className="image-lightbox-bar">
        <span className="image-lightbox-name" title={name}>
          {name}
        </span>
        <div className="image-lightbox-zoom" role="group" aria-label="Zoom">
          <button
            type="button"
            className="image-lightbox-button"
            onClick={zoomOut}
            disabled={!zoomed}
            aria-label="Zoom out"
            title="Zoom out (-)"
          >
            <ZoomOut size={15} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="image-lightbox-button image-lightbox-zoom-level"
            onClick={zoomed ? resetZoom : zoomIn}
            aria-label={zoomed ? "Reset zoom to fit" : "Zoom to 200%"}
            title={zoomed ? "Fit to window (0)" : "Zoom in (+)"}
          >
            {zoomed ? (
              `${Math.round(zoom * 100)}%`
            ) : (
              <Maximize2 size={13} aria-hidden="true" />
            )}
          </button>
          <button
            type="button"
            className="image-lightbox-button"
            onClick={zoomIn}
            disabled={zoom !== null && zoom >= MAX_ZOOM}
            aria-label="Zoom in"
            title="Zoom in (+)"
          >
            <ZoomIn size={15} aria-hidden="true" />
          </button>
        </div>
        <a
          className="image-lightbox-button"
          href={src}
          target="_blank"
          rel="noreferrer"
          aria-label="Open in a new tab"
          title="Open in a new tab"
        >
          <ExternalLink size={15} aria-hidden="true" />
        </a>
        <button
          ref={closeRef}
          type="button"
          className="image-lightbox-button"
          onClick={onClose}
          aria-label="Close"
          title="Close (Esc)"
        >
          <X size={16} aria-hidden="true" />
        </button>
      </div>
      <div
        ref={stageRef}
        className={`image-lightbox-stage${zoomed ? " is-actual" : ""}`}
        onClick={(event) => {
          if (event.target === event.currentTarget) onClose();
        }}
        onWheel={(event) => {
          if (!event.ctrlKey && !event.metaKey) return;
          event.preventDefault();
          if (event.deltaY < 0) zoomIn();
          else if (event.deltaY > 0) zoomOut();
        }}
        onTouchStart={(event) => {
          if (event.touches.length === 2) {
            if (zoom === null) captureFitSize();
            pinchRef.current = {
              dist: touchDistance(event.touches),
              startZoom: zoom ?? 1,
            };
          }
        }}
        onTouchMove={(event) => {
          const pinch = pinchRef.current;
          if (!pinch || event.touches.length !== 2 || pinch.dist <= 0) return;
          event.preventDefault();
          const dist = touchDistance(event.touches);
          const raw = pinch.startZoom * (dist / pinch.dist);
          if (raw <= 1.03) setZoom(null);
          else setZoom(clampZoom(raw));
        }}
        onTouchEnd={(event) => {
          if (event.touches.length < 2) pinchRef.current = null;
        }}
        onTouchCancel={() => {
          pinchRef.current = null;
        }}
      >
        {/* biome-ignore lint/a11y/useKeyWithClickEvents: zoom is a pointer convenience; Esc, +, -, 0 and the buttons work by keyboard */}
        <img
          ref={imgRef}
          src={src}
          alt={name}
          draggable={false}
          style={imgStyle}
          title={zoomed ? "Fit to the window" : "Zoom in"}
          onLoad={() => {
            if (zoom === null) captureFitSize();
          }}
          onClick={toggleClickZoom}
        />
      </div>
    </dialog>,
    document.body,
  );
}

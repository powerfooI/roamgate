import type { ITerminalAddon, Terminal } from "@xterm/xterm";

/** A WebGL context backed by a CPU rasterizer is slower than the DOM renderer. */
const SOFTWARE_RENDERER =
  /swiftshader|llvmpipe|softpipe|software|basic render/i;

type GlProbe = (canvas: HTMLCanvasElement) => string | null | undefined;

/**
 * The GPU renderer's name, `undefined` when the browser has no WebGL2, or
 * `null` when it hides the name (WebKit without the debug extension).
 */
function probeRenderer(canvas: HTMLCanvasElement): string | null | undefined {
  const gl = canvas.getContext("webgl2");
  if (!gl) return undefined;
  const info = gl.getExtension("WEBGL_debug_renderer_info");
  const name = info
    ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL)
    : gl.getParameter(gl.RENDERER);
  gl.getExtension("WEBGL_lose_context")?.loseContext();
  return typeof name === "string" ? name : null;
}

/** Whether a hardware WebGL2 context is available for the terminal. */
export function hardwareWebglAvailable(
  doc: Document = document,
  probe: GlProbe = probeRenderer,
): boolean {
  try {
    const name = probe(doc.createElement("canvas"));
    if (name === undefined) return false;
    return !(name && SOFTWARE_RENDERER.test(name));
  } catch {
    return false;
  }
}

export interface WebglRendererAddon extends ITerminalAddon {
  onContextLoss(listener: () => void): { dispose(): void };
  clearTextureAtlas(): void;
}

export interface TerminalRendererHandle {
  /** Whether the WebGL renderer still paints the terminal. */
  readonly webgl: boolean;
  dispose(): void;
}

export interface WebglRendererOptions {
  available?: () => boolean;
  create?: () => Promise<WebglRendererAddon>;
  fonts?: { ready: Promise<unknown> } | null;
}

const createWebglAddon = async (): Promise<WebglRendererAddon> => {
  const { WebglAddon } = await import("@xterm/addon-webgl");
  return new WebglAddon();
};

/**
 * Paints the terminal with xterm's WebGL renderer when the GPU allows it.
 * Endpoint frames repaint the whole grid, and the DOM renderer rebuilds every
 * row's spans for each of them; WebGL draws the same frame from a glyph atlas.
 * A lost context, or any failure to start, leaves xterm's DOM renderer.
 */
export async function startWebglRenderer(
  term: Terminal,
  options: WebglRendererOptions = {},
): Promise<TerminalRendererHandle> {
  const none: TerminalRendererHandle = { webgl: false, dispose() {} };
  const available = options.available ?? (() => hardwareWebglAvailable());
  if (!available()) return none;
  let addon: WebglRendererAddon;
  try {
    addon = await (options.create ?? createWebglAddon)();
    // The terminal may have been torn down while the addon loaded.
    if (!term.element) return none;
    term.loadAddon(addon);
  } catch {
    return none;
  }
  let active = true;
  const release = () => {
    if (!active) return;
    active = false;
    try {
      addon.dispose();
    } catch {
      // The terminal may already be gone; its renderer goes with it.
    }
  };
  addon.onContextLoss(release);
  // The atlas rasterizes glyphs in whatever font is loaded; redraw once the
  // page's web fonts arrive so late fonts do not stay as fallback glyphs.
  const fonts =
    options.fonts !== undefined
      ? options.fonts
      : typeof document !== "undefined"
        ? document.fonts
        : null;
  void fonts?.ready.then(() => {
    if (active) addon.clearTextureAtlas();
  });
  return {
    get webgl() {
      return active;
    },
    dispose: release,
  };
}

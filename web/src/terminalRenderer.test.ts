import { describe, expect, test } from "bun:test";
import type { Terminal } from "@xterm/xterm";
import {
  hardwareWebglAvailable,
  startWebglRenderer,
  type WebglRendererAddon,
} from "./terminalRenderer";

const doc = { createElement: () => ({}) } as unknown as Document;

describe("hardwareWebglAvailable", () => {
  test("a GPU renderer is used", () => {
    expect(hardwareWebglAvailable(doc, () => "Apple M2")).toBe(true);
    expect(hardwareWebglAvailable(doc, () => null)).toBe(true);
  });

  test("no WebGL2, or a software rasterizer, keeps the DOM renderer", () => {
    expect(hardwareWebglAvailable(doc, () => undefined)).toBe(false);
    for (const name of [
      "Google SwiftShader",
      "llvmpipe (LLVM 17.0.6, 256 bits)",
      "Microsoft Basic Render Driver",
      "ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device), SwiftShader driver)",
    ])
      expect(hardwareWebglAvailable(doc, () => name)).toBe(false);
    expect(
      hardwareWebglAvailable(doc, () => {
        throw new Error("blocked");
      }),
    ).toBe(false);
  });
});

function fakeAddon() {
  let lost: (() => void) | null = null;
  const addon = {
    disposed: 0,
    atlasCleared: 0,
    activate() {},
    dispose() {
      this.disposed++;
    },
    onContextLoss(listener: () => void) {
      lost = listener;
      return { dispose() {} };
    },
    clearTextureAtlas() {
      this.atlasCleared++;
    },
    loseContext: () => lost?.(),
  };
  return addon;
}

function fakeTerminal(element: unknown = {}) {
  const loaded: unknown[] = [];
  return {
    term: {
      element,
      loadAddon: (addon: unknown) => loaded.push(addon),
    } as unknown as Terminal,
    loaded,
  };
}

describe("startWebglRenderer", () => {
  test("loads WebGL, and a lost context falls back to the DOM renderer", async () => {
    const addon = fakeAddon();
    const { term, loaded } = fakeTerminal();
    const handle = await startWebglRenderer(term, {
      available: () => true,
      create: async () => addon as unknown as WebglRendererAddon,
      fonts: null,
    });
    expect(loaded).toEqual([addon]);
    expect(handle.webgl).toBe(true);
    addon.loseContext();
    expect(handle.webgl).toBe(false);
    expect(addon.disposed).toBe(1);
    handle.dispose();
    expect(addon.disposed).toBe(1);
  });

  test("redraws the atlas once the page's fonts are ready", async () => {
    const addon = fakeAddon();
    const { term } = fakeTerminal();
    await startWebglRenderer(term, {
      available: () => true,
      create: async () => addon as unknown as WebglRendererAddon,
      fonts: { ready: Promise.resolve() },
    });
    await Promise.resolve();
    await Promise.resolve();
    expect(addon.atlasCleared).toBe(1);
  });

  test("stays on the DOM renderer when WebGL is unavailable or fails", async () => {
    const { term, loaded } = fakeTerminal();
    const off = await startWebglRenderer(term, {
      available: () => false,
      create: async () => fakeAddon() as unknown as WebglRendererAddon,
    });
    expect(off.webgl).toBe(false);
    const failed = await startWebglRenderer(term, {
      available: () => true,
      create: async () => {
        throw new Error("no context");
      },
    });
    expect(failed.webgl).toBe(false);
    expect(loaded).toEqual([]);
  });

  test("a terminal torn down while the addon loaded is left alone", async () => {
    const { term, loaded } = fakeTerminal(null);
    const handle = await startWebglRenderer(term, {
      available: () => true,
      create: async () => fakeAddon() as unknown as WebglRendererAddon,
    });
    expect(handle.webgl).toBe(false);
    expect(loaded).toEqual([]);
  });
});

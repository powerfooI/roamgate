import { expect, test } from "bun:test";
import * as React from "react";

if (process.env.ROAMGATE_IMAGE_LIGHTBOX_DOM_TEST !== "1") {
  test("image lightbox in an isolated DOM runtime", async () => {
    const child = Bun.spawn([process.execPath, "test", import.meta.path], {
      env: { ...process.env, ROAMGATE_IMAGE_LIGHTBOX_DOM_TEST: "1" },
      stdout: "pipe",
      stderr: "pipe",
    });
    const [stdout, stderr, code] = await Promise.all([
      new Response(child.stdout).text(),
      new Response(child.stderr).text(),
      child.exited,
    ]);
    if (code !== 0) throw new Error(`${stdout}\n${stderr}`);
    expect(code).toBe(0);
  }, 15_000);
} else {
  test("the close button has the focus once the image shows", async () => {
    const { Window } = await import("happy-dom");
    const browser = new Window({ url: "http://localhost/" });
    for (const [key, value] of Object.entries({
      window: browser,
      document: browser.document,
      navigator: browser.navigator,
      HTMLElement: browser.HTMLElement,
      HTMLDialogElement: browser.HTMLDialogElement,
      HTMLImageElement: browser.HTMLImageElement,
      Element: browser.Element,
      Node: browser.Node,
      DocumentFragment: browser.DocumentFragment,
      NodeFilter: browser.NodeFilter,
      DOMParser: browser.DOMParser,
      MutationObserver: browser.MutationObserver,
      Event: browser.Event,
      MouseEvent: browser.MouseEvent,
      KeyboardEvent: browser.KeyboardEvent,
      IS_REACT_ACT_ENVIRONMENT: true,
    }))
      Object.defineProperty(globalThis, key, {
        value,
        configurable: true,
        writable: true,
      });
    // A browser's showModal() runs the dialog focusing steps: the focus
    // goes to the first control, unless one has the autofocus attribute.
    browser.HTMLDialogElement.prototype.showModal = function (
      this: HTMLDialogElement,
    ) {
      this.setAttribute("open", "");
      const target =
        this.querySelector<HTMLElement>("[autofocus]") ??
        this.querySelector<HTMLElement>("a[href], button");
      target?.focus();
    };
    const { ImageLightbox } = await import("./ImageLightbox");
    const { createRoot } = await import("react-dom/client");
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    await React.act(async () =>
      root.render(
        <ImageLightbox
          src="blob:http://localhost/one"
          name="screenshot.png"
          onClose={() => {}}
        />,
      ),
    );
    expect(document.activeElement?.getAttribute("aria-label")).toBe("Close");

    // Zoom controls (+, -, reset) and keyboard shortcuts (+, -, 0).
    const dialog = document.querySelector("dialog.image-lightbox")!;
    const stage = dialog.querySelector(".image-lightbox-stage")!;
    const zoomInBtn = dialog.querySelector<HTMLButtonElement>(
      'button[aria-label="Zoom in"]',
    )!;
    const zoomOutBtn = dialog.querySelector<HTMLButtonElement>(
      'button[aria-label="Zoom out"]',
    )!;
    expect(stage.classList.contains("is-actual")).toBe(false);
    expect(zoomOutBtn.disabled).toBe(true);

    await React.act(async () => zoomInBtn.click());
    expect(stage.classList.contains("is-actual")).toBe(true);
    expect(zoomOutBtn.disabled).toBe(false);
    expect(dialog.textContent).toContain("200%");

    await React.act(async () => {
      dialog.dispatchEvent(
        new KeyboardEvent("keydown", { key: "+", bubbles: true }),
      );
    });
    expect(dialog.textContent).toContain("300%");

    await React.act(async () => {
      dialog.dispatchEvent(
        new KeyboardEvent("keydown", { key: "0", bubbles: true }),
      );
    });
    expect(stage.classList.contains("is-actual")).toBe(false);
    expect(zoomOutBtn.disabled).toBe(true);

    // Clicking an image inside NoteBody opens the fullscreen lightbox,
    // while images wrapped in links keep their link behavior.
    const { NoteBody } = await import("./ReviewNoteBody");
    await React.act(async () =>
      root.render(
        <NoteBody
          text="Two mockups: ![Option 1 mockup](/tmp/mockups/option1.png) and [![Linked](/tmp/mockups/linked.png)](https://example.com)"
          breaks={false}
        />,
      ),
    );
    expect(document.querySelector("dialog.image-lightbox")).toBeNull();
    const imgs = container.querySelectorAll<HTMLImageElement>("img");
    expect(imgs.length).toBe(2);
    await React.act(async () => {
      imgs[1]!.click();
    });
    expect(document.querySelector("dialog.image-lightbox")).toBeNull();
    await React.act(async () => {
      imgs[0]!.click();
    });
    const noteDialog = document.querySelector("dialog.image-lightbox")!;
    expect(noteDialog).not.toBeNull();
    expect(noteDialog.getAttribute("aria-label")).toBe(
      "Image: Option 1 mockup",
    );
    await React.act(async () => {
      noteDialog.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
      );
    });
    expect(document.querySelector("dialog.image-lightbox")).toBeNull();

    await React.act(async () => root.unmount());
    await browser.happyDOM.close();
  });
}

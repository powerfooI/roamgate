import { inIsolatedChild } from "../testIsolated";
import { expect, test } from "bun:test";
import { mockReviewStore } from "../reviewState.testkit";

/*
 * A comment on a site's page shown in Files (a URL, no file read): the
 * words selected in its frame are on that page, its URL, never on the
 * folder Files is in; one the review store did not take says why in the
 * preview, with Retry and Discard.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the Files preview of a site in an isolated DOM runtime",
    "ROAMGATE_PREVIEW_SITE_DOM_TEST",
    30_000,
  )
) {
  const { installTestDom } = await import("../testDom");
  const { previewEntry, settlePreview } = await import(
    "./FilePreviewContent.testkit"
  );
  installTestDom();
  const { mock } = await import("bun:test");
  const real = await import("../review");
  mock.module("../review", () => ({
    ...real,
    reviewCall: async (_connection: string, method: string) => {
      if (method === "review.rendered.page")
        return { src: "about:blank", mode: "static" };
      throw new Error("no review");
    },
    rememberReviewSnapshot: () => {},
    ...mockReviewStore(() => ({
      sessions: new Map<string, unknown>(),
      openRequest: null,
    })),
  }));
  mock.module("../sitesWeWorkOn", () => ({
    loadSitesWeWorkOn: async () => [],
    saveSitesWeWorkOn: async () => {},
  }));
  const { store } = await import("../store");
  store.notify = (() => {}) as typeof store.notify;
  const { act } = await import("react");
  const { createRoot } = await import("react-dom/client");
  const { FilePreviewContent } = await import("./FilePreviewContent");
  const { pendingFeedback } = await import("../feedbackPending");
  const { EditorView } = await import("@codemirror/view");

  const settle = settlePreview;
  const site = "https://example.org/site/";

  async function mount() {
    const created: { path: string; render?: unknown }[] = [];
    const host = document.createElement("div");
    document.body.append(host);
    const root = createRoot(host);
    await act(async () =>
      root.render(
        <FilePreviewContent
          entry={previewEntry(site)}
          preview={null}
          loading={false}
          error={null}
          onCreateAnnotation={(annotation) =>
            created.push(annotation as (typeof created)[number])
          }
        />,
      ),
    );
    await act(settle);
    const unmount = async () => {
      await act(async () => root.unmount());
      host.remove();
    };
    return { host, created, unmount };
  }

  test("words selected on a site's page are commented on that page's URL", async () => {
    const page = await mount();
    const frame = page.host.querySelector<HTMLIFrameElement>("iframe");
    expect(frame).not.toBeNull();
    await act(async () => {
      window.dispatchEvent(
        new MessageEvent("message", {
          data: {
            roamgate: "rendered",
            type: "select",
            quote: "One line, then log in.",
            url: "",
            selector: "#install > h2",
            rect: { x: 10, y: 10, w: 100, h: 20 },
          },
          source: frame!.contentWindow,
        }),
      );
      await settle();
    });
    const annotate = [...document.querySelectorAll("button")].find(
      (button) => button.textContent === "Annotate selection",
    );
    expect(annotate).toBeDefined();
    await act(async () => {
      annotate!.click();
      await settle();
    });
    let editor: HTMLElement | null = null;
    for (let i = 0; i < 100 && !editor; i++) {
      editor = document.querySelector<HTMLElement>(
        ".annotation-composer-popover .cm-content, .file-draft .cm-content",
      );
      if (!editor) await act(settle);
    }
    expect(editor).not.toBeNull();
    await act(async () => {
      EditorView.findFromDOM(editor!)!.dispatch({
        changes: { from: 0, insert: "Shorter." },
      });
      await settle();
    });
    await act(async () => {
      [...document.querySelectorAll("button")]
        .find((button) => button.textContent === "Add comment")!
        .click();
      await settle();
    });
    expect(page.created).toHaveLength(1);
    expect(page.created[0]).toMatchObject({
      path: site,
      render: { selector: "#install > h2", quote: "One line, then log in." },
    });
    await page.unmount();
  });

  test("a comment the review store refused says why in the preview, with Retry and Discard", async () => {
    const page = await mount();
    const note = {
      id: "n1",
      source: "file" as const,
      anchor: "quote" as const,
      path: site,
      quote: "One line",
      section: [],
      comment: "Shorter.",
      createdAt: 1,
    };
    let retried = 0;
    await act(async () => {
      pendingFeedback.start(note, {
        retry: () => retried++,
        discard: () => pendingFeedback.done(note.id),
      });
      await settle();
    });
    expect(page.host.textContent).toContain("Sending...");
    await act(async () => {
      pendingFeedback.fail(note.id, "give a file, not a directory");
      await settle();
    });
    const unsaved = page.host.querySelector(".file-preview-unsaved");
    expect(unsaved?.textContent).toContain("Shorter.");
    expect(unsaved?.textContent).toContain(
      "Not saved: give a file, not a directory",
    );
    const button = (name: string) =>
      [...unsaved!.querySelectorAll("button")].find(
        (each) => each.textContent === name,
      )!;
    await act(async () => {
      button("Retry").click();
      await settle();
    });
    expect(retried).toBe(1);
    await act(async () => {
      button("Discard").click();
      await settle();
    });
    expect(page.host.querySelector(".file-preview-unsaved")).toBeNull();
    await page.unmount();
  });
}

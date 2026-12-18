import { inIsolatedChild } from "../testIsolated";
import { describe, expect, mock, test } from "bun:test";

/*
 * Where the keys go when a side opens (`:vsplit`, `:split`): into its
 * editor, also when the editor is drawn after the side (its file still
 * loading), and never away from where the user put them meanwhile.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the file split's focus in an isolated DOM runtime",
    "ROAMGATE_FILE_SPLIT_FOCUS_DOM_TEST",
    30_000,
  )
) {
  const { installChangesDom } = await import("./changesSurface.testkit");
  await installChangesDom();
  const preview = await import("./FilePreviewContent");
  // A file view as the real one is while its file loads: a focusable
  // section, its head, and no editor yet.
  mock.module("./FilePreviewContent", () => ({
    ...preview,
    FilePreviewContent: (props: { entry: { path: string } | null }) => (
      <section
        className="file-preview"
        tabIndex={-1}
        data-file={props.entry?.path ?? ""}
      >
        <div className="file-preview-head">{props.entry?.path}</div>
      </section>
    ),
  }));
  const { act } = await import("react");
  const { createRoot } = await import("react-dom/client");
  const { FileSplitView, useFileSplit } = await import("./FileSplitView");

  const scope = {
    kind: "workspace" as const,
    connectionId: "local",
    workspaceId: "w1",
  };
  const client = {
    connectionId: "local",
    generation: 1,
    isCurrent: () => true,
    call: async (_method: string, params: { path?: string }) => ({
      kind: "text",
      path: params.path,
      content: "",
    }),
  } as unknown as import("../api").ConnectionClient;

  const frame = () =>
    act(
      () =>
        new Promise<void>((resolve) =>
          requestAnimationFrame(() => setTimeout(resolve, 0)),
        ),
    );

  async function mount() {
    const host = document.createElement("div");
    document.body.append(host);
    const root = createRoot(host);
    let split: ReturnType<typeof useFileSplit> | null = null;
    function View() {
      split = useFileSplit(scope, "a.md", () => {});
      return (
        <FileSplitView
          split={split}
          compact={false}
          workspaceId="w1"
          connectionClient={client}
          primaryPath="a.md"
          onOpenPrimary={() => {}}
          previewProps={{}}
          primary={() => (
            <section className="file-preview" tabIndex={-1}>
              <div className="cm-content" tabIndex={0}>
                a.md
              </div>
            </section>
          )}
        />
      );
    }
    await act(async () => root.render(<View />));
    const side = (name: "primary" | "secondary") =>
      host.querySelector<HTMLElement>(`[data-split-side="${name}"]`);
    /** As `:vsplit` / `:split` do: open the side, then focus it. */
    const splitInto = async (orientation: "rows" | "columns") => {
      await act(async () => {
        split!.open({ orientation });
        split!.focusSide("secondary");
      });
      await frame();
    };
    /** The side's editor drawn, once its file has loaded. */
    const drawEditor = async () => {
      const editor = document.createElement("div");
      editor.className = "cm-content";
      editor.tabIndex = 0;
      await act(async () => {
        side("secondary")!.querySelector(".file-preview")!.append(editor);
      });
      await frame();
      return editor;
    };
    return {
      host,
      side,
      splitInto,
      drawEditor,
      async unmount() {
        await act(async () => root.unmount());
        host.remove();
      },
    };
  }

  describe("the file split's focus", () => {
    for (const orientation of ["columns", "rows"] as const) {
      test(`:${orientation === "columns" ? "vsplit" : "split"} puts the keys in the new side's editor`, async () => {
        localStorage.clear();
        const view = await mount();
        try {
          (
            view.host.querySelector(
              '[data-split-side="primary"] .cm-content',
            ) as HTMLElement
          ).focus();
          await view.splitInto(orientation);
          const secondary = view.side("secondary")!;
          // Its file is loading: the keys wait in that side, not on the first.
          expect(secondary.contains(document.activeElement)).toBe(true);
          const editor = await view.drawEditor();
          expect(document.activeElement).toBe(editor);
        } finally {
          await view.unmount();
        }
      });
    }

    test("a focus moved elsewhere while the file loads stays there", async () => {
      localStorage.clear();
      const view = await mount();
      try {
        await view.splitInto("columns");
        const primaryEditor = view.host.querySelector<HTMLElement>(
          '[data-split-side="primary"] .cm-content',
        )!;
        primaryEditor.focus();
        await view.drawEditor();
        expect(document.activeElement).toBe(primaryEditor);
      } finally {
        await view.unmount();
      }
    });
  });
}

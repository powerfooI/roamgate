import { inIsolatedChild } from "../testIsolated";
import { describe, expect, mock, test } from "bun:test";

/*
 * The split's own parts: its divider (dragged or stepped by the keys, its
 * size kept), a file dropped from the tree on a side (or on the far half
 * of one side, which splits), and a phone's one side at a time with a
 * switch between them.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the file split view in an isolated DOM runtime",
    "ROAMGATE_FILE_SPLIT_VIEW_DOM_TEST",
    30_000,
  )
) {
  const { installChangesDom } = await import("./changesSurface.testkit");
  await installChangesDom();
  const preview = await import("./FilePreviewContent");
  mock.module("./FilePreviewContent", () => ({
    ...preview,
    FilePreviewContent: (props: { entry: { path: string } | null }) => (
      <section data-file={props.entry?.path ?? ""}>{props.entry?.path}</section>
    ),
  }));
  const { act } = await import("react");
  const { createRoot } = await import("react-dom/client");
  const { FileSplitView, useFileSplit } = await import("./FileSplitView");
  const { WORKSPACE_FILE_DRAG_TYPE } = await import("../workspacePathDrag");
  const { readFileSplit } = await import("../fileSplit");
  const { roamgateLocalStorage } = await import("../browserStorage");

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

  async function mount(compact: boolean) {
    let shown = "a.md";
    const opened: string[] = [];
    const host = document.createElement("div");
    document.body.append(host);
    const root = createRoot(host);
    function View() {
      const split = useFileSplit(scope, shown, (path) => {
        opened.push(path);
        shown = path;
      });
      return (
        <FileSplitView
          split={split}
          compact={compact}
          workspaceId="w1"
          connectionClient={client}
          primaryPath={shown}
          onOpenPrimary={(path) => {
            opened.push(path);
            shown = path;
          }}
          previewProps={{}}
          primary={() => <section data-file={shown}>{shown}</section>}
        />
      );
    }
    const render = () => act(async () => root.render(<View />));
    await render();
    const side = (name: "primary" | "secondary") =>
      host.querySelector<HTMLElement>(`[data-split-side="${name}"]`);
    const drop = (on: HTMLElement, path: string, clientX: number) =>
      act(async () => {
        const data = new Map([[WORKSPACE_FILE_DRAG_TYPE, path]]);
        const dataTransfer = {
          types: [...data.keys()],
          getData: (type: string) => data.get(type) ?? "",
          dropEffect: "none",
        };
        for (const type of ["dragover", "drop"]) {
          const event = new Event(type, { bubbles: true, cancelable: true });
          Object.assign(event, { dataTransfer, clientX, clientY: 10 });
          on.dispatchEvent(event);
        }
      });
    return {
      host,
      opened,
      side,
      drop,
      render,
      split: () => host.querySelector<HTMLElement>(".file-split")!,
      async unmount() {
        await act(async () => root.unmount());
        host.remove();
      },
    };
  }

  describe("the file split view", () => {
    test("a file dropped on the far half splits, on a side opens there", async () => {
      localStorage.clear();
      const view = await mount(false);
      try {
        const primary = view.side("primary")!;
        primary.getBoundingClientRect = () =>
          ({ left: 0, top: 0, width: 400, height: 300 }) as DOMRect;
        // The near half: the file shown there.
        await view.drop(primary, "b.md", 100);
        expect(view.opened).toEqual(["b.md"]);
        expect(view.side("secondary")).toBeNull();
        await view.drop(primary, "c.md", 300);
        expect(
          view.side("secondary")?.querySelector("[data-file]")?.textContent,
        ).toBe("c.md");
        await view.drop(view.side("secondary")!, "d.md", 300);
        expect(
          view.side("secondary")?.querySelector("[data-file]")?.textContent,
        ).toBe("d.md");
      } finally {
        await view.unmount();
      }
    });

    test("its divider steps with the keys and keeps its size", async () => {
      localStorage.clear();
      const view = await mount(false);
      try {
        await view.drop(view.side("primary")!, "b.md", 1_000);
        const divider = view.host.querySelector<HTMLElement>(
          ".file-split-resizer",
        )!;
        expect(divider.getAttribute("aria-orientation")).toBe("vertical");
        expect(divider.getAttribute("aria-valuenow")).toBe("50");
        await act(async () => {
          divider.dispatchEvent(
            new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }),
          );
        });
        expect(divider.getAttribute("aria-valuenow")).toBe("45");
        expect(
          view.split().style.getPropertyValue("--file-split-primary"),
        ).toBe("45%");
        expect(readFileSplit(roamgateLocalStorage, scope).ratio).toBe(0.45);
        await act(async () => {
          divider.dispatchEvent(
            new KeyboardEvent("keydown", { key: "Home", bubbles: true }),
          );
        });
        expect(divider.getAttribute("aria-valuenow")).toBe("20");
        // Rows: the divider lies across, stepped up and down.
        await act(async () =>
          view.host
            .querySelector<HTMLButtonElement>("[aria-label='Split into rows']")!
            .click(),
        );
        const across = view.host.querySelector<HTMLElement>(
          ".file-split-resizer",
        )!;
        expect(across.getAttribute("aria-orientation")).toBe("horizontal");
        await act(async () => {
          across.dispatchEvent(
            new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }),
          );
        });
        expect(across.getAttribute("aria-valuenow")).toBe("25");
      } finally {
        await view.unmount();
      }
    });

    test("on a phone shows one side at a time, with a switch", async () => {
      localStorage.clear();
      const wide = await mount(false);
      await wide.drop(wide.side("primary")!, "c.md", 1_000);
      await wide.unmount();
      const small = await mount(true);
      try {
        expect(small.host.querySelector(".file-split-resizer")).toBeNull();
        expect(small.host.querySelector(".file-split-bar")).toBeNull();
        const tabs = [
          ...small.host.querySelectorAll<HTMLButtonElement>("[role=tab]"),
        ];
        expect(tabs.map((tab) => tab.textContent)).toEqual(["a.md", "c.md"]);
        // The second side was focused last: it is the one shown.
        expect(small.side("primary")!.className).toContain("is-hidden");
        expect(small.side("secondary")!.className).not.toContain("is-hidden");
        await act(async () => tabs[0]!.click());
        expect(small.side("primary")!.className).not.toContain("is-hidden");
        expect(small.side("secondary")!.className).toContain("is-hidden");
        await act(async () =>
          small.host
            .querySelector<HTMLButtonElement>("[aria-label='Close the split']")!
            .click(),
        );
        // Its close closes the side shown: the other one's file stays.
        expect(small.side("secondary")).toBeNull();
        expect(small.opened).toEqual(["c.md"]);
        // A phone's drop opens the file on the side shown.
        await small.drop(small.side("primary")!, "d.md", 1_000);
        expect(small.opened).toEqual(["c.md", "d.md"]);
        expect(small.side("secondary")).toBeNull();
      } finally {
        await small.unmount();
      }
    });
  });
}

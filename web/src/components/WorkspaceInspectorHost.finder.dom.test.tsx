import { inIsolatedChild } from "../testIsolated";
import { describe, expect, mock, test } from "bun:test";

/*
 * The Files viewer's fuzzy finder and open files' switcher, as a user
 * drives them: the leader (Space) then e or b on the file shown, Ctrl+P,
 * `:findfile` / `:buffers`; typing narrows; Enter opens the file here,
 * Ctrl+V beside it, Ctrl+S under it; Esc closes with the focus back. Space
 * in the tree stays the tree's. The tree and the preview are stand-ins.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the Files viewer's file finder in an isolated DOM runtime",
    "ROAMGATE_INSPECTOR_FINDER_DOM_TEST",
    30_000,
  )
) {
  const { installChangesDom } = await import("./changesSurface.testkit");
  await installChangesDom();
  mock.module("./FileExplorerDialog", () => ({
    FileExplorerPanel: () => (
      <div role="tree" aria-label="Workspace files">
        <div role="treeitem" tabIndex={0} data-place="tree">
          a.md
        </div>
      </div>
    ),
  }));
  mock.module("./AgentHistoryDrawer", () => ({
    AgentHistoryDrawer: () => null,
  }));
  mock.module("./FilePreviewTabs", () => ({ FilePreviewTabs: () => null }));
  mock.module("./PullRequestCard", () => ({ PullRequestCard: () => null }));
  mock.module("./DiffContentView", () => ({ DiffContentView: () => null }));
  mock.module("./GitCommitHistory", () => ({ GitCommitHistory: () => null }));
  const preview = await import("./FilePreviewContent");
  mock.module("./FilePreviewContent", () => ({
    ...preview,
    FilePreviewContent: (props: { entry: { path: string } | null }) => (
      <section aria-label="File preview" data-file={props.entry?.path ?? ""}>
        <div tabIndex={0} data-place={`file:${props.entry?.path ?? ""}`}>
          {props.entry?.path}
        </div>
      </section>
    ),
  }));
  const { store } = await import("../store");
  store.notify = (() => {}) as typeof store.notify;

  const { act } = await import("react");
  const { createRoot } = await import("react-dom/client");
  const { WorkspaceInspectorHost } = await import("./WorkspaceInspectorHost");
  const { inspectorProps, inspectorWorkspace } = await import(
    "./WorkspaceInspectorHost.testkit"
  );
  const { writeLeader } = await import("../leaderKey");
  type Props = Parameters<typeof WorkspaceInspectorHost>[0];

  const CHECKOUT = [
    "README.md",
    "a.md",
    "docs/guide.md",
    "web/src/fileFinder.ts",
    "web/src/components/FileFinder.tsx",
  ];

  const frames = () =>
    act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 40));
    });

  async function mountInspector() {
    let shown = "a.md";
    const selected: string[] = [];
    const searches: unknown[] = [];
    const host = document.createElement("div");
    document.body.append(host);
    const root = createRoot(host);
    const render = (): Promise<void> =>
      act(async () =>
        root.render(
          <WorkspaceInspectorHost
            {...inspectorProps({
              workspace: inspectorWorkspace(),
              fileSelection: {
                entry: {
                  name: shown,
                  path: shown,
                  type: "file",
                  size: 1,
                  mtime_ms: 0,
                  hidden: false,
                },
                preview: null,
                loading: false,
                error: null,
              } as Props["fileSelection"],
              onSelectFileTab: (path) => {
                selected.push(path);
                shown = path;
                void render();
              },
              connectionClient: {
                connectionId: "local",
                generation: 1,
                serverRuntimeGeneration: 1,
                isCurrent: () => true,
                acceptsServerGeneration: () => true,
                call: async (method: string, params: unknown) => {
                  if (method === "file.search") {
                    searches.push(params);
                    return {
                      workspace_id: "w1",
                      root: "/repo",
                      truncated: false,
                      results: CHECKOUT.map((path) => ({ path })),
                    };
                  }
                  if (method === "file.read")
                    return { kind: "text", path: "", content: "x\n" };
                  if (method === "file.list") return { entries: [] };
                  return {};
                },
              } as unknown as Props["connectionClient"],
            })}
          />,
        ),
      );
    await render();
    const place = (name: string) =>
      host.querySelector<HTMLElement>(`[data-place="${name}"]`)!;
    const finder = () => document.querySelector<HTMLElement>(".file-finder");
    const input = () =>
      document.querySelector<HTMLInputElement>(".file-finder-input");
    const rows = () =>
      [...document.querySelectorAll(".file-finder-row")].map((row) =>
        row.getAttribute("data-path"),
      );
    const press = (target: Element, key: string, init = {}) =>
      act(async () => {
        target.dispatchEvent(
          new KeyboardEvent("keydown", {
            key,
            bubbles: true,
            cancelable: true,
            ...init,
          }),
        );
      });
    const type = (text: string) =>
      act(async () => {
        const box = input()!;
        Object.getOwnPropertyDescriptor(
          Object.getPrototypeOf(box),
          "value",
        )!.set!.call(box, text);
        box.dispatchEvent(new Event("input", { bubbles: true }));
      });
    const side = (name: "primary" | "secondary") =>
      host.querySelector<HTMLElement>(`[data-split-side="${name}"]`);
    return {
      host,
      selected,
      searches,
      place,
      finder,
      input,
      rows,
      press,
      type,
      side,
      async unmount() {
        await act(async () => root.unmount());
        host.remove();
      },
    };
  }

  describe("the Files viewer's file finder", () => {
    test("Space then e on the file lists the checkout; typing narrows; Enter opens it here", async () => {
      localStorage.clear();
      const inspector = await mountInspector();
      try {
        const file = inspector.place("file:a.md");
        file.focus();
        await inspector.press(file, " ");
        expect(inspector.finder()).toBeNull();
        await inspector.press(file, "e");
        await frames();
        expect(inspector.finder()).not.toBeNull();
        expect(document.activeElement).toBe(inspector.input());
        expect(inspector.searches).toEqual([
          { workspace_id: "w1", mode: "paths", query: "" },
        ]);
        // The file shown leads the list.
        expect(inspector.rows()[0]).toBe("a.md");
        expect(inspector.rows()).toHaveLength(CHECKOUT.length);
        await inspector.type("ffind");
        expect(inspector.rows()[0]).toBe("web/src/fileFinder.ts");
        await inspector.press(inspector.input()!, "Enter");
        await frames();
        expect(inspector.finder()).toBeNull();
        expect(inspector.selected).toEqual(["web/src/fileFinder.ts"]);
      } finally {
        await inspector.unmount();
      }
    });

    test("Ctrl+N moves; Ctrl+V opens beside, Ctrl+S under", async () => {
      localStorage.clear();
      const inspector = await mountInspector();
      try {
        const file = inspector.place("file:a.md");
        file.focus();
        await inspector.press(file, "p", { ctrlKey: true });
        await frames();
        expect(inspector.finder()).not.toBeNull();
        await inspector.type("guide");
        expect(inspector.rows()).toEqual(["docs/guide.md"]);
        await inspector.press(inspector.input()!, "v", { ctrlKey: true });
        await frames();
        expect(inspector.finder()).toBeNull();
        expect(
          inspector
            .side("secondary")
            ?.querySelector("[data-file]")
            ?.getAttribute("data-file"),
        ).toBe("docs/guide.md");
        expect(
          inspector.host
            .querySelector(".file-split")
            ?.className.includes("is-columns"),
        ).toBe(true);

        const again = inspector.place("file:a.md");
        again.focus();
        await inspector.press(again, " ");
        await inspector.press(again, "e");
        await frames();
        await inspector.type("readme");
        await inspector.press(inspector.input()!, "s", { ctrlKey: true });
        await frames();
        expect(
          inspector.host
            .querySelector(".file-split")
            ?.className.includes("is-rows"),
        ).toBe(true);
        expect(
          inspector
            .side("secondary")
            ?.querySelector("[data-file]")
            ?.getAttribute("data-file"),
        ).toBe("README.md");
      } finally {
        await inspector.unmount();
      }
    });

    test("Esc closes the finder and gives the focus back", async () => {
      localStorage.clear();
      const inspector = await mountInspector();
      try {
        const file = inspector.place("file:a.md");
        file.focus();
        await inspector.press(file, " ");
        await inspector.press(file, "e");
        await frames();
        expect(inspector.finder()).not.toBeNull();
        await inspector.press(inspector.input()!, "ArrowDown");
        expect(
          document
            .querySelector(".file-finder-row.is-selected")
            ?.getAttribute("data-path"),
        ).toBe(inspector.rows()[1] ?? null);
        await inspector.press(inspector.input()!, "Escape");
        await frames();
        expect(inspector.finder()).toBeNull();
        expect(document.activeElement).toBe(file);
        expect(inspector.selected).toEqual([]);
      } finally {
        await inspector.unmount();
      }
    });

    test("Space then b lists the open files only", async () => {
      localStorage.clear();
      const inspector = await mountInspector();
      try {
        const file = inspector.place("file:a.md");
        file.focus();
        await inspector.press(file, " ");
        await inspector.press(file, "e");
        await frames();
        await inspector.type("guide");
        await inspector.press(inspector.input()!, "Enter");
        await frames();
        const shown = inspector.place("file:docs/guide.md");
        shown.focus();
        await inspector.press(shown, " ");
        await inspector.press(shown, "b");
        await frames();
        expect(
          document
            .querySelector(".file-finder-panel")
            ?.getAttribute("aria-label"),
        ).toBe("Open files");
        expect(inspector.rows()).toContain("docs/guide.md");
        expect(inspector.rows()).not.toContain("web/src/fileFinder.ts");
      } finally {
        await inspector.unmount();
      }
    });

    test("Space in the tree stays the tree's; another leader works", async () => {
      localStorage.clear();
      const inspector = await mountInspector();
      try {
        const tree = inspector.place("tree");
        tree.focus();
        await inspector.press(tree, " ");
        await inspector.press(tree, "e");
        await frames();
        expect(inspector.finder()).toBeNull();

        await act(async () => writeLeader(","));
        await frames();
        const file = inspector.place("file:a.md");
        file.focus();
        await inspector.press(file, " ");
        await inspector.press(file, "e");
        await frames();
        expect(inspector.finder()).toBeNull();
        await inspector.press(file, ",");
        await inspector.press(file, "e");
        await frames();
        expect(inspector.finder()).not.toBeNull();
      } finally {
        await inspector.unmount();
      }
    });
  });
}

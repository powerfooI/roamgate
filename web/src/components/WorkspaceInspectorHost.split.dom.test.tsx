import { inIsolatedChild } from "../testIsolated";
import { describe, expect, mock, test } from "bun:test";

/*
 * The Files view split in two, as a user drives it: `:vsplit` / `:split`
 * (`:vs`, `:sp`) with the file shown or one named (Tab completes its
 * path), `:only` / `:on`, `:close` / `:clo` and `:q` on the focused side,
 * `:swap`, `:wincmd`, the split's shortcuts, the tree's Open beside, a
 * link Ctrl/Cmd-clicked, and the split kept across a reload. The tree and
 * the preview are stand-ins that give what the real ones do.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the Files view's split in an isolated DOM runtime",
    "ROAMGATE_INSPECTOR_SPLIT_DOM_TEST",
    30_000,
  )
) {
  const { installChangesDom } = await import("./changesSurface.testkit");
  await installChangesDom();
  type Beside = { path: string; name: string; type: "file" };
  let openBeside: ((entry: Beside) => void) | undefined;
  mock.module("./FileExplorerDialog", () => ({
    FileExplorerPanel: (props: { onOpenBeside?: (entry: Beside) => void }) => {
      openBeside = props.onOpenBeside;
      return (
        <div role="tree" aria-label="Workspace files">
          <div role="treeitem" tabIndex={0} data-place="tree">
            a.md
          </div>
        </div>
      );
    },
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
    // A file shown: its path, a link to linked.md, the split's button.
    FilePreviewContent: (props: {
      entry: { path: string } | null;
      onOpenFile?: (path: string, fragment?: string) => void;
      split?: { open: boolean; onToggle?: () => void };
    }) => (
      <section aria-label="File preview" data-file={props.entry?.path ?? ""}>
        <div tabIndex={0} data-place={`file:${props.entry?.path ?? ""}`}>
          {props.entry?.path}
        </div>
        <a
          href="#linked"
          data-link={props.entry?.path ?? ""}
          onClick={(event) => {
            event.preventDefault();
            props.onOpenFile?.("linked.md");
          }}
        >
          linked.md
        </a>
        {props.split?.onToggle ? (
          <button
            type="button"
            data-split-button={props.split.open ? "open" : "closed"}
            onClick={props.split.onToggle}
          >
            Split
          </button>
        ) : null}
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
  type Props = Parameters<typeof WorkspaceInspectorHost>[0];

  const frames = () =>
    act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 40));
    });

  async function mountInspector() {
    let shown = "a.md";
    const opened: string[] = [];
    const listed: string[] = [];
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
              connectionClient: {
                connectionId: "local",
                generation: 1,
                serverRuntimeGeneration: 1,
                isCurrent: () => true,
                acceptsServerGeneration: () => true,
                call: async (method: string, params: { path?: string }) => {
                  if (method === "file.list") {
                    listed.push(params.path ?? "");
                    return params.path === "docs"
                      ? {
                          entries: [
                            { name: "guide.md", type: "file" },
                            { name: "api.md", type: "file" },
                          ],
                        }
                      : {
                          entries: [
                            { name: "a.md", type: "file" },
                            { name: "b.md", type: "file" },
                            { name: "docs", type: "directory" },
                            { name: ".hidden", type: "file" },
                          ],
                        };
                  }
                  if (method === "file.read")
                    return {
                      kind: "text",
                      path: params.path,
                      content: `${params.path}\n`,
                    };
                  return {};
                },
              } as unknown as Props["connectionClient"],
              onOpenDocument: (path) => {
                opened.push(path);
                shown = path;
                void render();
              },
            })}
          />,
        ),
      );
    await render();
    const prompt = () =>
      host.querySelector<HTMLInputElement>(".review-cmdline input");
    const place = (name: string) =>
      host.querySelector<HTMLElement>(`[data-place="${name}"]`)!;
    const split = () => host.querySelector<HTMLElement>(".file-split")!;
    const side = (name: "primary" | "secondary") =>
      host.querySelector<HTMLElement>(`[data-split-side="${name}"]`);
    /** The file each side shows ("" with no second side). */
    const files = () => ({
      primary:
        side("primary")
          ?.querySelector("[data-file]")
          ?.getAttribute("data-file") ?? "",
      secondary:
        side("secondary")
          ?.querySelector("[data-file]")
          ?.getAttribute("data-file") ?? "",
    });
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
        const input = prompt()!;
        Object.getOwnPropertyDescriptor(
          Object.getPrototypeOf(input),
          "value",
        )!.set!.call(input, text);
        input.dispatchEvent(new Event("input", { bubbles: true }));
      });
    /** `:` on `from` (focused), `text`, Enter; the new side focused. */
    const command = async (from: HTMLElement, text: string) => {
      from.focus();
      await press(from, ":");
      expect(prompt()).not.toBeNull();
      await type(text);
      await press(prompt()!, "Enter");
      await frames();
    };
    const completions = () =>
      [...host.querySelectorAll(".review-cmdline .wild-item")].map(
        (item) => item.firstChild?.textContent ?? "",
      );
    const focused = () =>
      host
        .querySelector(".file-split-pane.is-focused")
        ?.getAttribute("data-split-side") ?? null;
    return {
      host,
      opened,
      listed,
      prompt,
      place,
      split,
      side,
      files,
      press,
      type,
      command,
      completions,
      focused,
      render,
      async unmount() {
        await act(async () => root.unmount());
        host.remove();
      },
    };
  }

  describe("the Files view's split", () => {
    test(":vsplit shows the file shown beside itself, focused; :close closes that side", async () => {
      localStorage.clear();
      const inspector = await mountInspector();
      try {
        expect(inspector.side("secondary")).toBeNull();
        await inspector.command(inspector.place("tree"), "vsplit");
        expect(inspector.split().className).toContain("is-open");
        expect(inspector.split().className).toContain("is-columns");
        expect(inspector.files()).toEqual({
          primary: "a.md",
          secondary: "a.md",
        });
        expect(inspector.focused()).toBe("secondary");
        expect(
          inspector.side("secondary")!.contains(document.activeElement),
        ).toBe(true);
        await inspector.command(
          inspector
            .side("secondary")!
            .querySelector<HTMLElement>("[data-place]")!,
          "close",
        );
        expect(inspector.side("secondary")).toBeNull();
        expect(inspector.opened).toEqual([]);
        // `:vs` and `:clo` are the same.
        await inspector.command(inspector.place("tree"), "vs");
        expect(inspector.files().secondary).toBe("a.md");
        const second = inspector
          .side("secondary")!
          .querySelector<HTMLElement>("[data-place]")!;
        await inspector.command(second, "clo");
        expect(inspector.side("secondary")).toBeNull();
      } finally {
        await inspector.unmount();
      }
    });

    test(":split FILE opens it under the file shown; :sp and :vs turn the split", async () => {
      localStorage.clear();
      const inspector = await mountInspector();
      try {
        await inspector.command(inspector.place("tree"), "split b.md");
        expect(inspector.split().className).toContain("is-rows");
        expect(inspector.files()).toEqual({
          primary: "a.md",
          secondary: "b.md",
        });
        await inspector.command(inspector.place("tree"), "vs");
        expect(inspector.split().className).toContain("is-columns");
        expect(inspector.files().secondary).toBe("b.md");
        await inspector.command(inspector.place("tree"), "sp docs/guide.md");
        expect(inspector.split().className).toContain("is-rows");
        expect(inspector.files().secondary).toBe("docs/guide.md");
      } finally {
        await inspector.unmount();
      }
    });

    test(":only keeps the focused side, :on too; :q closes the focused side", async () => {
      localStorage.clear();
      const inspector = await mountInspector();
      try {
        await inspector.command(inspector.place("tree"), "vsplit b.md");
        // The second side focused: it is the one kept, its file shown.
        await inspector.command(inspector.place("file:b.md"), "only");
        expect(inspector.side("secondary")).toBeNull();
        expect(inspector.opened).toEqual(["b.md"]);
        expect(inspector.files().primary).toBe("b.md");
        // The first side focused: the second one goes.
        await inspector.command(inspector.place("tree"), "vsplit a.md");
        await inspector.command(
          inspector
            .side("primary")!
            .querySelector<HTMLElement>("[data-place='file:b.md']")!,
          "on",
        );
        expect(inspector.side("secondary")).toBeNull();
        expect(inspector.opened).toEqual(["b.md"]);
        // `:q` closes the side, not the inspector.
        await inspector.command(inspector.place("tree"), "vsplit a.md");
        await inspector.command(
          inspector
            .side("secondary")!
            .querySelector<HTMLElement>("[data-place]")!,
          "q",
        );
        expect(inspector.side("secondary")).toBeNull();
        expect(inspector.files().primary).toBe("b.md");
      } finally {
        await inspector.unmount();
      }
    });

    test(":swap exchanges the files, :wincmd focuses the other side", async () => {
      localStorage.clear();
      const inspector = await mountInspector();
      try {
        await inspector.command(inspector.place("tree"), "vsplit b.md");
        await inspector.command(inspector.place("file:b.md"), "wincmd w");
        expect(inspector.focused()).toBe("primary");
        await inspector.command(inspector.place("file:a.md"), "winc");
        expect(inspector.focused()).toBe("secondary");
        await inspector.command(inspector.place("file:b.md"), "swap");
        expect(inspector.files()).toEqual({
          primary: "b.md",
          secondary: "a.md",
        });
      } finally {
        await inspector.unmount();
      }
    });

    test("lists the split's commands, and Tab completes a file's path", async () => {
      localStorage.clear();
      const inspector = await mountInspector();
      try {
        const tree = inspector.place("tree");
        tree.focus();
        await inspector.press(tree, ":");
        await inspector.type("s");
        expect(inspector.completions()).toEqual(["split", "set"]);
        await inspector.type("vs ");
        await act(async () => {
          await new Promise((resolve) => setTimeout(resolve, 10));
        });
        expect(inspector.listed).toEqual([""]);
        // Directories first, hidden files only once `.` is typed.
        expect(inspector.completions()).toEqual([
          "vs docs/",
          "vs a.md",
          "vs b.md",
        ]);
        await inspector.type("vs d");
        // The one directory: Tab goes into it, and lists it.
        await inspector.press(inspector.prompt()!, "Tab");
        expect(inspector.prompt()!.value).toBe("vs docs/");
        await act(async () => {
          await new Promise((resolve) => setTimeout(resolve, 10));
        });
        expect(inspector.completions()).toEqual([
          "vs docs/api.md",
          "vs docs/guide.md",
        ]);
        await inspector.press(inspector.prompt()!, "Tab");
        expect(inspector.prompt()!.value).toBe("vs docs/api.md");
        await inspector.press(inspector.prompt()!, "Enter");
        await act(async () => {
          await new Promise((resolve) => setTimeout(resolve, 40));
        });
        expect(inspector.files().secondary).toBe("docs/api.md");
        // With two sides, the commands that act on them are listed too.
        const second = inspector
          .side("secondary")!
          .querySelector<HTMLElement>("[data-place]")!;
        second.focus();
        await inspector.press(second, ":");
        await inspector.type("");
        for (const name of ["only", "close", "swap", "wincmd"])
          expect(inspector.completions()).toContain(name);
        await inspector.press(inspector.prompt()!, "Escape");
      } finally {
        await inspector.unmount();
      }
    });

    test("its shortcuts split, focus the other side and close it", async () => {
      localStorage.clear();
      const inspector = await mountInspector();
      try {
        const tree = inspector.place("tree");
        tree.focus();
        await inspector.press(tree, "\\", {
          code: "Backslash",
          ctrlKey: true,
          altKey: true,
        });
        await act(async () => {
          await new Promise((resolve) => setTimeout(resolve, 40));
        });
        expect(inspector.files().secondary).toBe("a.md");
        expect(inspector.focused()).toBe("secondary");
        await inspector.press(document.activeElement!, "\\", {
          code: "Backslash",
          altKey: true,
        });
        await act(async () => {
          await new Promise((resolve) => setTimeout(resolve, 40));
        });
        expect(inspector.focused()).toBe("primary");
        await inspector.press(document.activeElement!, "\\", {
          code: "Backslash",
          ctrlKey: true,
          altKey: true,
        });
        expect(inspector.side("secondary")).toBeNull();
      } finally {
        await inspector.unmount();
      }
    });

    test("the split button, Open beside and a Ctrl/Cmd-clicked link open the other side", async () => {
      localStorage.clear();
      const inspector = await mountInspector();
      try {
        const button = inspector.host.querySelector<HTMLButtonElement>(
          "[data-split-button='closed']",
        )!;
        await act(async () => button.click());
        expect(inspector.files().secondary).toBe("a.md");
        await act(async () =>
          inspector.host
            .querySelector<HTMLButtonElement>("[data-split-button='open']")!
            .click(),
        );
        expect(inspector.side("secondary")).toBeNull();
        await act(async () =>
          openBeside?.({ path: "b.md", name: "b.md", type: "file" }),
        );
        await act(async () => {
          await new Promise((resolve) => setTimeout(resolve, 40));
        });
        expect(inspector.files().secondary).toBe("b.md");
        // A plain click opens on its own side...
        const link = (on: "primary" | "secondary") =>
          inspector.side(on)!.querySelector<HTMLElement>("a[data-link]")!;
        await act(async () => link("secondary").click());
        expect(inspector.files()).toEqual({
          primary: "a.md",
          secondary: "linked.md",
        });
        // ...a Ctrl/Cmd-click on the other one.
        await act(async () =>
          link("primary").dispatchEvent(
            new MouseEvent("click", {
              bubbles: true,
              cancelable: true,
              ctrlKey: true,
            }),
          ),
        );
        expect(inspector.files().secondary).toBe("linked.md");
        expect(inspector.opened).toEqual([]);
        await act(async () =>
          link("secondary").dispatchEvent(
            new MouseEvent("click", {
              bubbles: true,
              cancelable: true,
              metaKey: true,
            }),
          ),
        );
        expect(inspector.opened).toEqual(["linked.md"]);
      } finally {
        await inspector.unmount();
      }
    });

    test("is kept for the workspace across a reload", async () => {
      localStorage.clear();
      const first = await mountInspector();
      try {
        await first.command(first.place("tree"), "split b.md");
      } finally {
        await first.unmount();
      }
      const again = await mountInspector();
      try {
        expect(again.split().className).toContain("is-rows");
        expect(again.files()).toEqual({ primary: "a.md", secondary: "b.md" });
        await again.command(again.place("file:b.md"), "close");
      } finally {
        await again.unmount();
      }
      const closed = await mountInspector();
      try {
        expect(closed.side("secondary")).toBeNull();
      } finally {
        await closed.unmount();
      }
    });
  });
}

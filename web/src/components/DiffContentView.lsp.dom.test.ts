import { inIsolatedChild } from "../testIsolated";
import { describe, expect, test } from "bun:test";

/*
 * The review's language server (useReviewLsp): the Files viewer's on the
 * diff's lines, asked in the diff's repository with the line shown. Its
 * state in the cursor's file header, gd to the definition in the review
 * (Ctrl+O back), Shift+F12's references beside the diff (one outside it
 * opening in Files), Alt+H's hover, :symbol, and a removed line that is
 * not at its place, said so without asking.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the review's language server in an isolated DOM runtime",
    "ROAMGATE_REVIEW_LSP_DOM_TEST",
    30_000,
  )
) {
  const { installChangesDom, mountChangesDiff, entry } = await import(
    "./changesSurface.testkit"
  );
  await installChangesDom();
  const { act } = await import("react");
  const { spyOn } = await import("bun:test");
  const { store } = await import("../store");
  const { runInspectorCommand } = await import("../inspectorCommands");
  const { REMOVED_NOT_KNOWN } = await import("../reviewLsp");
  type CommandSet = import("../useInspectorCommands").InspectorCommandSet;

  const a = entry("src/a.rs", "unstaged", "M");
  const patches = {
    "unstaged:src/a.rs": [
      "diff --git a/src/a.rs b/src/a.rs",
      "--- a/src/a.rs",
      "+++ b/src/a.rs",
      "@@ -1,4 +1,4 @@",
      " fn main() {",
      "-    gone();",
      "+    helper();",
      " }",
      " fn helper() {}",
      "",
    ].join("\n"),
  };
  const location = (path: string, line: number, character: number) => ({
    path,
    line,
    character,
    end_line: line,
    end_character: character + 6,
    inside: true,
    text: "fn helper() {}",
  });

  /** The server, as the fake connection answers it; its calls kept. */
  const server = () => {
    const calls: { method: string; params: Record<string, unknown> }[] = [];
    const lines: Record<number, string> = {
      0: "fn main() {",
      1: "    helper();",
      2: "}",
      3: "fn helper() {}",
    };
    const call = async (
      method: string,
      params: Record<string, unknown> = {},
    ) => {
      if (!method.startsWith("lsp.")) throw new Error(`no backend: ${method}`);
      calls.push({ method, params });
      if (method === "lsp.status")
        return {
          state: "ready",
          server: "rust-analyzer",
          root: "",
          via: "direct",
          progress: [],
          ...(params.head ? { head: "a".repeat(40) } : {}),
        };
      if (
        typeof params.text === "string" &&
        lines[params.line as number] !== params.text
      )
        throw new Error(
          "this place is not known to the language server: its file differs from the review here",
        );
      if (method === "lsp.definition")
        return { locations: [location("src/a.rs", 3, 3)] };
      if (method === "lsp.references")
        return {
          locations: [location("src/a.rs", 3, 3), location("src/b.rs", 0, 3)],
        };
      if (method === "lsp.hover")
        return {
          hover: {
            kind: "markdown",
            value: "```rust\nfn helper()\n```\nHelps.",
          },
        };
      if (method === "lsp.symbols")
        return {
          symbols: [
            { ...location("src/a.rs", 3, 3), name: "helper", kind: "function" },
          ],
        };
      throw new Error(method);
    };
    return { calls, call };
  };

  const inspector = () => {
    const parts = new Map<string, CommandSet>();
    const sets = () => [...parts.values()];
    return {
      sets,
      registry: {
        set: (id: string, _view: string, set: CommandSet | null) => {
          if (set) parts.set(id, set);
          else parts.delete(id);
        },
        run: (input: string) =>
          void runInspectorCommand(
            sets().flatMap((set) => set.commands),
            input,
            sets().find((set) => set.line)?.line,
          ),
        has: () => false,
        prompt: () => {},
        help: () => {},
      },
    };
  };

  const view = () => document.querySelector<HTMLElement>(".diff-content-view")!;
  const press = async (key: string, init: KeyboardEventInit = {}) => {
    const target = view();
    target.focus();
    await act(async () => {
      target.dispatchEvent(
        new KeyboardEvent("keydown", {
          key,
          bubbles: true,
          cancelable: true,
          ...init,
        }),
      );
    });
  };
  /** The line Pierre draws as the cursor's, as "type:number". */
  const cursorAt = () => {
    const line = document
      .querySelector("[data-diff-entry-key] diffs-container")
      ?.shadowRoot?.querySelector(
        "[data-content] [data-line][data-editor-active-line]",
      );
    return line
      ? `${line.getAttribute("data-line-type")}:${line.getAttribute("data-line")}`
      : null;
  };
  /** Down to the line drawn as `wanted`, by j. */
  const downTo = async (wanted: string, settle: () => Promise<void>) => {
    for (let step = 0; step < 6 && cursorAt() !== wanted; step++) {
      await press("j");
      await settle();
    }
    expect(cursorAt()).toBe(wanted);
  };

  describe("the review's language server", () => {
    test("its state in the file's header; gd goes to the definition in the review and Ctrl+O comes back; Shift+F12 lists the references, one outside the diff opening in Files; Alt+H shows the hover; :symbol searches", async () => {
      const backend = server();
      const prompt = inspector();
      const opened: { path: string; line?: number }[] = [];
      const diff = await mountChangesDiff({
        entries: [a],
        patches,
        reviewCursor: true,
        onCreateAnnotation: () => {},
        inspectorCommands: prompt.registry,
        call: backend.call as never,
        onOpenFile: (target, at) =>
          opened.push({
            path: target.path,
            ...(at?.line !== undefined ? { line: at.line } : {}),
          }),
      });
      try {
        await diff.settle();
        const chip = view().querySelector(
          '[data-diff-entry-key="unstaged:src/a.rs"] .file-preview-lsp-status',
        );
        expect(chip?.textContent).toBe("rust-analyzer");
        expect(backend.calls[0]).toEqual({
          method: "lsp.status",
          params: {
            workspace_id: "workspace",
            path: "src/a.rs",
            root: "/repo",
            start: true,
            head: true,
          },
        });

        await act(async () => prompt.registry.run("unified"));
        await diff.settle();
        await downTo("change-addition:2", diff.settle);
        await press("^");
        await press("g");
        await press("d");
        await diff.settle();
        expect(
          backend.calls.find((each) => each.method === "lsp.definition")
            ?.params,
        ).toEqual({
          workspace_id: "workspace",
          path: "src/a.rs",
          root: "/repo",
          line: 1,
          character: 4,
          text: "    helper();",
        });
        // In the review: the line it shows.
        expect(cursorAt()).toBe("context:4");
        expect(opened).toEqual([]);
        await press("o", { ctrlKey: true });
        await diff.settle();
        expect(cursorAt()).toBe("change-addition:2");
        await press("i", { ctrlKey: true });
        await diff.settle();
        expect(cursorAt()).toBe("context:4");
        await press("o", { ctrlKey: true });
        await diff.settle();

        await press("F12", { shiftKey: true });
        await diff.settle();
        const items = [
          ...view().querySelectorAll<HTMLElement>(
            ".diff-lsp-panel .file-preview-lsp-item",
          ),
        ];
        expect(
          items.map(
            (item) =>
              item.querySelector(".file-preview-lsp-where")?.textContent,
          ),
        ).toEqual(["src/a.rs:4", "src/b.rs:1"]);
        await act(async () => items[1]!.click());
        await diff.settle();
        expect(opened).toEqual([{ path: "src/b.rs", line: 1 }]);

        await press("h", { altKey: true, code: "KeyH" });
        await diff.settle();
        const card = document.querySelector(".lsp-hover-card");
        expect(card?.querySelector(".cm-lsp-hover-code")?.textContent).toBe(
          "fn helper()",
        );

        await act(async () => prompt.registry.run("symbol hel"));
        await diff.settle();
        expect(
          view().querySelector(".diff-lsp-panel .file-preview-lsp-symbol")
            ?.textContent,
        ).toContain("helper");
        expect(
          backend.calls.find((each) => each.method === "lsp.symbols")?.params,
        ).toEqual({
          workspace_id: "workspace",
          path: "src/a.rs",
          root: "/repo",
          query: "hel",
        });
      } finally {
        await diff.unmount();
      }
    });

    test("a removed line not at its place asks nothing and says so; a line the server's file differs at says it is not known", async () => {
      const backend = server();
      const notify = spyOn(store, "notify");
      const diff = await mountChangesDiff({
        entries: [a],
        patches: {
          "unstaged:src/a.rs": patches["unstaged:src/a.rs"].replace(
            "+    helper();",
            "+    helper(1);",
          ),
        },
        reviewCursor: true,
        onCreateAnnotation: () => {},
        call: backend.call as never,
      });
      const said = () =>
        notify.mock.calls.map(
          (each) => (each[0] as { message: string }).message,
        );
      try {
        await diff.settle();
        await downTo("change-addition:2", diff.settle);
        await press("^");
        await press("g");
        await press("d");
        await diff.settle();
        expect(said()[said().length - 1]).toContain(
          "not known to the language server",
        );
        // The removed line facing it: its text is not there.
        await press("ArrowLeft");
        await press("0");
        await press("ArrowLeft");
        await diff.settle();
        expect(cursorAt()).toBe("change-deletion:2");
        const asked = backend.calls.length;
        await press("g");
        await press("d");
        await diff.settle();
        expect(said()[said().length - 1]).toBe(REMOVED_NOT_KNOWN);
        expect(backend.calls.length).toBe(asked);
      } finally {
        notify.mockRestore();
        await diff.unmount();
      }
    });
  });
}

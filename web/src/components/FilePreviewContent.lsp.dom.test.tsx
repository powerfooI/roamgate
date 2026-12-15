import { inIsolatedChild } from "../testIsolated";
import { expect, test } from "bun:test";

/*
 * The Files preview's language server: its state in the header, F12 and
 * Ctrl/Cmd-click to a definition (Alt with it: the split's other side),
 * Shift-F12's references list, `:symbol` and `:hover`, against a fake
 * connection answering lsp.*.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the Files preview's language server in an isolated DOM runtime",
    "ROAMGATE_PREVIEW_LSP_DOM_TEST",
    30_000,
  )
) {
  const { installTestDom } = await import("../testDom");
  const { previewEntry, previewFile, settlePreview } = await import(
    "./FilePreviewContent.testkit"
  );
  installTestDom();
  const { mock } = await import("bun:test");

  const asked: { method: string; params: Record<string, unknown> }[] = [];
  const location = (path: string, line: number, character: number) => ({
    path,
    line,
    character,
    end_line: line,
    end_character: character + 5,
    inside: true,
    text: `text of ${path}:${line + 1}`,
  });
  const answer = (method: string, params: Record<string, unknown>) => {
    asked.push({ method, params });
    switch (method) {
      case "lsp.status":
        return {
          state: "indexing",
          server: "rust-analyzer",
          root: "",
          via: "lspmux",
          progress: [{ title: "Indexing", message: "3/10", percentage: 30 }],
        };
      case "lsp.definition":
        return { locations: [location("src/b.rs", 2, 4)] };
      case "lsp.references":
        return {
          locations: [location("src/a.rs", 0, 3), location("src/b.rs", 6, 1)],
        };
      case "lsp.hover":
        return {
          hover: {
            kind: "markdown",
            value: "```rust\nfn hello()\n```\n\nSays `hello`.",
          },
        };
      case "lsp.symbols":
        return {
          symbols: [
            { ...location("src/b.rs", 2, 7), name: "hello", kind: "function" },
          ],
        };
      default:
        throw new Error(`unexpected ${method}`);
    }
  };
  const real = await import("../useReloadOnReconnect");
  const client = {
    connectionId: "legacy-default",
    isCurrent: () => true,
    acceptsServerGeneration: () => true,
    call: async (method: string, params: Record<string, unknown> = {}) =>
      answer(method, params),
  };
  mock.module("../useReloadOnReconnect", () => ({
    ...real,
    useLiveConnectionClient: () => client,
  }));
  const { store } = await import("../store");
  const told: string[] = [];
  store.notify = ((notice: { message: string }) => {
    told.push(notice.message);
  }) as typeof store.notify;
  const { act } = await import("react");
  const { createRoot } = await import("react-dom/client");
  const { FilePreviewContent, pathLikeEntry } = await import(
    "./FilePreviewContent"
  );

  async function until(check: () => boolean, what: string, ms = 3_000) {
    const deadline = Date.now() + ms;
    while (!check()) {
      if (Date.now() > deadline)
        throw new Error(`Timed out waiting for ${what}`);
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 10));
      });
    }
  }

  const source = "fn main() {\n    hello();\n}\n";

  async function mount(beside = false) {
    const calls: string[] = [];
    const host = document.createElement("div");
    document.body.append(host);
    const root = createRoot(host);
    await act(async () =>
      root.render(
        <FilePreviewContent
          entry={previewEntry("src/a.rs")}
          preview={previewFile("src/a.rs", source)}
          loading={false}
          error={null}
          onOpenFile={(file, fragment) =>
            calls.push(`open ${file} ${fragment}`)
          }
          {...(beside
            ? {
                onOpenFileBeside: (file: string, fragment?: string) =>
                  calls.push(`beside ${file} ${fragment}`),
              }
            : {})}
        />,
      ),
    );
    await act(settlePreview);
    await until(
      () => !!host.querySelector(".file-preview-code .cm-content"),
      "the source view",
    );
    const content = host.querySelector<HTMLElement>(
      ".file-preview-code .cm-content",
    )!;
    const key = (key: string, init: KeyboardEventInit = {}) =>
      act(async () => {
        content.dispatchEvent(
          new KeyboardEvent("keydown", {
            key,
            bubbles: true,
            cancelable: true,
            ...init,
          }),
        );
        await settlePreview();
      });
    const unmount = async () => {
      await act(async () => root.unmount());
      host.remove();
    };
    return { host, content, calls, key, unmount };
  }

  test("the server's state shows in the header, started with the file", async () => {
    asked.length = 0;
    const view = await mount();
    await until(
      () => !!view.host.querySelector(".file-preview-lsp-status"),
      "the state",
    );
    const chip = view.host.querySelector<HTMLElement>(
      ".file-preview-lsp-status",
    )!;
    expect(chip.textContent).toBe("rust-analyzer: indexing 30%");
    expect(chip.title).toContain("Indexing 3/10 30%");
    expect(chip.title).toContain("shared through lspmux");
    expect(asked[0]).toEqual({
      method: "lsp.status",
      params: { workspace_id: "w1", path: "src/a.rs", start: true },
    });
    await view.unmount();
  });

  test("F12 opens the definition after this place; Alt+F12 on the other side", async () => {
    const view = await mount(true);
    await until(
      () => !!view.host.querySelector(".file-preview-lsp-status"),
      "the state",
    );
    // The editor's keys come with its extension, loaded lazily.
    await until(() => {
      view.content.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Control", bubbles: true }),
      );
      return !!view.host.querySelector(".cm-lsp-link-mode");
    }, "the language server keys");
    asked.length = 0;
    await view.key("F12");
    await until(() => view.calls.length > 0, "the definition");
    expect(asked.map((call) => call.method)).toEqual(["lsp.definition"]);
    expect(asked[0]!.params).toEqual({
      workspace_id: "w1",
      path: "src/a.rs",
      line: 0,
      character: 0,
    });
    expect(view.calls).toEqual(["open src/b.rs L3C5"]);
    await view.key("F12", { altKey: true });
    await until(() => view.calls.length > 1, "the definition beside");
    expect(view.calls[1]).toBe("beside src/b.rs L3C5");
    await view.unmount();
  });

  test("Shift-F12 lists the references; a row opens its place", async () => {
    const view = await mount();
    await until(() => {
      view.content.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Control", bubbles: true }),
      );
      return !!view.host.querySelector(".cm-lsp-link-mode");
    }, "the language server keys");
    await view.key("F12", { shiftKey: true });
    await until(
      () => !!view.host.querySelector(".file-preview-lsp-panel"),
      "the references",
    );
    const panel = view.host.querySelector(".file-preview-lsp-panel")!;
    expect(panel.querySelector("header")?.textContent).toContain("References:");
    const rows = [...panel.querySelectorAll(".file-preview-lsp-item")];
    expect(rows.map((row) => row.textContent)).toEqual([
      "src/a.rs:1text of src/a.rs:1",
      "src/b.rs:7text of src/b.rs:7",
    ]);
    await act(async () => {
      (rows[1] as HTMLElement).click();
      await settlePreview();
    });
    expect(view.calls).toEqual(["open src/b.rs L7C2"]);
    await view.unmount();
  });

  test("a path the server answers takes the form the file was opened by", () => {
    expect(pathLikeEntry("src/b.rs", "/repo/src/a.rs", "src/a.rs")).toBe(
      "/repo/src/b.rs",
    );
    expect(
      pathLikeEntry("src/b.rs", "/repo/src/a.rs", "/repo/src/a.rs", "/repo"),
    ).toBe("/repo/src/b.rs");
    expect(pathLikeEntry("src/b.rs", "src/a.rs", "src/a.rs")).toBe("src/b.rs");
    expect(pathLikeEntry("/usr/x.h", "/repo/a.c", "a.c")).toBe("/usr/x.h");
  });

  test("the shortcuts are data: a key rebound runs the command, `:` and `?` in the source list them", async () => {
    const prefs = await import("../shortcutPreferences");
    const view = await mount();
    await until(
      () => !!view.host.querySelector(".file-preview-lsp-status"),
      "the state",
    );
    // `:` in the source with Vim keys: the viewer's prompt, every command
    // listed at once, with what it does and its argument.
    view.content.focus();
    await view.key(":");
    const prompt = view.host.querySelector<HTMLInputElement>(".review-cmd");
    expect(prompt).not.toBeNull();
    expect(document.activeElement).toBe(prompt);
    const listed = [...view.host.querySelectorAll(".wild-item")];
    const names = listed.map((item) => item.firstChild?.textContent);
    for (const name of ["def", "refs", "symbol", "hover", "help", "map"])
      expect(names).toContain(name);
    const symbol = listed.find(
      (item) => item.firstChild?.textContent === "symbol",
    );
    expect(symbol?.querySelector(".wild-usage")?.textContent).toBe("[name]");
    expect(view.host.querySelector(".cm-vim-panel")).toBeNull();
    await act(async () => {
      prompt!.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Escape",
          bubbles: true,
          cancelable: true,
        }),
      );
    });
    expect(view.host.querySelector(".review-cmd")).toBeNull();
    // `?`: the viewer's list, its shortcuts with their keys first.
    view.content.focus();
    await view.key("?");
    const list = document.querySelector(".shortcut-help");
    expect(list?.textContent).toContain("Files viewer");
    expect(list?.textContent).toContain("Go to the definition");
    await act(async () => {
      document.activeElement?.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Escape",
          bubbles: true,
          cancelable: true,
        }),
      );
    });
    expect(document.querySelector(".shortcut-help")).toBeNull();
    // Rebound: Alt+D goes to the definition, F12 no longer does.
    prefs.rebindShortcut("files.definition", ["Alt+D"]);
    try {
      asked.length = 0;
      view.content.focus();
      await view.key("F12");
      await view.key("d", { code: "KeyD", altKey: true });
      await until(() => view.calls.length > 0, "the definition");
      expect(asked.map((call) => call.method)).toEqual(["lsp.definition"]);
      expect(view.calls).toEqual(["open src/b.rs L3C5"]);
    } finally {
      prefs.resetAllShortcuts();
      await view.unmount();
    }
  });
}

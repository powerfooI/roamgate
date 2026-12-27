import { afterAll, afterEach, expect, mock, spyOn, test } from "bun:test";
import { inIsolatedChild } from "../testIsolated";
import type { Checkout } from "./NativeWorkspaceForm";

if (
  inIsolatedChild(
    import.meta.path,
    "Native Chat worktree creation",
    "ROAMGATE_NATIVE_WORKTREE_FORM_TEST",
    30000,
  )
) {
  const { installTestDom } = await import("../testDom");
  const dom = installTestDom({
    extra: { location: new URL("http://localhost/") },
  });
  afterAll(() => dom.restore());
  afterEach(() => mock.restore());
  const { act } = await import("react");
  const { createRoot } = await import("react-dom/client");
  const { NativeWorkspaceForm } = await import("./NativeWorkspaceForm");
  const { default: NativeApp } = await import("../NativeApp");
  const names = await import("../luckyName");
  const { bridge } = await import("../api");
  const tree = {
    workspace: "/demo/Maple",
    cwd: "/demo/Maple",
    agent: "pi",
    branch: null,
  };

  async function form(
    view = (
      <NativeWorkspaceForm
        agents={[{ id: "pi", label: "Pi" }]}
        worktrees={[
          tree,
          { ...tree, cwd: "/demo/Maple-docs-api", branch: "docs/api" },
        ]}
        creation={{ kind: "worktree", tree }}
        open={() => {}}
      />
    ),
  ) {
    const element = document.createElement("div");
    document.body.appendChild(element);
    const root = createRoot(element);
    await act(async () => {
      root.render(view);
    });
    function input() {
      return element.querySelector<HTMLInputElement>(
        "#worktree-branch, #project-folder",
      )!;
    }
    function button(text: string) {
      return [...element.querySelectorAll("button")].find(
        (el) => el.textContent?.trim() === text,
      )!;
    }
    return {
      element,
      input,
      button,
      click: (text: string) => act(async () => button(text).click()),
      edit: (value: string) =>
        act(async () => {
          Object.getOwnPropertyDescriptor(
            HTMLInputElement.prototype,
            "value",
          )!.set!.call(input(), value);
          input().dispatchEvent(new Event("input", { bubbles: true }));
        }),
      close: async () => {
        await act(async () => root.unmount());
        element.remove();
      },
    };
  }

  function catalog(worktrees: Checkout[]) {
    spyOn(bridge, "onStatus").mockImplementation((callback) => {
      callback("connected");
      return () => {};
    });
    return spyOn(bridge, "call")
      .mockResolvedValueOnce({
        agents: [
          { id: "codex", label: "Codex" },
          { id: "pi", label: "Pi" },
        ],
        chats: [],
        worktrees,
      })
      .mockRejectedValue(new Error("Stop after submitting"));
  }

  test("New workspace lists only roots and uses the selected folder's branch form and agent", async () => {
    const other = {
      ...tree,
      cwd: "/other/Maple",
      workspace: "/other/Maple",
      agent: "codex",
    };
    const call = catalog([
      other,
      tree,
      { ...tree, cwd: "/demo/Maple-docs", branch: "docs" },
    ]);
    spyOn(names, "luckyWorktreeBranchName").mockResolvedValue("blue-fox");
    const view = await form(<NativeApp />);
    try {
      await view.click("New workspace");
      const roots = () =>
        view.element.querySelectorAll<HTMLButtonElement>(
          ".workspace-folders button",
        );
      expect([...roots()].map((el) => el.title)).toEqual([other.cwd, tree.cwd]);
      await act(async () => roots()[0].click());
      expect(
        view.element.querySelector<HTMLInputElement>("input:checked")?.value,
      ).toBe("codex");
      await view.edit("my-draft");
      await view.click("Back");
      await act(async () => roots()[1].click());
      expect(view.input().value).toBe("blue-fox");
      expect(view.button("New branch").getAttribute("aria-pressed")).toBe(
        "true",
      );
      expect(call).toHaveBeenCalledTimes(1);
      await view.click("Create worktree");
      expect(call.mock.calls[1]?.[1]).toEqual({
        op: "create_worktree",
        workspace: tree.workspace,
        branch: "blue-fox",
        agent: "pi",
      });
    } finally {
      await view.close();
    }
  });

  test("Add folder routes a registered root to New branch and a new path to Create workspace", async () => {
    const call = catalog([tree]);
    spyOn(names, "luckyWorktreeBranchName").mockResolvedValue("blue-fox");
    const view = await form(<NativeApp />);
    try {
      await view.click("Add folder");
      await view.edit(tree.cwd + "/");
      await view.click("New branch");
      expect(view.input().value).toBe("blue-fox");
      expect(call).toHaveBeenCalledTimes(1);
      await view.click("Back");
      await view.click("Add folder");
      await view.edit("/demo/Orchard");
      await view.click("Create workspace");
      expect(call.mock.calls[1]?.[1]).toEqual({
        op: "create",
        cwd: "/demo/Orchard",
        agent: "codex",
      });
    } finally {
      await view.close();
    }
  });

  test("the first workspace skips the empty folder list", async () => {
    catalog([]);
    const view = await form(<NativeApp />);
    try {
      expect(view.input().id).toBe("project-folder");
      await view.click("New workspace");
      expect(view.input().id).toBe("project-folder");
      expect(view.element.querySelector(".workspace-folders")).toBeNull();
    } finally {
      await view.close();
    }
  });

  test("the suggestion is immediately usable and Shuffle submits the new name", async () => {
    spyOn(names, "luckyWorktreeBranchName")
      .mockResolvedValueOnce("quiet-otter")
      .mockResolvedValueOnce("bright-fox");
    const call = spyOn(bridge, "call").mockResolvedValue({});
    const view = await form();
    try {
      expect(view.input().value).toBe("quiet-otter");
      expect(view.button("Create worktree").disabled).toBe(false);
      await view.click("Shuffle");
      expect(view.input().value).toBe("bright-fox");
      expect(view.element.textContent).toContain("Maple-bright-fox");
      await view.click("Create worktree");
      expect(call.mock.calls[0]?.[1]).toEqual({
        op: "create_worktree",
        workspace: tree.workspace,
        branch: "bright-fox",
        agent: "pi",
      });
    } finally {
      await view.close();
    }
  });

  test("typing beats a late suggestion and switching modes keeps both drafts", async () => {
    let resolve!: (value: string) => void;
    spyOn(names, "luckyWorktreeBranchName").mockImplementation(
      () =>
        new Promise<string>((done) => {
          resolve = done;
        }),
    );
    const call = spyOn(bridge, "call").mockResolvedValue({});
    const view = await form();
    try {
      await view.edit("docs-api");
      expect(view.button("Create worktree").disabled).toBe(true);
      expect(view.input().getAttribute("aria-invalid")).toBe("true");
      await view.edit("feature/search");
      await act(async () => resolve("quiet-otter"));
      expect(view.element.textContent).toContain("Maple-feature-search");
      await view.click("Link existing");
      await view.edit("/demo/docs");
      await view.click("New branch");
      expect(view.input().value).toBe("feature/search");
      await view.click("Link existing");
      expect(view.input().value).toBe("/demo/docs");
      await view.click("Link worktree");
      expect(call.mock.calls[0]?.[1]).toEqual({
        op: "create_worktree",
        workspace: tree.workspace,
        cwd: "/demo/docs",
        agent: "pi",
      });
    } finally {
      await view.close();
    }
  });

  test("failed suggestions allow typing and a Git conflict can be shuffled away", async () => {
    spyOn(names, "luckyWorktreeBranchName")
      .mockRejectedValueOnce(new Error("offline"))
      .mockResolvedValueOnce("silver-fox");
    spyOn(bridge, "call").mockRejectedValueOnce(
      new Error("fatal: a branch named 'reserved' already exists"),
    );
    const view = await form();
    try {
      expect(view.button("Create worktree").disabled).toBe(true);
      await view.edit("reserved");
      await view.click("Create worktree");
      expect(
        view.element.querySelector('[role="alert"]')?.textContent,
      ).toContain("use Shuffle");
      expect(view.button("Create worktree").disabled).toBe(true);
      await view.click("Shuffle");
      expect(view.input().value).toBe("silver-fox");
      expect(view.button("Create worktree").disabled).toBe(false);
      expect(view.element.querySelector('[role="alert"]')).toBeNull();
    } finally {
      await view.close();
    }
  });
}

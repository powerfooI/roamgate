import { afterAll, expect, test } from "bun:test";
import { inIsolatedChild } from "../testIsolated";
import type { Message } from "./localChatFeed";

if (
  inIsolatedChild(
    import.meta.path,
    "Native Chat tool activity",
    "ROAMGATE_LOCAL_TOOLS_DOM_TEST",
    30000,
  )
) {
  const { installTestDom } = await import("../testDom");
  const dom = installTestDom();
  afterAll(() => dom.restore());
  const { act } = await import("react");
  const { createRoot } = await import("react-dom/client");
  const { groupTools, LocalTools } = await import("./LocalTools");
  const command: Message = {
    role: "tool",
    id: "a",
    text: "Bash",
    status: "running",
    input: { command: "bun test" },
  };
  const edit: Message = {
    role: "tool",
    id: "b",
    text: "Edit",
    status: "done",
    input: { file_path: "demo.ts", old_string: "old", new_string: "new" },
  };
  const answer: Message = { role: "assistant", text: "Next" };

  test("an assistant explanation separates groups even for reused tool ids", () => {
    expect(groupTools([command, edit, answer, command])).toEqual([
      [command, edit],
      answer,
      [command],
    ]);
  });

  test("running calls keep disclosure state, output is inert, collapsed groups retain failures", async () => {
    const container = document.createElement("div");
    const root = createRoot(container);
    const draw = async (tools: Message[]) =>
      act(async () => root.render(<LocalTools tools={tools} />));
    const click = async (selector: string) =>
      act(async () =>
        container.querySelector<HTMLButtonElement>(selector)!.click(),
      );
    try {
      await draw([command]);
      await click(".local-tool-row");
      expect(container.textContent).toContain("Waiting for output");
      const failed: Message = {
        ...command,
        status: "failed",
        duration_ms: 1500,
        error: true,
        output: "<img src=x>",
        output_truncated: true,
      };
      await draw([failed, edit]);
      expect(container.textContent).toContain("1.5 s");
      expect(container.textContent).toContain("<img src=x>");
      expect(container.textContent).toContain("Output truncated");
      expect(container.querySelector("img")).toBeNull();
      await click(".is-done .local-tool-row");
      expect(
        container.querySelector(".chat-file-edit-added")?.textContent,
      ).toBe("+1");
      await click(".local-tool-group");
      expect(container.textContent).toContain("1 failed");
      expect(container.querySelector(".local-tool-row")).toBeNull();
    } finally {
      await act(async () => root.unmount());
    }
  });

  test("a multi-file patch previews hunks without claiming a failed edit was applied", async () => {
    const patch =
      "*** Begin Patch\n*** Update File: a.ts\n@@ -3 +3 @@\n-old\n+new\n*** Add File: b.ts\n+line\n*** End Patch";
    const container = document.createElement("div");
    const root = createRoot(container);
    try {
      await act(async () =>
        root.render(
          <LocalTools
            tools={[
              {
                ...edit,
                text: "apply_patch",
                input: { input: patch },
                error: true,
                status: "failed",
              },
            ]}
          />,
        ),
      );
      await act(async () => container.querySelector("button")!.click());
      expect(container.querySelectorAll(".chat-file-edit")).toHaveLength(2);
      expect(
        container.querySelector(".chat-file-edit-removed")?.textContent,
      ).toBe("-1");
      expect(container.querySelector(".chat-file-edit-verb")?.textContent).toBe(
        "Change to",
      );
    } finally {
      await act(async () => root.unmount());
    }
  });
}

import { expect, test } from "bun:test";
import TOOL_CATALOG from "../../../contract/tools/catalog.json";
import { rangerSystemPrompt, rangerTools } from "./ranger-tools";
import { callWorkTool, workTools } from "./work-tools";

const read = async () => ({ text: "" });

test("Ranger's work tools are the catalog's, offered only with a handler", () => {
  const names = workTools.map((tool) => tool.name);
  expect(names).toEqual(["work_boards", "work_items", "work_item"]);
  for (const tool of workTools) {
    const entry = TOOL_CATALOG.tables.ranger.tools.find(
      (each) => each.name === tool.name,
    )!;
    expect(tool.description).toBe(entry.description);
    expect(tool.parameters).toEqual(entry.input_schema as never);
  }
  expect(
    rangerTools({ read }, false).some((tool) => tool.name.startsWith("work_")),
  ).toBe(false);
  const offered = rangerTools(
    { read, work: async () => ({ text: "listed" }) },
    false,
  ).filter((tool) => tool.name.startsWith("work_"));
  expect(offered.map((tool) => tool.name)).toEqual(names);
  for (const tool of offered) {
    expect(tool.replay).toBe("safe");
    expect(tool.sequential).toBe(false);
  }
  expect(rangerSystemPrompt(false)).toContain("work_boards");
});

test("a work tool runs its kind with checked parameters, its failures masked", async () => {
  const seen: unknown[] = [];
  const handle = async (kind: string, params: Record<string, unknown>) => {
    seen.push([kind, params]);
    return { text: "listed" };
  };
  expect(
    await callWorkTool("work_items", { project: "gym", open: true }, handle),
  ).toEqual({ text: "listed" });
  expect(seen).toEqual([["items", { project: "gym", open: true }]]);
  await expect(
    callWorkTool("work_items", { owner: "desktop/w1:p1" }, handle),
  ).rejects.toThrow("Invalid work board tool parameters.");
  await expect(
    callWorkTool("work_boards", {}, async () => {
      throw new Error("socket gone");
    }),
  ).rejects.toThrow("The Work board is unavailable right now.");
});

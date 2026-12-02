import type { TSchema } from "typebox";
import { Value } from "typebox/value";
import TOOL_CATALOG from "../../../contract/tools/catalog.json";
import { AssistantUserError, surfaceAssistantUserError } from "./errors";
import type { WorkspaceToolResult } from "./tools";

/**
 * Ranger's tools over the Work board (roamgate-assistant's work_tools):
 * read-only, each one `work_list` call the core runs for the user. Their
 * names, descriptions and schemas are the tool catalog's `ranger` table.
 */

const KINDS = {
  work_boards: "boards",
  work_items: "items",
  work_item: "item",
} as const;

type WorkToolName = keyof typeof KINDS;
export type WorkToolKind = (typeof KINDS)[WorkToolName];

export const workTools: {
  kind: WorkToolKind;
  name: WorkToolName;
  description: string;
  parameters: TSchema;
}[] = (Object.keys(KINDS) as WorkToolName[]).map((name) => {
  const entry = TOOL_CATALOG.tables.ranger.tools.find(
    (tool) => tool.name === name,
  );
  if (!entry) throw new Error(`the catalog has no Ranger tool ${name}`);
  return {
    kind: KINDS[name],
    name,
    description: entry.description,
    parameters: entry.input_schema as unknown as TSchema,
  };
});

export type WorkToolHandler = (
  kind: WorkToolKind,
  params: Record<string, unknown>,
  signal?: AbortSignal,
) => Promise<WorkspaceToolResult>;

/** Validates and runs one work tool, surfacing only safe errors. */
export async function callWorkTool(
  name: string,
  params: unknown,
  handle: WorkToolHandler,
  signal?: AbortSignal,
): Promise<WorkspaceToolResult> {
  const tool = workTools.find((entry) => entry.name === name);
  if (!tool) throw new Error("Unknown work board tool.");
  if (!Value.Check(tool.parameters, params))
    throw new AssistantUserError("Invalid work board tool parameters.");
  try {
    signal?.throwIfAborted();
    const result = await handle(
      tool.kind,
      params as Record<string, unknown>,
      signal,
    );
    signal?.throwIfAborted();
    return result;
  } catch (error) {
    surfaceAssistantUserError(
      error,
      "The Work board is unavailable right now.",
    );
  }
}

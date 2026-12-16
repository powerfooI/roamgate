import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { renderVectors, VECTORS_PATH } from "./mod-tool-requests";

test("the mod's tool vectors are what the mod gives", () => {
  expect(readFileSync(VECTORS_PATH, "utf8")).toBe(renderVectors());
});

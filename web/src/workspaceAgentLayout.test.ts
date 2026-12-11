import { describe, expect, test } from "bun:test";
import {
  parseShowAllTabs,
  parseWorkspaceAgentLayout,
} from "./workspaceAgentLayout";

describe("workspace Agent layout preference", () => {
  test("defaults to nested and accepts the separate and compact modes", () => {
    expect(parseWorkspaceAgentLayout(null)).toBe("nested");
    expect(parseWorkspaceAgentLayout("nested")).toBe("nested");
    expect(parseWorkspaceAgentLayout("invalid")).toBe("nested");
    expect(parseWorkspaceAgentLayout("separate")).toBe("separate");
    expect(parseWorkspaceAgentLayout("compact")).toBe("compact");
  });
});

describe("parseShowAllTabs", () => {
  test("is true only for the string true", () => {
    expect(parseShowAllTabs("true")).toBe(true);
    for (const value of [null, undefined, "", "false", "1"]) {
      expect(parseShowAllTabs(value)).toBe(false);
    }
  });
});

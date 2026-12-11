import { describe, expect, test } from "bun:test";
import type { Tab } from "./types";
import { parseShowAllTabs } from "./workspaceAgentLayout";
import { workspaceTabRows } from "./workspaceTabRows";

const tab = (
  tab_id: string,
  workspace_id: string,
  number: number,
  label = "",
): Tab => ({
  tab_id,
  workspace_id,
  number,
  label,
  focused: false,
  pane_count: 1,
  agent_status: "unknown",
});

const pane = (
  pane_id: string,
  tab_id: string,
  extra: {
    agent?: string;
    cwd?: string;
    foreground_cwd?: string;
    focused?: boolean;
  } = {},
) => ({ pane_id, tab_id, focused: false, ...extra });

describe("workspace tab rows", () => {
  test("lists only tabs without agent panes, sorted by number", () => {
    const rows = workspaceTabRows(
      [tab("t1", "w1", 1), tab("t3", "w1", 3), tab("t2", "w1", 2)],
      [pane("p1", "t1", { agent: "claude" }), pane("p2", "t1")],
    );
    expect(rows.get("w1")?.map((row) => row.tabId)).toEqual(["t2", "t3"]);
  });

  test("titles use the meaningful label and the focused pane folder", () => {
    const row = workspaceTabRows(
      [tab("t1", "w1", 1, "server")],
      [
        pane("p1", "t1", { cwd: "/home/x/other" }),
        pane("p2", "t1", {
          cwd: "/home/x/roamgate",
          foreground_cwd: "/home/x/roamgate/web",
          focused: true,
        }),
      ],
    ).get("w1")?.[0];
    expect(row?.title).toBe("server · web");
    expect(row?.paneId).toBe("p2");
    expect(row?.paneIds).toEqual(["p1", "p2"]);
  });

  test("numeric labels fall back to Tab N without a folder when no cwd", () => {
    const rows = workspaceTabRows(
      [tab("t1", "w1", 2, "2"), tab("t2", "w1", 2, "Tab 2")],
      [pane("p1", "t1"), pane("p2", "t2")],
    ).get("w1");
    expect(rows?.map((row) => row.title)).toEqual(["Tab 2", "Tab 2"]);
  });

  test("a tab with no panes still gets a row", () => {
    const row = workspaceTabRows([tab("t1", "w1", 4)], []).get("w1")?.[0];
    expect(row).toMatchObject({ paneId: undefined, paneIds: [] });
    expect(row?.title).toBe("Tab 4");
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

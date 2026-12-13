import { describe, expect, test } from "bun:test";
import type { Tab } from "./types";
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
  test("lists only tabs without agent panes, in tab order", () => {
    const rows = workspaceTabRows(
      [tab("t1", "w1", 1), tab("t3", "w1", 3), tab("t2", "w1", 2)],
      [pane("p1", "t1", { agent: "claude" }), pane("p2", "t1")],
    );
    expect(rows.get("w1")?.map((row) => row.tabId)).toEqual(["t3", "t2"]);
  });

  test("numbers tabs within their workspace, as the tab bar does", () => {
    // Herdr numbers tabs across all workspaces; labels count within one.
    const rows = workspaceTabRows(
      [
        tab("t1", "w1", 1, "1"),
        tab("t3", "w2", 3, "1"),
        tab("t4", "w2", 4, "2"),
        tab("t5", "w2", 5, "server"),
      ],
      [],
    ).get("w2");
    expect(rows?.map((row) => [row.number, row.title])).toEqual([
      [1, "Tab 1"],
      [2, "Tab 2"],
      [3, "server"],
    ]);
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
  });

  test("gives a repeated numeric label its own positional number", () => {
    const rows = workspaceTabRows(
      [tab("t1", "w1", 1, "1"), tab("t2", "w1", 2, "1")],
      [pane("p1", "t1"), pane("p2", "t2")],
    ).get("w1");
    expect(rows?.map(({ number, title }) => [number, title])).toEqual([
      [1, "Tab 1"],
      [2, "1"],
    ]);
  });

  test("a tab with no panes still gets a row", () => {
    const row = workspaceTabRows([tab("t1", "w1", 4)], []).get("w1")?.[0];
    expect(row).toMatchObject({ tabId: "t1", title: "Tab 1" });
  });
});

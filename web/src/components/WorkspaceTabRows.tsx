import { SquareTerminal } from "lucide-react";
import type { WorkspaceTabRow } from "../workspaceTabRows";
import { focusTreeItem, treeKeyboardAction } from "./treeKeyboard";
import { TREE_DEPTH_INDENT } from "./treeIndent";
import "./WorkspaceTabRows.css";

/** A tab that holds no agent, listed under its workspace like a nested agent. */
export function TabRow({
  row,
  depth,
  selected,
  onActivate,
}: {
  row: WorkspaceTabRow;
  depth: number;
  selected: boolean;
  onActivate: () => void;
}) {
  return (
    <div
      className={`agent-row is-nested workspace-tab-row ${
        selected ? "is-selected" : ""
      }`}
      style={{ marginLeft: TREE_DEPTH_INDENT + depth * TREE_DEPTH_INDENT }}
      role="treeitem"
      tabIndex={selected ? 0 : -1}
      aria-level={depth + 1}
      aria-selected={selected}
      title={`Tab ${row.number}: ${row.title}`}
      aria-label={`Tab ${row.number}, ${row.title}`}
      onClick={onActivate}
      onKeyDown={(event) => {
        if (event.target !== event.currentTarget) return;
        const action = treeKeyboardAction(event.key, event.shiftKey);
        if (!action) return;
        if (action === "activate") {
          event.preventDefault();
          event.stopPropagation();
          onActivate();
        } else if (
          action === "next" ||
          action === "previous" ||
          action === "first" ||
          action === "last"
        ) {
          event.preventDefault();
          focusTreeItem(event.currentTarget, action);
        } else if (action === "expand" || action === "collapse") {
          event.preventDefault();
          focusTreeItem(
            event.currentTarget,
            action === "expand" ? "next" : "previous",
          );
        }
      }}
    >
      <SquareTerminal className="workspace-tab-row-icon" size={14} />
      <div className="agent-info">
        <div className="agent-title">
          <span className="agent-title-label">{row.title}</span>
        </div>
      </div>
    </div>
  );
}

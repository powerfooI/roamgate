import { SlidersHorizontal } from "lucide-react";
import { useState } from "react";
import { useLayoutPreferences } from "../layoutPreferences";
import { useSystemBack } from "../systemBack";
import type { WorkspaceAgentLayout } from "../workspaceAgentLayout";
import { Popover, PopoverContent, PopoverTrigger } from "./ui/popover";
import "./WorkspaceViewOptions.css";

const layouts = [
  ["compact", "Compact", "M3 4h22M3 10h22M3 16h22"],
  ["nested", "Nested", "M3 4h22M3 10h1M10 10h15M3 16h1M10 16h15"],
  ["separate", "Separate", "M3 2h22M3 6h15M3 14h22M3 18h15"],
] as const;

const tabDisplays = [
  [false, "Inline"],
  [true, "Expanded"],
] as const;

export function WorkspaceViewOptions({
  layout,
  onLayoutChange,
  expanded,
  onExpandedChange,
}: {
  layout: WorkspaceAgentLayout;
  onLayoutChange: (value: WorkspaceAgentLayout) => void;
  expanded: boolean;
  onExpandedChange: (value: boolean) => void;
}) {
  const [open, setOpen] = useState(false);
  const { mobile } = useLayoutPreferences();
  useSystemBack(open, () => setOpen(false), "popup");

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <button
          type="button"
          className="panel-add panel-action-icon workspace-view-trigger"
          aria-label="Workspace view options"
          title="Workspace view options"
        >
          <SlidersHorizontal size={14} aria-hidden="true" />
        </button>
      </PopoverTrigger>
      <PopoverContent
        className="workspace-view-options"
        aria-label="Workspace view options"
        side={mobile ? "bottom" : "right"}
        sideOffset={mobile ? 6 : 20}
        align={mobile ? "end" : "start"}
        alignOffset={mobile ? 0 : -14}
        collisionPadding={8}
        onEscapeKeyDown={(event) => event.stopPropagation()}
      >
        <fieldset>
          <legend>Agent layout</legend>
          {layouts.map(([id, label, lines]) => (
            <label key={id}>
              <input
                type="radio"
                name="agent-layout"
                value={id}
                checked={layout === id}
                tabIndex={layout === id ? 0 : -1}
                onChange={() => onLayoutChange(id)}
              />
              <span>
                <svg viewBox="0 0 28 20" aria-hidden="true">
                  <path d={lines} />
                </svg>
                {label}
              </span>
            </label>
          ))}
        </fieldset>
        <fieldset disabled={layout === "compact"}>
          <legend>Tab display</legend>
          {tabDisplays.map(([value, label]) => (
            <label key={label}>
              <input
                type="radio"
                name="tab-display"
                value={label}
                checked={expanded === value}
                onChange={() => onExpandedChange(value)}
              />
              <span>{label}</span>
            </label>
          ))}
        </fieldset>
      </PopoverContent>
    </Popover>
  );
}

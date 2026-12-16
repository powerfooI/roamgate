import { ThemedSelect } from "./ThemedSelect";
import {
  type DesktopStyle,
  type LayoutMode,
  MOBILE_BREAKPOINT_MAX,
  MOBILE_BREAKPOINT_MIN,
  type SidebarOrder,
  updateLayoutPreferences,
  useLayoutPreferences,
} from "../layoutPreferences";
import "./LayoutSettings.css";

export function LayoutSettings() {
  const { preferences, mobile, urlOverride } = useLayoutPreferences();
  return (
    <div className="layout-preferences">
      <label>
        <span>Display mode</span>
        <ThemedSelect
          aria-label="Display mode"
          value={urlOverride ?? preferences.mode}
          options={[
            { value: "auto", label: "Automatic" },
            { value: "mobile", label: "Mobile" },
            { value: "desktop", label: "Desktop" },
          ]}
          onChange={(mode) =>
            updateLayoutPreferences({ mode: mode as LayoutMode })
          }
        />
      </label>
      <p className="muted">
        Using {mobile ? "mobile" : "desktop"} layout
        {urlOverride ? " (URL override)" : ""}. Bookmark with ?layout=mobile or
        ?layout=desktop to force a layout.
      </p>
      <label>
        <span>Desktop style</span>
        <ThemedSelect
          aria-label="Desktop style"
          value={preferences.desktopStyle}
          options={[
            { value: "standard", label: "Standard" },
            { value: "flat", label: "Flat" },
          ]}
          onChange={(desktopStyle) =>
            updateLayoutPreferences({
              desktopStyle: desktopStyle as DesktopStyle,
            })
          }
        />
      </label>
      <p className="muted">
        Flat runs the panes edge to edge with square corners.
      </p>
      {mobile ? null : (
        <>
          <label>
            <span>Open the inspector expanded</span>
            <input
              type="checkbox"
              checked={preferences.inspectorOpensExpanded}
              onChange={(event) =>
                updateLayoutPreferences({
                  inspectorOpensExpanded: event.currentTarget.checked,
                })
              }
            />
          </label>
          <p className="muted">
            Each time the inspector opens it covers the workspace; Restore
            Inspector dock puts it back in its dock until it closes.
          </p>
        </>
      )}
      <label>
        <span>Mobile up to (px)</span>
        <input
          key={preferences.mobileBreakpoint}
          type="number"
          min={MOBILE_BREAKPOINT_MIN}
          max={MOBILE_BREAKPOINT_MAX}
          step={1}
          defaultValue={preferences.mobileBreakpoint}
          onBlur={(event) => {
            if (
              event.currentTarget.value &&
              event.currentTarget.validity.valid
            ) {
              updateLayoutPreferences({
                mobileBreakpoint: event.currentTarget.valueAsNumber,
              });
            } else {
              event.currentTarget.value = String(preferences.mobileBreakpoint);
            }
          }}
          onKeyDown={(event) => {
            if (event.key === "Enter") event.currentTarget.blur();
          }}
        />
      </label>
      {(["mobile", "desktop"] as const).map((view) => (
        <label key={view}>
          <span>{view === "mobile" ? "Mobile" : "Desktop"} sidebar</span>
          <ThemedSelect
            aria-label={`${view === "mobile" ? "Mobile" : "Desktop"} sidebar`}
            value={preferences[`${view}SidebarOrder`]}
            options={[
              { value: "agents-first", label: "Agents on top" },
              { value: "workspaces-first", label: "Workspaces on top" },
            ]}
            onChange={(order) =>
              updateLayoutPreferences({
                [`${view}SidebarOrder`]: order as SidebarOrder,
              })
            }
          />
        </label>
      ))}
      <p className="muted">
        Sidebar order applies when Agents is set to Separate.
      </p>
    </div>
  );
}

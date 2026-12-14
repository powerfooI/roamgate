import {
  ALargeSmall,
  Check,
  Minus,
  Moon,
  Palette,
  Plus,
  Sun,
  SunMoon,
} from "lucide-react";
import type { Theme } from "../App";
import {
  ACCENT_OPTIONS,
  type AccentColor,
  clampUiScale,
  UI_SCALE_DEFAULT,
  UI_SCALE_MAX,
  UI_SCALE_MIN,
  UI_SCALE_STEP,
} from "../appearance";
import "./AppearanceSettings.css";

export type AppearanceSettingsProps = {
  theme: Theme;
  accentColor: AccentColor;
  uiScale: number;
  onThemeChange: (theme: Theme) => void;
  blackBackground: boolean;
  onBlackBackgroundChange: (blackBackground: boolean) => void;
  onAccentColorChange: (accentColor: AccentColor) => void;
  onUiScaleChange: (scale: number) => void;
};

function ThemePreview({ variant }: { variant: "light" | "dark" }) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 160 80"
      className={`configuration-preview is-${variant}`}
    >
      <rect width="160" height="80" fill="var(--preview-bg)" />
      <rect
        x="12"
        y="10"
        width="136"
        height="60"
        rx="5"
        fill="var(--preview-panel)"
      />
      <path
        stroke="currentColor"
        strokeWidth="3"
        strokeLinecap="round"
        opacity=".55"
        d="M20 18h.1m6 0h.1m6 0h.1M21 42h22m-22 8h16m-16 8h20"
      />
      <rect x="18" y="28" width="30" height="8" rx="2" fill="var(--accent)" />
      <rect
        x="54"
        y="25"
        width="88"
        height="39"
        rx="3"
        fill="var(--preview-terminal)"
      />
      <path
        fill="none"
        stroke="var(--accent)"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        d="m62 33 3 3-3 3m7 0h4"
      />
      <path
        stroke="currentColor"
        strokeWidth="3"
        strokeLinecap="round"
        opacity=".45"
        d="M63 47h46m-46 8h31"
      />
    </svg>
  );
}

export function AppearanceSettings(props: AppearanceSettingsProps) {
  const { theme, accentColor, uiScale } = props;
  return (
    <>
      <h2 className="configuration-theme-label">Theme</h2>
      <div className="configuration-themes" role="group" aria-label="Theme">
        {(
          [
            ["light", "Light", Sun],
            ["dark", "Dark", Moon],
            ["system", "System", SunMoon],
          ] as const
        ).map(([value, label, Icon]) => (
          <button
            key={value}
            type="button"
            aria-label={`Use ${value} theme`}
            aria-pressed={theme === value}
            onClick={() => props.onThemeChange(value)}
          >
            <span className="configuration-theme-preview">
              {value !== "dark" ? <ThemePreview variant="light" /> : null}
              {value !== "light" ? <ThemePreview variant="dark" /> : null}
            </span>
            <span className="configuration-theme-name">
              <Icon size={15} aria-hidden="true" />
              {label}
              {theme === value ? <Check size={15} aria-hidden="true" /> : null}
            </span>
          </button>
        ))}
      </div>
      <div className="config-preference-row">
        <span className="config-item-icon">
          <Moon size={15} />
        </span>
        <div className="config-item-copy">
          <strong>Black background</strong>
          <span>Pure black instead of blue-grey in the dark theme</span>
        </div>
        <button
          type="button"
          role="switch"
          aria-label="Black background"
          aria-checked={props.blackBackground}
          className={
            "settings-switch" + (props.blackBackground ? " is-on" : "")
          }
          onClick={() => props.onBlackBackgroundChange(!props.blackBackground)}
        >
          <span />
        </button>
      </div>
      <div className="config-preference-row">
        <span className="config-item-icon">
          <Palette size={15} />
        </span>
        <div className="config-item-copy">
          <strong>Accent color</strong>
          <span>
            {
              ACCENT_OPTIONS.find((option) => option.value === accentColor)
                ?.label
            }
          </span>
        </div>
        <div
          className="config-accent-control"
          role="radiogroup"
          aria-label="Accent color"
        >
          {ACCENT_OPTIONS.map((option, index) => (
            <button
              key={option.value}
              type="button"
              role="radio"
              data-accent={option.value}
              title={option.label}
              aria-label={option.label}
              aria-checked={accentColor === option.value}
              tabIndex={accentColor === option.value ? 0 : -1}
              className={accentColor === option.value ? "is-active" : ""}
              onClick={() => props.onAccentColorChange(option.value)}
              onKeyDown={(event) => {
                const direction = ["ArrowRight", "ArrowDown"].includes(
                  event.key,
                )
                  ? 1
                  : ["ArrowLeft", "ArrowUp"].includes(event.key)
                    ? -1
                    : 0;
                if (!direction) return;
                event.preventDefault();
                const next =
                  (index + direction + ACCENT_OPTIONS.length) %
                  ACCENT_OPTIONS.length;
                props.onAccentColorChange(ACCENT_OPTIONS[next].value);
                const buttons =
                  event.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>(
                    "button",
                  );
                buttons?.[next]?.focus();
              }}
            />
          ))}
        </div>
      </div>
      <div className="config-preference-row">
        <span className="config-item-icon">
          <ALargeSmall size={15} />
        </span>
        <div className="config-item-copy">
          <strong>Interface scale</strong>
          <span>Scale menus, panels, and dialogs</span>
        </div>
        <div
          className="config-scale-control"
          role="group"
          aria-label="Interface scale"
        >
          <button
            type="button"
            aria-label="Decrease interface scale"
            disabled={uiScale <= UI_SCALE_MIN}
            onClick={() =>
              props.onUiScaleChange(clampUiScale(uiScale - UI_SCALE_STEP))
            }
          >
            <Minus size={14} />
          </button>
          <button
            type="button"
            className="config-scale-value"
            aria-label={`Reset interface scale, currently ${uiScale}%`}
            disabled={uiScale === UI_SCALE_DEFAULT}
            onClick={() => props.onUiScaleChange(UI_SCALE_DEFAULT)}
          >
            {uiScale}%
          </button>
          <button
            type="button"
            aria-label="Increase interface scale"
            disabled={uiScale >= UI_SCALE_MAX}
            onClick={() =>
              props.onUiScaleChange(clampUiScale(uiScale + UI_SCALE_STEP))
            }
          >
            <Plus size={14} />
          </button>
        </div>
      </div>
    </>
  );
}

import { Suspense, useEffect, useRef, useState, type MouseEvent } from "react";
import {
  ALargeSmall,
  Bell,
  ChevronRight,
  Download,
  GitBranch,
  Keyboard,
  LayoutDashboard,
  MessageSquare,
  Minus,
  Moon,
  Option,
  Palette,
  Plus,
  Smartphone,
  SquareTerminal,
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
import { appSettingsOpener } from "../androidAppSettings";
import { lazyWithReload } from "../lazyWithReload";
import { setPaneJumpScope, usePaneJumpScope } from "../paneJumpScope";
import { setDefaultPaneView, useDefaultPaneView } from "../paneView";
import { setVimKeys, useVimKeys } from "../vimKeys";
import { shortcutLabel } from "../shortcutPreferences";
import {
  mobileTerminalShortcutCount,
  type MobileTerminalShortcutRows,
  type MobileTerminalSideShortcuts,
} from "../mobileTerminalShortcuts";
import { detectShortcutPlatform } from "../shortcutBindings";
import { shallowEqual, store, useStoreSelector } from "../store";
import {
  setTerminalOptionAsMeta,
  useTerminalOptionAsMeta,
} from "../terminalOptionKey";
import type {
  CustomTerminalTheme,
  TerminalThemeSelection,
} from "../terminalThemes";
import {
  connectionClientScopeKey,
  useConnectionClient,
} from "../useConnectionClient";
import { AgentIntegrationsSettings } from "./AgentIntegrationsSettings";
import { AgyPluginSettings } from "./AgyPluginSettings";
import { ClaudeModSettings } from "./ClaudeModSettings";
import { AgentAutoRenameSettings } from "./AgentAutoRenameSettings";
import { ClaudeStartSettings } from "./ClaudeStartSettings";
import { ConversationIdleSettings } from "./ConversationIdleSettings";
import { TrustedFoldersSettings } from "./TrustedFoldersSettings";
import { useNodeHome } from "./NodeHomeStatus";
import { LimitResumeSettings } from "./LimitResumeSettings";
import { AgentProfilesSettings } from "./AgentProfilesSettings";
import { AutoSyncRepositoriesDialog } from "./AutoSyncRepositoriesDialog";
import { CloseButton } from "./CloseButton";
import { TerminalTransportSettings } from "./TerminalTransportSettings";
import { ConfigurationLoadingDialog } from "./ConfigurationLoadingDialog";
import { HomeCopySettings } from "./HomeCopySettings";
import { HistorySettings } from "./HistorySettings";
import { InstanceNameSettings } from "./InstanceNameSettings";
import { NodeRedirectSettings } from "./NodeRedirectSettings";
import { SitesWeWorkOnSettings } from "./SitesWeWorkOnSettings";
import { SpeechSettings } from "./SpeechSettings";
import { WorktreeCommandSettings } from "./WorktreeCommandSettings";
import { MobileSheetHandle } from "./MobileSheetHandle";
import "./ConfigMenu.css";
import "./ConfigurationDialog.css";

const ShortcutLookupDialog = lazyWithReload("keyboard-shortcuts", () =>
  import("./ShortcutLookupDialog").then((module) => ({
    default: module.ShortcutLookupDialog,
  })),
);
const TerminalThemeDialog = lazyWithReload("terminal-theme", () =>
  import("./TerminalThemeDialog").then((module) => ({
    default: module.TerminalThemeDialog,
  })),
);
const VoiceSettings = lazyWithReload("voices", () =>
  import("./VoiceSettings").then((module) => ({
    default: module.VoiceSettings,
  })),
);
const VoiceSetup = lazyWithReload("voice-setup", () =>
  import("./VoiceSetup").then((module) => ({
    default: module.VoiceSetup,
  })),
);
const MobileLayoutDialog = lazyWithReload("mobile-layout", () =>
  import("./MobileLayoutDialog").then((module) => ({
    default: module.MobileLayoutDialog,
  })),
);
const MobileTerminalShortcutsDialog = lazyWithReload("mobile-shortcuts", () =>
  import("./MobileTerminalShortcutsDialog").then((module) => ({
    default: module.MobileTerminalShortcutsDialog,
  })),
);

export type ConfigurationProps = {
  theme: Theme;
  accentColor: AccentColor;
  uiScale: number;
  terminalFontScale: number;
  terminalFontName: string;
  mobileTerminalShortcuts: MobileTerminalShortcutRows;
  mobileTerminalSideShortcuts: MobileTerminalSideShortcuts;
  terminalThemeSelection: TerminalThemeSelection;
  customTerminalThemes: CustomTerminalTheme[];
  onThemeChange: (theme: Theme) => void;
  blackBackground: boolean;
  onBlackBackgroundChange: (blackBackground: boolean) => void;
  onAccentColorChange: (accentColor: AccentColor) => void;
  onUiScaleChange: (scale: number) => void;
  onTerminalFontScaleChange: (scale: number) => void;
  onTerminalFontNameChange: (name: string) => void;
  onMobileTerminalShortcutsChange: (rows: MobileTerminalShortcutRows) => void;
  onMobileTerminalSideShortcutsChange: (
    shortcuts: MobileTerminalSideShortcuts,
  ) => void;
  onTerminalThemeSelectionChange: (selection: TerminalThemeSelection) => void;
  onCustomTerminalThemesChange: (themes: CustomTerminalTheme[]) => void;
};
const tabs = [
  "Appearance",
  "Behavior",
  "Instance",
  "Connection",
  "Integrations",
  "Speech",
] as const;
export type ConfigurationTab = (typeof tabs)[number];
type Detail = "terminal" | "layout" | "keyboard" | "mobile" | "sync" | "voices";

export function ConfigurationDialog({
  onClose,
  initialTab = "Appearance",
  ...props
}: ConfigurationProps & {
  onClose: () => void;
  initialTab?: ConfigurationTab;
}) {
  const { theme, accentColor, uiScale } = props;
  const s = useStoreSelector(
    (state) => ({
      taskNotificationPermission: state.taskNotificationPermission,
      taskNotificationsEnabled: state.taskNotificationsEnabled,
      taskNotificationPreferences: state.taskNotificationPreferences,
      taskNotificationTransport: state.taskNotificationTransport,
      taskNotificationBusy: state.taskNotificationBusy,
      automaticUpdateChecksEnabled: state.automaticUpdateChecksEnabled,
      connectionLabel:
        state.connections.find((c) => c.id === state.activeConnectionId)
          ?.label ?? "Current connection",
      sshDestination: state.connections.find(
        (c) => c.id === state.activeConnectionId,
      )?.ssh_destination,
    }),
    shallowEqual,
  );
  const optionAsMeta = useTerminalOptionAsMeta();
  const applePlatform = detectShortcutPlatform() === "mac";
  const connectionClient = useConnectionClient();
  const nodeHome = useNodeHome();
  const homeSettingsAway = nodeHome !== null && nodeHome.reach !== "ok";
  const [tab, setTab] = useState<ConfigurationTab>(initialTab);
  // Asked again on another tab while open.
  useEffect(() => setTab(initialTab), [initialTab]);
  const paneJumpScope = usePaneJumpScope();
  const defaultPaneView = useDefaultPaneView();
  const vim = useVimKeys();
  const [detail, setDetail] = useState<Detail | null>(null);
  const openAppSettings = appSettingsOpener();
  const dialogRef = useRef<HTMLDivElement>(null);
  const detailTrigger = useRef<HTMLButtonElement | null>(null);
  const openDetail = (event: MouseEvent<HTMLButtonElement>, next: Detail) => {
    detailTrigger.current = event.currentTarget;
    setDetail(next);
  };
  useEffect(() => {
    if (detail) return;
    (detailTrigger.current?.isConnected
      ? detailTrigger.current
      : dialogRef.current
    )?.focus({ preventScroll: true });
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || document.querySelector(".popover-content"))
        return;
      event.preventDefault();
      event.stopPropagation();
      onClose();
    };
    window.addEventListener("keydown", onKey, { capture: true });
    return () =>
      window.removeEventListener("keydown", onKey, { capture: true });
  }, [detail, onClose]);
  const notificationStatus = s.taskNotificationBusy
    ? "Saving..."
    : s.taskNotificationPermission === "unsupported"
      ? "Unsupported"
      : s.taskNotificationPermission === "denied"
        ? "Blocked by browser permissions"
        : s.taskNotificationsEnabled
          ? s.taskNotificationTransport === "push"
            ? "On · Background push"
            : "On · Active page only"
          : "Off";

  return (
    <>
      <div
        className="modal-backdrop configuration-backdrop"
        hidden={detail !== null}
        onMouseDown={(event) => {
          if (event.target === event.currentTarget) onClose();
        }}
      >
        <div
          ref={dialogRef}
          className="modal configuration-modal mobile-sheet"
          role="dialog"
          aria-modal="true"
          aria-label="Configuration"
          tabIndex={-1}
          onKeyDown={(event) => {
            event.stopPropagation();
            if (event.key !== "Tab") return;
            const controls = Array.from(
              event.currentTarget.querySelectorAll<HTMLElement>(
                "button:not(:disabled):not([tabindex='-1']), input:not(:disabled), select:not(:disabled), a[href]",
              ),
            ).filter((element) => element.getClientRects().length > 0);
            const first = controls[0],
              last = controls[controls.length - 1];
            if (
              event.shiftKey &&
              (document.activeElement === first ||
                document.activeElement === event.currentTarget)
            ) {
              event.preventDefault();
              last?.focus();
            } else if (!event.shiftKey && document.activeElement === last) {
              event.preventDefault();
              first?.focus();
            }
          }}
        >
          <MobileSheetHandle label="Dismiss Configuration" onClose={onClose} />
          <div className="modal-head">
            <div>
              <h2>Configuration</h2>
              <p>
                Appearance, behavior, instance, connections, integrations, and
                speech
              </p>
            </div>
            <CloseButton label="Close Configuration" onClick={onClose} />
          </div>
          <div
            className="configuration-tabs"
            role="tablist"
            aria-label="Configuration categories"
          >
            {tabs.map((name, index) => (
              <button
                key={name}
                type="button"
                role="tab"
                id={`configuration-tab-${name}`}
                aria-controls={`configuration-panel-${name}`}
                aria-selected={tab === name}
                tabIndex={tab === name ? 0 : -1}
                onClick={() => setTab(name)}
                onKeyDown={(event) => {
                  const next =
                    event.key === "ArrowRight"
                      ? (index + 1) % tabs.length
                      : event.key === "ArrowLeft"
                        ? (index + tabs.length - 1) % tabs.length
                        : event.key === "Home"
                          ? 0
                          : event.key === "End"
                            ? tabs.length - 1
                            : null;
                  if (next === null) return;
                  event.preventDefault();
                  setTab(tabs[next]);
                  document
                    .getElementById(`configuration-tab-${tabs[next]}`)
                    ?.focus();
                }}
              >
                {name}
              </button>
            ))}
          </div>
          <div className="configuration-content">
            <section
              role="tabpanel"
              id="configuration-panel-Appearance"
              aria-labelledby="configuration-tab-Appearance"
              hidden={tab !== "Appearance"}
            >
              <p className="configuration-scope">Saved in this browser.</p>
              <div className="config-preference-row">
                <span className="config-item-icon">
                  <SunMoon size={15} />
                </span>
                <div className="config-item-copy">
                  <strong>Theme</strong>
                  <span>Application appearance</span>
                </div>
                <div
                  className="config-theme-control"
                  role="group"
                  aria-label="Theme"
                >
                  {(
                    [
                      ["light", Sun],
                      ["dark", Moon],
                      ["system", SunMoon],
                    ] as const
                  ).map(([value, Icon]) => (
                    <button
                      key={value}
                      type="button"
                      aria-label={`Use ${value} theme`}
                      aria-pressed={theme === value}
                      className={theme === value ? "is-active" : ""}
                      onClick={() => props.onThemeChange(value)}
                    >
                      <Icon size={14} />
                    </button>
                  ))}
                </div>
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
                  onClick={() =>
                    props.onBlackBackgroundChange(!props.blackBackground)
                  }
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
                      ACCENT_OPTIONS.find(
                        (option) => option.value === accentColor,
                      )?.label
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
                      className={
                        accentColor === option.value ? "is-active" : ""
                      }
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
                      props.onUiScaleChange(
                        clampUiScale(uiScale - UI_SCALE_STEP),
                      )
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
                      props.onUiScaleChange(
                        clampUiScale(uiScale + UI_SCALE_STEP),
                      )
                    }
                  >
                    <Plus size={14} />
                  </button>
                </div>
              </div>
              <button
                type="button"
                className="config-menu-item"
                onClick={(event) => openDetail(event, "terminal")}
              >
                <span className="config-item-icon">
                  <SquareTerminal size={15} />
                </span>
                <span className="config-item-copy">
                  <strong>Terminal</strong>
                  <span>Customize how terminals look</span>
                </span>
                <ChevronRight size={15} />
              </button>
              <button
                type="button"
                className="config-menu-item"
                onClick={(event) => openDetail(event, "layout")}
              >
                <span className="config-item-icon">
                  <LayoutDashboard size={15} />
                </span>
                <span className="config-item-copy">
                  <strong>Layout</strong>
                  <span>
                    Display mode, mobile breakpoint, and sidebar order
                  </span>
                </span>
                <ChevronRight size={15} />
              </button>
            </section>
            <section
              role="tabpanel"
              id="configuration-panel-Behavior"
              aria-labelledby="configuration-tab-Behavior"
              hidden={tab !== "Behavior"}
            >
              <p className="configuration-scope">
                Preferences apply to this browser. Push delivery preferences
                apply to this device.
              </p>
              <div className="config-preference-row">
                <span className="config-item-icon">
                  <Download size={15} />
                </span>
                <div className="config-item-copy">
                  <strong>Automatic update checks</strong>
                  <span>
                    {s.automaticUpdateChecksEnabled ? "Enabled" : "Disabled"}
                  </span>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-label="Automatic update checks"
                  aria-checked={s.automaticUpdateChecksEnabled}
                  className={
                    "settings-switch" +
                    (s.automaticUpdateChecksEnabled ? " is-on" : "")
                  }
                  onClick={() =>
                    store.setAutomaticUpdateChecksEnabled(
                      !s.automaticUpdateChecksEnabled,
                    )
                  }
                >
                  <span />
                </button>
              </div>
              <div className="config-preference-row">
                <span className="config-item-icon">
                  <LayoutDashboard size={15} />
                </span>
                <div className="config-item-copy">
                  <strong>Switch between workspaces</strong>
                  <span>
                    {`${shortcutLabel("panes.recent")} lists ${
                      paneJumpScope === "workspaces"
                        ? "one entry per workspace"
                        : "recent panes"
                    }`}
                  </span>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-label="Switch between workspaces"
                  aria-checked={paneJumpScope === "workspaces"}
                  className={
                    "settings-switch" +
                    (paneJumpScope === "workspaces" ? " is-on" : "")
                  }
                  onClick={() =>
                    setPaneJumpScope(
                      paneJumpScope === "workspaces" ? "panes" : "workspaces",
                    )
                  }
                >
                  <span />
                </button>
              </div>
              <div className="config-preference-row">
                <span className="config-item-icon">
                  <MessageSquare size={15} />
                </span>
                <div className="config-item-copy">
                  <strong>Open agents as a chat</strong>
                  <span>
                    {defaultPaneView === "chat"
                      ? "An agent pane shows its chat once the agent starts; Claude shows its mode's view"
                      : "An agent pane shows its terminal; Claude shows its mode's view"}
                  </span>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-label="Open agents as a chat"
                  aria-checked={defaultPaneView === "chat"}
                  className={
                    "settings-switch" +
                    (defaultPaneView === "chat" ? " is-on" : "")
                  }
                  onClick={() =>
                    setDefaultPaneView(
                      defaultPaneView === "chat" ? "terminal" : "chat",
                    )
                  }
                >
                  <span />
                </button>
              </div>
              <div className="config-preference-row">
                <span className="config-item-icon">
                  <Keyboard size={15} />
                </span>
                <div className="config-item-copy">
                  <strong>Vim keys</strong>
                  <span>
                    {vim
                      ? "In the review, comments, previews and message boxes, on every device"
                      : "Plain text boxes and the arrows, on every device"}
                  </span>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-label="Vim keys"
                  aria-checked={vim}
                  className={"settings-switch" + (vim ? " is-on" : "")}
                  onClick={() => setVimKeys(!vim)}
                >
                  <span />
                </button>
              </div>
              <div className="config-preference-row">
                <span className="config-item-icon">
                  <Bell size={15} />
                </span>
                <div className="config-item-copy">
                  <strong>Task notifications</strong>
                  <span className="config-notification-status">
                    {notificationStatus}
                  </span>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-label="Task notifications"
                  aria-disabled={s.taskNotificationBusy}
                  aria-checked={s.taskNotificationsEnabled}
                  className={
                    "settings-switch" +
                    (s.taskNotificationsEnabled ? " is-on" : "")
                  }
                  onClick={() => {
                    if (!s.taskNotificationBusy)
                      void store.setTaskNotificationsEnabled(
                        !s.taskNotificationsEnabled,
                      );
                  }}
                >
                  <span />
                </button>
              </div>
              {s.taskNotificationsEnabled &&
                (
                  [
                    [
                      "blocked",
                      "Task needs attention",
                      "An agent waits for you or a review asks for you",
                    ],
                    [
                      "completed",
                      "Task completed",
                      "Off by default: only what needs you notifies",
                    ],
                    [
                      "quietWithAndroidApp",
                      "Don't send Web Push while the Android app is connected",
                      null,
                    ],
                  ] as const
                ).map(([kind, label, help]) => (
                  <div className="config-preference-row" key={kind}>
                    <div className="config-item-copy">
                      <strong>{label}</strong>
                      {help ? <span>{help}</span> : null}
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-label={label}
                      aria-checked={!!s.taskNotificationPreferences[kind]}
                      aria-disabled={s.taskNotificationBusy}
                      className={
                        "settings-switch" +
                        (s.taskNotificationPreferences[kind] ? " is-on" : "")
                      }
                      onClick={() => {
                        if (!s.taskNotificationBusy)
                          void store.setTaskNotificationPreference(
                            kind,
                            !s.taskNotificationPreferences[kind],
                          );
                      }}
                    >
                      <span />
                    </button>
                  </div>
                ))}
              {applePlatform ? (
                <div className="config-preference-row">
                  <span className="config-item-icon">
                    <Option size={15} />
                  </span>
                  <div className="config-item-copy">
                    <strong>Option key as Alt in terminals</strong>
                    <span>
                      {optionAsMeta
                        ? "Option sends Alt-modified keys"
                        : "Option types characters such as @, [ and ~"}
                    </span>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-label="Option key as Alt in terminals"
                    aria-checked={optionAsMeta}
                    className={
                      "settings-switch" + (optionAsMeta ? " is-on" : "")
                    }
                    onClick={() => setTerminalOptionAsMeta(!optionAsMeta)}
                  >
                    <span />
                  </button>
                </div>
              ) : null}
              <button
                type="button"
                className="config-menu-item"
                onClick={(event) => openDetail(event, "keyboard")}
              >
                <span className="config-item-icon">
                  <Keyboard size={15} />
                </span>
                <span className="config-item-copy">
                  <strong>Keyboard shortcuts</strong>
                  <span>Presets, bindings, and help</span>
                </span>
                <ChevronRight size={15} />
              </button>
              <button
                type="button"
                className="config-menu-item"
                onClick={(event) => openDetail(event, "mobile")}
              >
                <span className="config-item-icon">
                  <Keyboard size={15} />
                </span>
                <span className="config-item-copy">
                  <strong>Mobile terminal shortcuts</strong>
                  <span>
                    {mobileTerminalShortcutCount(props.mobileTerminalShortcuts)}{" "}
                    panel ·{" "}
                    {props.mobileTerminalSideShortcuts.filter(Boolean).length}{" "}
                    side
                  </span>
                </span>
                <ChevronRight size={15} />
              </button>
            </section>
            <section
              role="tabpanel"
              id="configuration-panel-Instance"
              aria-labelledby="configuration-tab-Instance"
              hidden={tab !== "Instance"}
            >
              {tab === "Instance" ? (
                <>
                  <InstanceNameSettings />
                  <WorktreeCommandSettings />
                  <SitesWeWorkOnSettings />
                  <HistorySettings />
                  <HomeCopySettings />
                  <NodeRedirectSettings />
                </>
              ) : null}
            </section>
            <section
              role="tabpanel"
              id="configuration-panel-Connection"
              aria-labelledby="configuration-tab-Connection"
              hidden={tab !== "Connection"}
            >
              <p className="configuration-scope">
                Connection: <strong>{s.connectionLabel}</strong>
              </p>
              {openAppSettings ? (
                <button
                  type="button"
                  className="config-menu-item"
                  onClick={openAppSettings}
                >
                  <span className="config-item-icon">
                    <Smartphone size={15} />
                  </span>
                  <span className="config-item-copy">
                    <strong>Android app settings</strong>
                    <span>
                      Server, password, language, the dictation bubble,
                      notifications and letting agents test apps
                    </span>
                  </span>
                  <ChevronRight size={15} />
                </button>
              ) : null}
              {tab === "Connection" ? (
                <TerminalTransportSettings
                  key={connectionClientScopeKey(
                    connectionClient,
                    connectionClient.serverRuntimeGeneration,
                  )}
                />
              ) : null}
              <button
                type="button"
                className="config-menu-item"
                onClick={(event) => openDetail(event, "sync")}
              >
                <span className="config-item-icon">
                  <GitBranch size={15} />
                </span>
                <span className="config-item-copy">
                  <strong>Automatic branch updates</strong>
                  <span>
                    Manage saved repository sync settings on this connection
                  </span>
                </span>
                <ChevronRight size={15} />
              </button>
            </section>
            <section
              role="tabpanel"
              id="configuration-panel-Integrations"
              aria-labelledby="configuration-tab-Integrations"
              hidden={tab !== "Integrations"}
            >
              {tab === "Integrations" && homeSettingsAway ? (
                <p className="muted" role="status">
                  {nodeHome?.reach === "connecting"
                    ? "These settings live on the desktop: they show once this page reaches it."
                    : "These settings live on the desktop, which this page cannot reach right now."}
                </p>
              ) : tab === "Integrations" ? (
                <>
                  <AgentAutoRenameSettings
                    key={`auto-rename-${connectionClientScopeKey(
                      connectionClient,
                      connectionClient.serverRuntimeGeneration,
                    )}`}
                  />
                  <ClaudeStartSettings
                    key={`claude-start-${connectionClientScopeKey(
                      connectionClient,
                      connectionClient.serverRuntimeGeneration,
                    )}`}
                  />
                  <AgentProfilesSettings
                    key={`profiles-${connectionClientScopeKey(
                      connectionClient,
                      connectionClient.serverRuntimeGeneration,
                    )}`}
                  />
                  <ConversationIdleSettings
                    key={`idle-stop-${connectionClientScopeKey(
                      connectionClient,
                      connectionClient.serverRuntimeGeneration,
                    )}`}
                  />
                  <TrustedFoldersSettings
                    key={`trusted-folders-${connectionClientScopeKey(
                      connectionClient,
                      connectionClient.serverRuntimeGeneration,
                    )}`}
                  />
                  <LimitResumeSettings
                    key={`limit-resume-${connectionClientScopeKey(
                      connectionClient,
                      connectionClient.serverRuntimeGeneration,
                    )}`}
                  />
                  <ClaudeModSettings
                    key={`claude-mod-${connectionClientScopeKey(
                      connectionClient,
                      connectionClient.serverRuntimeGeneration,
                    )}`}
                  />
                  <AgyPluginSettings
                    key={`agy-plugin-${connectionClientScopeKey(
                      connectionClient,
                      connectionClient.serverRuntimeGeneration,
                    )}`}
                  />
                  <AgentIntegrationsSettings
                    key={connectionClientScopeKey(
                      connectionClient,
                      connectionClient.serverRuntimeGeneration,
                    )}
                    connectionLabel={s.connectionLabel}
                    sshDestination={s.sshDestination}
                  />
                </>
              ) : null}
            </section>
            <section
              role="tabpanel"
              id="configuration-panel-Speech"
              aria-labelledby="configuration-tab-Speech"
              hidden={tab !== "Speech"}
            >
              {tab === "Speech" ? (
                <SpeechSettings
                  serverVoices={
                    <Suspense
                      fallback={<p className="muted">Loading the voices...</p>}
                    >
                      <VoiceSettings />
                    </Suspense>
                  }
                  voiceSetup={
                    <Suspense fallback={null}>
                      <VoiceSetup />
                    </Suspense>
                  }
                />
              ) : null}
            </section>
          </div>
          <div className="modal-actions">
            <span className="muted">
              {tab === "Integrations"
                ? "Changes require confirmation."
                : tab === "Instance"
                  ? "Use Save to apply instance settings."
                  : "Changes are saved automatically."}
            </span>
            <button type="button" onClick={onClose}>
              Done
            </button>
          </div>
        </div>
      </div>
      <Suspense
        fallback={
          <ConfigurationLoadingDialog
            onClose={() => setDetail(null)}
            buttonLabel="Back to Configuration"
          />
        }
      >
        {detail === "keyboard" ? (
          <ShortcutLookupDialog open onClose={() => setDetail(null)} />
        ) : null}
        {detail === "terminal" ? (
          <TerminalThemeDialog
            open
            selection={props.terminalThemeSelection}
            customThemes={props.customTerminalThemes}
            fontName={props.terminalFontName}
            fontScale={props.terminalFontScale}
            onSelectionChange={props.onTerminalThemeSelectionChange}
            onCustomThemesChange={props.onCustomTerminalThemesChange}
            onFontNameChange={props.onTerminalFontNameChange}
            onFontScaleChange={props.onTerminalFontScaleChange}
            onClose={() => setDetail(null)}
          />
        ) : null}
        {detail === "layout" ? (
          <MobileLayoutDialog open onClose={() => setDetail(null)} />
        ) : null}
        {detail === "mobile" ? (
          <MobileTerminalShortcutsDialog
            open
            rows={props.mobileTerminalShortcuts}
            sideShortcuts={props.mobileTerminalSideShortcuts}
            onChange={props.onMobileTerminalShortcutsChange}
            onSideChange={props.onMobileTerminalSideShortcutsChange}
            onClose={() => setDetail(null)}
          />
        ) : null}
      </Suspense>
      <AutoSyncRepositoriesDialog
        open={detail === "sync"}
        onClose={() => setDetail(null)}
      />
    </>
  );
}

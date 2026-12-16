import { Suspense, useEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  Compass,
  GitBranch,
  Keyboard,
  LayoutDashboard,
  Palette,
  Plug,
  Server,
  ShieldCheck,
  SlidersHorizontal,
  Smartphone,
  SquareTerminal,
  Wifi,
} from "lucide-react";
import { lazyWithReload } from "../lazyWithReload";
import type {
  MobileTerminalShortcutRows,
  MobileTerminalSideShortcuts,
} from "../mobileTerminalShortcuts";
import { useStoreSelector } from "../store";
import type {
  CustomTerminalTheme,
  TerminalThemeSelection,
} from "../terminalThemes";
import {
  connectionClientScopeKey,
  useConnectionClient,
} from "../useConnectionClient";
import { appSettingsOpener } from "../androidAppSettings";
import { AgyPluginSettings } from "./AgyPluginSettings";
import { ClaudeModSettings } from "./ClaudeModSettings";
import { ClaudeStartSettings } from "./ClaudeStartSettings";
import { ConversationIdleSettings } from "./ConversationIdleSettings";
import { TrustedFoldersSettings } from "./TrustedFoldersSettings";
import { useNodeHome } from "./NodeHomeStatus";
import { LimitResumeSettings } from "./LimitResumeSettings";
import { AgentProfilesSettings } from "./AgentProfilesSettings";
import { HomeCopySettings } from "./HomeCopySettings";
import { HistorySettings } from "./HistorySettings";
import { NodeRedirectSettings } from "./NodeRedirectSettings";
import { SitesWeWorkOnSettings } from "./SitesWeWorkOnSettings";
import { SpeechSettings } from "./SpeechSettings";
import { ChevronRight, Mic } from "lucide-react";
import { AgentIntegrationsSettings } from "./AgentIntegrationsSettings";
import { AgentAutoRenameSettings } from "./AgentAutoRenameSettings";
import { AutoSyncRepositoriesSettings } from "./AutoSyncRepositoriesSettings";
import {
  AppearanceSettings,
  type AppearanceSettingsProps,
} from "./AppearanceSettings";
import { BehaviorSettings } from "./BehaviorSettings";
import { AssistantSettings, isAssistantSection } from "./AssistantSettings";
import { TerminalTransportSettings } from "./TerminalTransportSettings";
import { LayoutSettings } from "./LayoutSettings";
import { InstanceNameSettings } from "./InstanceNameSettings";
import { ThemedSelect } from "./ThemedSelect";
import { WorktreeCommandSettings } from "./WorktreeCommandSettings";
import "./ConfigMenu.css";
import "./ConfigurationPage.css";

const KeyboardShortcutSettings = lazyWithReload("keyboard-shortcuts", () =>
  import("./KeyboardShortcutSettings").then((module) => ({
    default: module.KeyboardShortcutSettings,
  })),
);
const TerminalThemeSettings = lazyWithReload("terminal-theme", () =>
  import("./TerminalThemeSettings").then((module) => ({
    default: module.TerminalThemeSettings,
  })),
);
const MobileShortcutSettings = lazyWithReload("mobile-shortcuts", () =>
  import("./MobileShortcutSettings").then((module) => ({
    default: module.MobileShortcutSettings,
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
const sections = [
  { name: "Appearance", icon: Palette, group: "General" },
  { name: "Layout", icon: LayoutDashboard },
  { name: "Terminal", icon: SquareTerminal },
  { name: "Behavior", icon: SlidersHorizontal },
  { name: "Speech", icon: Mic },
  { name: "Keyboard shortcuts", icon: Keyboard, group: "Input" },
  { name: "Mobile terminal shortcuts", icon: Smartphone },
  { name: "Models & credentials", icon: Compass, group: "Ranger" },
  { name: "Workspace access", icon: ShieldCheck },
  { name: "Instance", icon: Server, group: "Server" },
  { name: "Connection", icon: Wifi },
  { name: "Automatic branch updates", icon: GitBranch },
  { name: "Integrations", icon: Plug },
] as const;
export type ConfigurationSection = (typeof sections)[number]["name"];

function sectionIndexForKey(key: string, index: number) {
  switch (key) {
    case "ArrowDown":
    case "ArrowRight":
      return (index + 1) % sections.length;
    case "ArrowUp":
    case "ArrowLeft":
      return (index + sections.length - 1) % sections.length;
    case "Home":
      return 0;
    case "End":
      return sections.length - 1;
    default:
      return null;
  }
}

type ConfigurationProps = AppearanceSettingsProps & {
  initialSection: ConfigurationSection;
  onClose: () => void;
  terminalFontScale: number;
  terminalFontName: string;
  mobileTerminalShortcuts: MobileTerminalShortcutRows;
  mobileTerminalSideShortcuts: MobileTerminalSideShortcuts;
  terminalThemeSelection: TerminalThemeSelection;
  customTerminalThemes: CustomTerminalTheme[];
  onTerminalFontScaleChange: (scale: number) => void;
  onTerminalFontNameChange: (name: string) => void;
  onMobileTerminalShortcutsChange: (rows: MobileTerminalShortcutRows) => void;
  onMobileTerminalSideShortcutsChange: (
    shortcuts: MobileTerminalSideShortcuts,
  ) => void;
  onTerminalThemeSelectionChange: (selection: TerminalThemeSelection) => void;
  onCustomTerminalThemesChange: (themes: CustomTerminalTheme[]) => void;
};

export function ConfigurationPage({
  initialSection,
  onClose,
  ...props
}: ConfigurationProps) {
  const nodeHome = useNodeHome();
  const openAppSettings = appSettingsOpener();
  const [section, setSection] = useState(initialSection);
  const pageRef = useRef<HTMLDivElement>(null);
  const connection = useStoreSelector((state) =>
    state.connections.find((c) => c.id === state.activeConnectionId),
  );
  const client = useConnectionClient();
  const scope = connectionClientScopeKey(
    client,
    client.serverRuntimeGeneration,
  );
  const connectionLabel = connection?.label ?? "Current connection";

  useEffect(() => {
    // The Ranger pages share a draft, so their scroll container stays mounted.
    if (!isAssistantSection(section)) return;
    const main = pageRef.current?.querySelector(".configuration-main");
    if (main) main.scrollTop = 0;
  }, [section]);

  useEffect(() => {
    pageRef.current?.focus({ preventScroll: true });
    pageRef.current
      ?.querySelector(".configuration-nav [aria-current]")
      ?.scrollIntoView({ block: "nearest" });
    // Editors, confirmations and open popovers get the first Escape.
    const onKey = (event: KeyboardEvent) => {
      // Keep the workspace's window listeners idle even when an editor loses focus.
      event.stopPropagation();
      if (
        event.key !== "Escape" ||
        event.defaultPrevented ||
        event.isComposing ||
        document.querySelector(
          ".popover-content, .configuration-page .modal-backdrop",
        )
      )
        return;
      event.preventDefault();
      onClose();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onClose]);

  const descriptions: Record<ConfigurationSection, string> = {
    Appearance: "Changes are saved automatically in this browser.",
    Layout:
      "Display mode and sidebar preferences are saved automatically in this browser.",
    Terminal:
      "Choose a font, text size and color theme for terminals in this browser.",
    Behavior:
      "Preferences apply to this browser. Push delivery preferences apply to this device.",
    Speech: "Choose a voice, speech engine and dictation settings.",
    "Keyboard shortcuts":
      "Presets sync across browsers connected to this Roamgate server.",
    "Mobile terminal shortcuts":
      "Choose a slot, then a preset or custom key. Save shortcuts to apply your changes.",
    "Models & credentials":
      "Connect Ranger to a provider and choose the model for new messages.",
    "Workspace access":
      "Choose which workspaces Ranger can read and manage across all connections.",
    Instance: "Use Save to apply each change to this Roamgate instance.",
    Connection: `These settings apply to ${connectionLabel} and are shared by its viewers.`,
    "Automatic branch updates": `Saved configurations on ${connectionLabel} run while their workspaces are open.`,
    Integrations:
      "Installing, updating or removing an agent integration requires confirmation.",
  };

  function renderPanel() {
    switch (section) {
      case "Appearance":
        return <AppearanceSettings {...props} />;
      case "Behavior":
        return <BehaviorSettings />;
      case "Speech":
        return (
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
        );
      case "Models & credentials":
      case "Workspace access":
        return <AssistantSettings section={section} />;
      case "Instance":
        return (
          <>
            <InstanceNameSettings />
            <WorktreeCommandSettings />
            <SitesWeWorkOnSettings />
            <HistorySettings />
            <HomeCopySettings />
            <NodeRedirectSettings />
          </>
        );
      case "Connection":
        return (
          <>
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
            <TerminalTransportSettings key={scope} />
          </>
        );
      case "Integrations":
        if (nodeHome !== null && nodeHome.reach !== "ok")
          return (
            <p className="muted" role="status">
              {nodeHome.reach === "connecting"
                ? "Connecting to the desktop for integration settings..."
                : "Connect to the desktop to edit integration settings."}
            </p>
          );
        return (
          <>
            <AgentAutoRenameSettings key={`auto-rename-${scope}`} />
            <AgyPluginSettings key={`AgyPluginSettings-${scope}`} />
            <ClaudeModSettings key={`ClaudeModSettings-${scope}`} />
            <ClaudeStartSettings key={`ClaudeStartSettings-${scope}`} />
            <ConversationIdleSettings
              key={`ConversationIdleSettings-${scope}`}
            />
            <TrustedFoldersSettings key={`TrustedFoldersSettings-${scope}`} />
            <LimitResumeSettings key={`LimitResumeSettings-${scope}`} />
            <AgentProfilesSettings key={`AgentProfilesSettings-${scope}`} />
            <AgentIntegrationsSettings
              key={scope}
              connectionLabel={connectionLabel}
              sshDestination={connection?.ssh_destination}
            />
          </>
        );
      case "Keyboard shortcuts":
        return <KeyboardShortcutSettings />;
      case "Terminal":
        return (
          <TerminalThemeSettings
            selection={props.terminalThemeSelection}
            customThemes={props.customTerminalThemes}
            fontName={props.terminalFontName}
            fontScale={props.terminalFontScale}
            onSelectionChange={props.onTerminalThemeSelectionChange}
            onCustomThemesChange={props.onCustomTerminalThemesChange}
            onFontNameChange={props.onTerminalFontNameChange}
            onFontScaleChange={props.onTerminalFontScaleChange}
          />
        );
      case "Layout":
        return <LayoutSettings />;
      case "Mobile terminal shortcuts":
        return (
          <MobileShortcutSettings
            rows={props.mobileTerminalShortcuts}
            sideShortcuts={props.mobileTerminalSideShortcuts}
            onChange={props.onMobileTerminalShortcutsChange}
            onSideChange={props.onMobileTerminalSideShortcutsChange}
          />
        );
      case "Automatic branch updates":
        return <AutoSyncRepositoriesSettings key={scope} />;
    }
  }

  return (
    <div className="configuration-page" ref={pageRef} tabIndex={-1}>
      <div className="configuration-layout">
        <aside className="configuration-sidebar">
          <button
            className="configuration-back"
            type="button"
            onClick={onClose}
            aria-label="Back to workspace"
          >
            <ArrowLeft size={16} aria-hidden="true" />
            <span>Back to workspace</span>
            <kbd aria-hidden="true">Esc</kbd>
          </button>
          <nav className="configuration-nav" aria-label="Preferences">
            <h2>Preferences</h2>
            {sections.map((item, index) => {
              const { name, icon: Icon } = item;
              return (
                <div key={name}>
                  {"group" in item ? (
                    <div className="configuration-group">{item.group}</div>
                  ) : null}
                  <button
                    type="button"
                    aria-current={section === name ? "page" : undefined}
                    onClick={() => setSection(name)}
                    onKeyDown={(event) => {
                      if (
                        event.altKey ||
                        event.metaKey ||
                        event.ctrlKey ||
                        event.shiftKey
                      )
                        return;
                      const next = sectionIndexForKey(event.key, index);
                      if (next === null) return;
                      event.preventDefault();
                      setSection(sections[next].name);
                      const buttons = event.currentTarget
                        .closest("nav")
                        ?.querySelectorAll("button");
                      buttons?.[next]?.focus();
                    }}
                  >
                    <Icon size={16} aria-hidden="true" />
                    {name}
                  </button>
                </div>
              );
            })}
          </nav>
          <ThemedSelect
            className="configuration-picker"
            contentClassName="configuration-options"
            aria-label="Preference categories"
            options={sections.map(({ name }) => ({
              value: name,
              label: isAssistantSection(name) ? `Ranger · ${name}` : name,
            }))}
            value={section}
            onChange={(name) => setSection(name as ConfigurationSection)}
          />
        </aside>
        <main
          key={isAssistantSection(section) ? "Ranger" : section}
          className="configuration-main"
          aria-labelledby="configuration-heading"
        >
          <div className="configuration-content">
            <header className="configuration-heading">
              <h1 id="configuration-heading">{section}</h1>
              <p>{descriptions[section]}</p>
            </header>
            <Suspense fallback={<p role="status">Loading settings...</p>}>
              {renderPanel()}
            </Suspense>
          </div>
        </main>
      </div>
    </div>
  );
}

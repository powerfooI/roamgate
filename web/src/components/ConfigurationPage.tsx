import { Suspense, useEffect, useRef, useState } from "react";
import { ChevronRight, Smartphone } from "lucide-react";
import {
  PreferenceNavigation,
  type ConfigurationSection,
} from "./PreferenceNavigation";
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
import { MakiIntegrationSettings } from "./MakiIntegrationSettings";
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
export type { ConfigurationSection } from "./PreferenceNavigation";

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
  // Asked again on another section while open.
  useEffect(() => setSection(initialSection), [initialSection]);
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
      "Display mode, inspector and sidebar preferences are saved automatically in this browser.",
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
    Sessions:
      "Choose how agents start, handle idle time and resume interrupted work.",
    "Permissions & trust":
      "Control approvals, timeouts and which folders agents trust.",
    "Profiles & accounts":
      "Manage agent sign-ins and switch accounts when usage limits are reached.",
    "History & backup":
      "Manage the local Git history of your settings, reviews and work items.",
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
      case "History & backup":
        return <HistorySettings />;
      case "Instance":
        return (
          <>
            <InstanceNameSettings />
            <WorktreeCommandSettings />
            <SitesWeWorkOnSettings />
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
      case "Sessions":
      case "Permissions & trust":
      case "Profiles & accounts":
      case "Integrations":
        if (nodeHome !== null && nodeHome.reach !== "ok")
          return (
            <p className="muted" role="status">
              {nodeHome.reach === "connecting"
                ? "Connecting to the desktop for agent settings..."
                : "Connect to the desktop to edit agent settings."}
            </p>
          );
        if (section === "Sessions")
          return (
            <div key={scope}>
              <AgentAutoRenameSettings />
              <ClaudeStartSettings />
              <ConversationIdleSettings panel="sessions" />
              <LimitResumeSettings />
            </div>
          );
        if (section === "Permissions & trust")
          return (
            <div key={scope}>
              <ConversationIdleSettings panel="permissions" />
              <TrustedFoldersSettings />
            </div>
          );
        if (section === "Profiles & accounts")
          return <AgentProfilesSettings key={scope} />;
        return (
          <div key={scope}>
            <AgyPluginSettings />
            <MakiIntegrationSettings />
            <ClaudeModSettings />
            <AgentIntegrationsSettings
              connectionLabel={connectionLabel}
              sshDestination={connection?.ssh_destination}
            />
          </div>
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
        <PreferenceNavigation
          section={section}
          onSelect={setSection}
          onClose={onClose}
        />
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

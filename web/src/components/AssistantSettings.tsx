import { useEffect, useRef, useState, type ReactNode } from "react";
import type {
  AssistantConfig,
  AssistantSnapshot,
  AssistantWorkspaceRef,
} from "../../../shared/assistant";
import {
  assistantWorkspaceKey,
  reconcileAssistantConfig,
  refreshAssistant,
} from "../assistant";
import { AssistantModelSettings } from "./AssistantModelSettings";
import { AssistantWorkspaceAccess } from "./AssistantWorkspaceAccess";
import { useAssistantControls } from "./useAssistantControls";
import "./AssistantSettings.css";

export type AssistantSection = "Models & credentials" | "Workspace access";
export function isAssistantSection(
  section: string,
): section is AssistantSection {
  return section === "Models & credentials" || section === "Workspace access";
}

export type OpenAssistantSettings = (
  section: AssistantSection,
  trigger: HTMLButtonElement,
) => void;

export type AssistantSettingsFields = {
  controls: ReturnType<typeof useAssistantControls> & {
    snapshot: AssistantSnapshot;
  };
  config: AssistantConfig;
  setConfig: (config: AssistantConfig) => void;
  settingsLocked: boolean;
  children: ReactNode;
};

function workspaceSet(refs: AssistantWorkspaceRef[]) {
  return refs.map(assistantWorkspaceKey).sort().join("\n");
}

export function AssistantSettings({ section }: { section: AssistantSection }) {
  const access = section === "Workspace access";
  const [config, setConfig] = useState<AssistantConfig | null>(null);
  const controls = useAssistantControls(
    access,
    access ? { config, setConfig } : undefined,
  );
  const {
    state,
    snapshot,
    connected,
    authPending,
    allWorkspacesAllowed,
    error,
    setError,
    operationBusy,
    run,
  } = controls;
  const [saved, setSaved] = useState<AssistantSection | null>(null);
  const previousConfig = useRef<{
    instanceId: string;
    config: AssistantConfig;
  } | null>(null);
  useEffect(() => setError(null), [section, setError]);
  const savedConfig = snapshot ? JSON.stringify(snapshot.config) : "";
  const instanceId = snapshot?.instance_id;
  useEffect(() => {
    if (!savedConfig || !instanceId) return;
    const saved = JSON.parse(savedConfig) as AssistantConfig;
    const previous = previousConfig.current;
    setConfig((draft) =>
      reconcileAssistantConfig(
        draft,
        previous?.instanceId === instanceId ? previous.config : undefined,
        saved,
      ),
    );
    previousConfig.current = {
      instanceId,
      config: saved,
    };
  }, [savedConfig, instanceId]);
  const displayedError = error || state.error || snapshot?.error;
  const warning = displayedError ? (
    <div className="assistant-error" role="alert">
      <span>{displayedError}</span>
      <button
        type="button"
        className="ghost"
        disabled={!connected || state.loading}
        onClick={() => {
          setError(null);
          void refreshAssistant().catch(() => {});
        }}
      >
        Refresh
      </button>
    </div>
  ) : null;

  if (!snapshot || !config)
    return (
      <>
        {warning}
        <p role="status">
          {!connected
            ? "Waiting for the bridge"
            : !state.supported
              ? "Update Roamgate to use Ranger"
              : state.loading || snapshot
                ? "Loading Ranger..."
                : "Could not load Ranger"}
        </p>
      </>
    );
  const settingsChanged = access
    ? workspaceSet(config.allowed_workspaces) !==
      workspaceSet(snapshot.config.allowed_workspaces)
    : config.provider !== snapshot.config.provider ||
      config.model !== snapshot.config.model ||
      config.thinking_level !== snapshot.config.thinking_level;
  const settingsLocked =
    operationBusy || !!snapshot.running || !connected || !!authPending;
  // configure accepts a complete config. Preserve the other page's saved values.
  const save = async () => {
    const next = access
      ? { ...snapshot.config, allowed_workspaces: config.allowed_workspaces }
      : {
          ...snapshot.config,
          provider: config.provider,
          model: config.model,
          thinking_level: config.thinking_level,
        };
    setSaved((await run("configure", { config: next })) ? section : null);
  };

  const Fields = access ? AssistantWorkspaceAccess : AssistantModelSettings;
  return (
    <div className="assistant-settings">
      {warning}
      {!connected ? (
        <p role="status">Reconnect to the bridge to edit Ranger settings.</p>
      ) : null}
      <Fields
        controls={{ ...controls, snapshot }}
        config={config}
        setConfig={setConfig}
        settingsLocked={settingsLocked}
      >
        <div className="assistant-settings-save">
          <span role="status">
            {settingsChanged
              ? "Unsaved changes"
              : saved === section
                ? "Saved"
                : ""}
          </span>
          <button
            type="button"
            className="assistant-settings-primary"
            disabled={
              settingsLocked ||
              !settingsChanged ||
              (access
                ? allWorkspacesAllowed
                : !config.provider || !config.model)
            }
            onClick={save}
          >
            Save settings
          </button>
        </div>
      </Fields>
    </div>
  );
}

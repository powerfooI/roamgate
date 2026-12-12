import {
  Box,
  Boxes,
  Brain,
  ChevronLeft,
  ExternalLink,
  KeyRound,
  Plug,
  Plus,
  RefreshCw,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import {
  CLAUDE_CODE_PROVIDER,
  type AssistantAuthState,
  type AssistantConfig,
  type AssistantSnapshot,
} from "../../../shared/assistant";
import { refreshAssistant } from "../assistant";
import {
  thinkingForModel,
  thinkingOptions,
  thinkingLabels,
} from "../assistantModels";
import { useSystemBack } from "../systemBack";
import { AssistantModelForm } from "./AssistantModelForm";
import { RangerClaudeSettings } from "./RangerClaudeSettings";
import type { AssistantSettingsFields } from "./AssistantSettings";
import { ThemedSelect } from "./ThemedSelect";

const credentialSources = [
  {
    value: "assistant",
    label: "Ranger connection",
    detail: "Store credentials separately for Ranger",
  },
  {
    value: "pi",
    label: "Shared Pi credentials",
    detail: "Read and write Pi's saved credentials",
  },
];

function credentialStatus(provider: AssistantSnapshot["providers"][number]) {
  if (provider.id === CLAUDE_CODE_PROVIDER)
    return provider.configured
      ? "Uses the sign-in of claude on the bridge"
      : "The claude command was not found on the bridge";
  if (!provider.configured) return "No saved credentials";
  return provider.credential_method === "oauth"
    ? "Saved login (OAuth)"
    : provider.credential_method === "api_key"
      ? "API key saved"
      : "Credentials saved";
}

function endpointHost(url: string) {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

export function assistantAuthUrl(value: string | undefined) {
  if (!value) return null;
  try {
    const url = new URL(value);
    return ["https:", "http:"].includes(url.protocol) &&
      !url.username &&
      !url.password
      ? url.href
      : null;
  } catch {
    return null;
  }
}

function AuthCard({
  auth,
  label,
  busy,
  run,
}: {
  auth: AssistantAuthState;
  label: string;
  busy: boolean;
  run: (action: string, params?: Record<string, unknown>) => Promise<boolean>;
}) {
  const [value, setValue] = useState(auth.prompt?.options?.[0]?.id ?? "");
  const url = assistantAuthUrl(auth.url);
  const pending = auth.status === "waiting" || auth.status === "working";
  return (
    <div className="assistant-auth-card" aria-label="Model login">
      <strong>
        {auth.status === "completed"
          ? `${label} connected`
          : `Connect ${label}`}
      </strong>
      <p role="status">{auth.message}</p>
      {url ? (
        <a href={url} target="_blank" rel="noopener noreferrer">
          Open sign-in page <ExternalLink size={13} />
        </a>
      ) : null}
      {auth.user_code ? (
        <div className="assistant-device-code">
          <span>Enter this code on the sign-in page</span>
          <code>{auth.user_code}</code>
        </div>
      ) : null}
      {auth.prompt && pending ? (
        <form
          onSubmit={async (event) => {
            event.preventDefault();
            if (busy || !value.trim()) return;
            const submitted = value;
            setValue("");
            await run("auth.respond", {
              auth_id: auth.id,
              prompt_id: auth.prompt!.id,
              value: submitted,
            });
          }}
        >
          <label className="form-field">
            <span>{auth.prompt.message}</span>
            {auth.prompt.type === "select" ? (
              <ThemedSelect
                value={value}
                options={(auth.prompt.options ?? []).map((option) => ({
                  value: option.id,
                  label: option.label,
                }))}
                aria-label={auth.prompt.message}
                onChange={setValue}
              />
            ) : (
              <input
                autoFocus
                type={
                  auth.prompt.type === "secret" ||
                  auth.prompt.type === "manual_code"
                    ? "password"
                    : "text"
                }
                value={value}
                autoComplete="off"
                autoCapitalize="none"
                spellCheck={false}
                disabled={busy}
                onChange={(event) => setValue(event.currentTarget.value)}
              />
            )}
          </label>
          <button type="submit" disabled={busy || !value.trim()}>
            Continue
          </button>
        </form>
      ) : null}
      {pending ? (
        <button
          type="button"
          className="ghost"
          disabled={busy}
          onClick={() => void run("auth.cancel", { auth_id: auth.id })}
        >
          Cancel login
        </button>
      ) : null}
      {auth.status === "failed" ? (
        <span className="assistant-hint">
          Use a connection button to retry.
        </span>
      ) : null}
    </div>
  );
}

export function AssistantModelSettings({
  controls,
  config,
  setConfig,
  settingsLocked,
  children,
}: AssistantSettingsFields) {
  const {
    state,
    snapshot,
    connected,
    authPending,
    pendingAction,
    setError,
    operationBusy,
    run,
  } = controls;
  const panelRef = useRef<HTMLDivElement>(null);
  const restoreSourceFocus = useRef(false);
  const [modelEditor, setModelEditor] = useState<"add" | "edit" | null>(null);
  const settingsHeadingRef = useRef<HTMLHeadingElement>(null);
  const settingsReturnTarget = useRef<"add" | "edit" | null>(null);
  const closeModelEditor = () => setModelEditor(null);

  useSystemBack(!!modelEditor, closeModelEditor, "page");
  useEffect(() => {
    // A source change disables the picker while its menu is returning focus.
    if (settingsLocked || !restoreSourceFocus.current) return;
    restoreSourceFocus.current = false;
    if (document.activeElement === document.body)
      panelRef.current
        ?.querySelector<HTMLButtonElement>('[aria-label="Credential source"]')
        ?.focus({ preventScroll: true });
  }, [settingsLocked, config.credential_source]);

  useEffect(() => {
    if (modelEditor) {
      // The ID field autofocuses; disabled editors focus their heading instead.
      if (
        panelRef.current
          ?.querySelector<HTMLTextAreaElement>(
            '[aria-label="Custom model IDs"]',
          )
          ?.closest("fieldset:disabled")
      )
        settingsHeadingRef.current?.focus({ preventScroll: true });
    } else if (settingsReturnTarget.current) {
      (
        panelRef.current?.querySelector<HTMLButtonElement>(
          `[data-settings-return="${settingsReturnTarget.current}"]`,
        ) ??
        panelRef.current?.querySelector<HTMLButtonElement>(
          '[data-settings-return="add"]',
        )
      )?.focus();
      settingsReturnTarget.current = null;
    }
  }, [modelEditor]);

  const provider = snapshot.providers.find(
    (item) => item.id === config.provider,
  );
  // Saved credentials first, then the long tail of providers to sign in to.
  const providerOptions = [
    ...snapshot.providers.filter((item) => item.configured),
    ...snapshot.providers
      .filter((item) => !item.configured)
      .sort((a, b) => a.label.localeCompare(b.label)),
  ].map((item) => ({
    value: item.id,
    label: item.label,
    detail: credentialStatus(item),
    keywords: [item.id],
  }));
  const modelOptions = snapshot.models
    .filter((model) => model.provider === config.provider)
    .map((model) => ({ value: model.id, label: model.label }));
  const selectedModel = snapshot.models.find(
    (model) => model.provider === config.provider && model.id === config.model,
  );
  const customEndpoint = selectedModel?.custom ?? provider?.custom;
  const defaultEffort = selectedModel?.default_thinking_level;
  const efforts = thinkingOptions(selectedModel, config);
  const sourceOptions = credentialSources.map((option) =>
    option.value !== config.credential_source &&
    (config.provider || snapshot.config.provider)
      ? { ...option, detail: "Switching clears the provider and model" }
      : option,
  );
  return (
    <div
      className="assistant-model-settings"
      ref={panelRef}
      onKeyDown={(event) => {
        if (
          event.key === "Escape" &&
          modelEditor &&
          !event.defaultPrevented &&
          !event.nativeEvent.isComposing &&
          !document.querySelector(".popover-content")
        ) {
          event.preventDefault();
          if (!operationBusy) closeModelEditor();
        }
      }}
    >
      {modelEditor ? (
        <>
          <div className="assistant-settings-heading">
            <button
              type="button"
              className="assistant-icon-button"
              aria-label="Back to Ranger settings"
              title="Back to settings"
              disabled={operationBusy}
              onClick={closeModelEditor}
            >
              <ChevronLeft size={16} />
            </button>
            <h3 ref={settingsHeadingRef} tabIndex={-1}>
              {modelEditor === "edit"
                ? "Edit custom models"
                : "Add custom models"}
            </h3>
          </div>
          <AssistantModelForm
            key={JSON.stringify([
              modelEditor,
              config.credential_source,
              provider?.id,
              config.model,
              provider?.custom,
              selectedModel?.custom,
              selectedModel?.thinking_levels,
            ])}
            config={config}
            provider={provider}
            providers={snapshot.providers}
            selectedModel={selectedModel}
            adding={modelEditor === "add"}
            tasksRunning={
              snapshot.tasks?.some(
                (task) => task.current_run?.status === "running",
              ) ?? false
            }
            disabled={settingsLocked}
            onCancel={closeModelEditor}
            onSave={async (input) => {
              if (!(await run("configure_model", input))) return false;
              setConfig({
                ...config,
                provider: input.provider,
                model: input.model,
                thinking_level: undefined,
              });
              closeModelEditor();
              return true;
            }}
          />
        </>
      ) : (
        <>
          <section
            className="assistant-model-preferences"
            aria-label="Model settings"
          >
            <fieldset disabled={settingsLocked}>
              <div className="config-preference-row">
                <span className="config-item-icon">
                  <KeyRound aria-hidden="true" />
                </span>
                <div className="config-item-copy">
                  <strong>Credential source</strong>
                  <span>
                    {config.credential_source === "pi"
                      ? "Ranger and Pi share logins, API keys and custom models on this bridge."
                      : "Ranger keeps its own logins, API keys and custom models on this bridge."}
                  </span>
                </div>
                <ThemedSelect
                  aria-label="Credential source"
                  contentClassName="assistant-settings-select"
                  value={config.credential_source}
                  options={sourceOptions}
                  disabled={settingsLocked}
                  onChange={async (value) => {
                    if (
                      value === config.credential_source ||
                      pendingAction.current
                    )
                      return;
                    restoreSourceFocus.current = true;
                    await run("configure", {
                      config: {
                        ...snapshot.config,
                        credential_source: value,
                        provider: "",
                        model: "",
                        thinking_level: undefined,
                      },
                    });
                  }}
                />
              </div>
              <div className="config-preference-row">
                <span className="config-item-icon">
                  <Plug aria-hidden="true" />
                </span>
                <div className="config-item-copy">
                  <div className="assistant-provider-heading">
                    <strong>Provider</strong>
                    <button
                      type="button"
                      className="assistant-icon-button"
                      aria-label="Refresh Ranger credentials"
                      title="Reread saved logins, API keys and custom models"
                      disabled={state.loading}
                      onClick={() => {
                        setError(null);
                        void refreshAssistant().catch(() => {});
                      }}
                    >
                      <RefreshCw size={14} aria-hidden="true" />
                    </button>
                  </div>
                  <span className="assistant-provider-status">
                    {provider
                      ? credentialStatus(provider)
                      : "Choose a service to see its available models."}
                  </span>
                </div>
                <div className="assistant-provider-controls">
                  <ThemedSelect
                    value={config.provider}
                    options={providerOptions}
                    aria-label="Model provider"
                    placeholder="Choose a provider"
                    searchPlaceholder="Search providers"
                    emptyText="No providers found"
                    contentClassName="assistant-settings-select"
                    disabled={settingsLocked}
                    onChange={(value) => {
                      if (value !== config.provider)
                        setConfig({
                          ...config,
                          provider: value,
                          model: "",
                          thinking_level: undefined,
                        });
                    }}
                  />
                  {provider && provider.methods.length > 0 ? (
                    <div className="assistant-provider-actions">
                      {provider.methods.map((method) => (
                        <button
                          type="button"
                          key={method}
                          className={provider.configured ? "ghost" : ""}
                          aria-label={
                            method === "oauth"
                              ? `${provider.configured ? "Sign in again to" : "Sign in to"} ${provider.label}`
                              : `${provider.configured ? "Update API key for" : "Enter API key for"} ${provider.label}`
                          }
                          onClick={() =>
                            void run("auth.start", {
                              provider: provider.id,
                              method,
                            })
                          }
                        >
                          {method === "oauth"
                            ? provider.configured
                              ? "Sign in again"
                              : "Sign in"
                            : `${provider.configured ? "Update" : "Enter"} API key`}
                        </button>
                      ))}
                    </div>
                  ) : null}
                </div>
              </div>
            </fieldset>
            {snapshot.auth &&
            (authPending || snapshot.auth.provider === config.provider) ? (
              <AuthCard
                key={`${snapshot.auth.id}:${snapshot.auth.prompt?.id ?? ""}`}
                auth={snapshot.auth}
                label={
                  snapshot.providers.find(
                    (item) => item.id === snapshot.auth?.provider,
                  )?.label ?? snapshot.auth.provider
                }
                busy={operationBusy || !connected}
                run={run}
              />
            ) : null}
            <fieldset disabled={settingsLocked}>
              {provider?.configured ? (
                <div className="config-preference-row">
                  <span className="config-item-icon">
                    <Box aria-hidden="true" />
                  </span>
                  <div className="config-item-copy">
                    <strong>Default model</strong>
                    <span className="assistant-model-hint">
                      You can switch models in chat.
                    </span>
                  </div>
                  <ThemedSelect
                    value={config.model}
                    options={modelOptions}
                    aria-label="Ranger model"
                    disabled={settingsLocked || !modelOptions.length}
                    searchPlaceholder={
                      modelOptions.length > 8 ? "Search models" : undefined
                    }
                    contentClassName="assistant-settings-select"
                    placeholder={
                      modelOptions.length
                        ? "Choose a model"
                        : "No models available"
                    }
                    onChange={(value) =>
                      setConfig({
                        ...config,
                        model: value,
                        thinking_level: thinkingForModel(
                          config,
                          snapshot.models.find(
                            (model) =>
                              model.provider === config.provider &&
                              model.id === value,
                          ),
                        ),
                      })
                    }
                  />
                </div>
              ) : null}
              {provider?.configured &&
              snapshot.chat_selection &&
              defaultEffort ? (
                <div className="config-preference-row">
                  <span className="config-item-icon">
                    <Brain aria-hidden="true" />
                  </span>
                  <div className="config-item-copy">
                    <strong>Thinking effort</strong>
                    <span
                      className={
                        efforts.length ? "assistant-model-hint" : undefined
                      }
                    >
                      {efforts.length
                        ? "Set how much reasoning the model uses."
                        : "This model has a fixed thinking effort."}
                    </span>
                  </div>
                  <ThemedSelect
                    value={config.thinking_level ?? "default"}
                    options={efforts}
                    aria-label="Default thinking effort"
                    disabled={settingsLocked || !efforts.length}
                    contentClassName="assistant-settings-select"
                    placeholder={`Default (${thinkingLabels[defaultEffort]})`}
                    onChange={(value) =>
                      setConfig({
                        ...config,
                        thinking_level:
                          value === "default"
                            ? undefined
                            : (value as AssistantConfig["thinking_level"]),
                      })
                    }
                  />
                </div>
              ) : null}
              <div className="config-preference-row assistant-custom-models">
                <span className="config-item-icon">
                  <Boxes aria-hidden="true" />
                </span>
                <div className="config-item-copy">
                  <strong>Custom models</strong>
                  <span>
                    {customEndpoint
                      ? `${provider?.label ?? config.provider} · ${endpointHost(customEndpoint.base_url)}`
                      : "Connect an OpenAI- or Anthropic-compatible endpoint."}
                  </span>
                </div>
                <div className="assistant-custom-actions">
                  {customEndpoint && config.model ? (
                    <button
                      type="button"
                      className="ghost"
                      aria-label="Edit custom models"
                      title={`Edit ${config.model} and its supported efforts`}
                      data-settings-return="edit"
                      disabled={settingsLocked}
                      onClick={() => {
                        settingsReturnTarget.current = "edit";
                        setModelEditor("edit");
                      }}
                    >
                      Edit
                    </button>
                  ) : null}
                  <button
                    type="button"
                    aria-label="Add custom models"
                    title={
                      customEndpoint
                        ? "Add model IDs to this endpoint or a new one"
                        : "Connect a compatible endpoint"
                    }
                    data-settings-return="add"
                    disabled={settingsLocked}
                    onClick={() => {
                      settingsReturnTarget.current = "add";
                      setModelEditor("add");
                    }}
                  >
                    <Plus size={14} aria-hidden="true" /> Add models
                  </button>
                </div>
              </div>
            </fieldset>
          </section>
          {config.provider === CLAUDE_CODE_PROVIDER ? (
            <RangerClaudeSettings
              mobile={false}
              remote={snapshot.remote_control}
            />
          ) : null}
          {provider?.configured ? children : null}
        </>
      )}
    </div>
  );
}

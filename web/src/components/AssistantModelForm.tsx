import { useState } from "react";
import {
  ASSISTANT_MAX_CUSTOM_MODELS,
  ASSISTANT_THINKING_LEVELS,
  type AssistantConfig,
  type AssistantModelConnection,
  type AssistantSnapshot,
  type AssistantThinkingLevel,
} from "../../../shared/assistant";
import { thinkingLabels } from "../assistantModels";
import { ThemedSelect } from "./ThemedSelect";

export function AssistantModelForm({
  config,
  provider,
  providers,
  selectedModel,
  adding,
  tasksRunning,
  disabled,
  onCancel,
  onSave,
}: {
  config: AssistantConfig;
  provider: AssistantSnapshot["providers"][number] | undefined;
  providers: AssistantSnapshot["providers"];
  selectedModel: AssistantSnapshot["models"][number] | undefined;
  /** Adding starts with no IDs but keeps the selected custom endpoint. */
  adding: boolean;
  tasksRunning: boolean;
  disabled: boolean;
  onCancel(): void;
  onSave(input: AssistantModelConnection): Promise<boolean>;
}) {
  const custom = selectedModel?.custom ?? provider?.custom;
  const [providerId, setProviderId] = useState(
    custom ? (provider?.id ?? "") : "",
  );
  const [model, setModel] = useState(custom && !adding ? config.model : "");
  const [baseUrl, setBaseUrl] = useState(custom?.base_url ?? "");
  const [api, setApi] = useState(custom?.api ?? "openai-completions");
  const [apiKey, setApiKey] = useState("");
  const [thinkingLevels, setThinkingLevels] = useState<
    AssistantThinkingLevel[] | undefined
  >();
  const models = [
    ...new Set(
      model
        .split(/[,\r\n]+/)
        .map((id) => id.trim())
        .filter(Boolean),
    ),
  ];
  const keySaved = providers.some(
    (item) => item.id === providerId.trim() && item.configured,
  );
  const savedModel =
    providerId.trim() === selectedModel?.provider &&
    models.length === 1 &&
    models[0] === selectedModel.id
      ? selectedModel
      : undefined;
  const supportedLevels =
    thinkingLevels ??
    savedModel?.thinking_levels ??
    (savedModel?.custom?.reasoning
      ? ASSISTANT_THINKING_LEVELS.slice(0, 5)
      : ["off"]);
  return (
    <form
      className="assistant-custom-model"
      aria-label="Custom model connection"
      onSubmit={async (event) => {
        event.preventDefault();
        if (
          disabled ||
          tasksRunning ||
          !models.length ||
          models.length > ASSISTANT_MAX_CUSTOM_MODELS ||
          !supportedLevels.length
        )
          return;
        if (
          await onSave({
            provider: providerId.trim(),
            model: models[0]!,
            ...(models.length > 1 ? { models } : {}),
            base_url: baseUrl.trim(),
            api,
            ...(apiKey ? { api_key: apiKey } : {}),
            ...(thinkingLevels ? { thinking_levels: thinkingLevels } : {}),
            credential_source: config.credential_source,
          })
        ) {
          setApiKey("");
          setThinkingLevels(undefined);
        }
      }}
    >
      <div className="assistant-settings-body">
        <fieldset disabled={disabled || tasksRunning}>
          <section
            className="assistant-settings-section"
            aria-label="Custom models"
          >
            <label className="form-field">
              <span className="assistant-field-heading">
                <span>Model IDs</span>
                <small
                  className={
                    models.length > ASSISTANT_MAX_CUSTOM_MODELS
                      ? "is-invalid"
                      : undefined
                  }
                >
                  {models.length} / {ASSISTANT_MAX_CUSTOM_MODELS}
                </small>
              </span>
              <textarea
                aria-label="Custom model IDs"
                aria-describedby="assistant-custom-model-ids-hint"
                aria-invalid={models.length > ASSISTANT_MAX_CUSTOM_MODELS}
                required
                rows={3}
                autoFocus
                maxLength={ASSISTANT_MAX_CUSTOM_MODELS * 501}
                autoComplete="off"
                spellCheck={false}
                placeholder="your-model-id"
                value={model}
                onChange={(event) => setModel(event.currentTarget.value)}
              />
            </label>
            <p className="assistant-hint" id="assistant-custom-model-ids-hint">
              Separate IDs with commas or new lines. Each ID can contain up to
              500 characters. Saving updates only these models and selects the
              first.
            </p>
            <fieldset
              className="assistant-thinking-levels"
              aria-label="Supported thinking efforts"
              aria-describedby="assistant-custom-thinking-hint"
            >
              <legend>Supported thinking efforts</legend>
              <div>
                {ASSISTANT_THINKING_LEVELS.map((level) => (
                  <label key={level}>
                    <input
                      type="checkbox"
                      aria-label={`Support ${thinkingLabels[level]} thinking`}
                      checked={supportedLevels.includes(level)}
                      onChange={(event) =>
                        setThinkingLevels(
                          ASSISTANT_THINKING_LEVELS.filter((item) =>
                            item === level
                              ? event.currentTarget.checked
                              : supportedLevels.includes(item),
                          ),
                        )
                      }
                    />
                    <span>{thinkingLabels[level]}</span>
                  </label>
                ))}
              </div>
            </fieldset>
            <p className="assistant-hint" id="assistant-custom-thinking-hint">
              Select the levels your endpoint supports for all listed models.
              Choose Off alone to disable thinking. Leave unchanged to keep
              existing levels.
            </p>
            {!supportedLevels.length ? (
              <p className="assistant-hint is-error" role="alert">
                Select at least one effort.
              </p>
            ) : null}
          </section>
          <section
            className="assistant-settings-section assistant-endpoint"
            aria-label="Custom endpoint"
          >
            <h4>Endpoint</h4>
            <label className="form-field">
              <span>Provider ID</span>
              <input
                aria-label="Custom provider ID"
                required
                maxLength={64}
                pattern="[a-zA-Z0-9][a-zA-Z0-9_.:-]*"
                autoComplete="off"
                spellCheck={false}
                placeholder="my-provider"
                value={providerId}
                onChange={(event) => setProviderId(event.currentTarget.value)}
              />
            </label>
            <label className="form-field">
              <span>API format</span>
              <ThemedSelect
                aria-label="Custom API format"
                value={api}
                options={[
                  {
                    value: "openai-completions",
                    label: "OpenAI Chat Completions",
                  },
                  { value: "openai-responses", label: "OpenAI Responses" },
                  { value: "anthropic-messages", label: "Anthropic Messages" },
                ]}
                onChange={(value) => setApi(value as typeof api)}
              />
            </label>
            <label className="form-field">
              <span>API base URL</span>
              <input
                type="url"
                aria-label="Custom API base URL"
                required
                maxLength={2000}
                autoComplete="off"
                spellCheck={false}
                placeholder="https://api.example.com/v1"
                value={baseUrl}
                onChange={(event) => setBaseUrl(event.currentTarget.value)}
              />
            </label>
            <label className="form-field">
              <span>API key</span>
              <input
                type="password"
                aria-label="Custom API key"
                required={!keySaved}
                maxLength={10000}
                autoComplete="new-password"
                spellCheck={false}
                placeholder={
                  keySaved ? "Leave blank to keep the saved key" : "API key"
                }
                value={apiKey}
                onChange={(event) => setApiKey(event.currentTarget.value)}
              />
            </label>
            <p className="assistant-hint">
              {config.credential_source === "pi"
                ? "Saved to Pi on the bridge host and shared with Pi."
                : "Saved for Ranger on the bridge host."}{" "}
              For a local server without authentication, enter a dummy key.
            </p>
          </section>
          {tasksRunning ? (
            <p className="assistant-hint">
              Stop running tasks before changing a model connection.
            </p>
          ) : null}
        </fieldset>
      </div>
      <div className="assistant-settings-save assistant-settings-actions">
        <button
          type="button"
          className="ghost"
          aria-label="Cancel custom model changes"
          disabled={disabled}
          onClick={onCancel}
        >
          Cancel
        </button>
        <button
          className="assistant-settings-primary"
          type="submit"
          disabled={
            disabled ||
            tasksRunning ||
            !models.length ||
            models.length > ASSISTANT_MAX_CUSTOM_MODELS ||
            !supportedLevels.length
          }
        >
          Save custom models
        </button>
      </div>
    </form>
  );
}

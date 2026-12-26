import { useEffect, useRef, useState } from "react";
import { ChevronDown, SlidersHorizontal } from "lucide-react";
import { call, reason, type Chat, type ChatSettings } from "./localChatFeed";
import "./LocalSettings.css";

type Model = {
  value: string;
  label: string;
  efforts?: string[];
  default_effort?: string;
};
type Options = {
  models: Model[];
  modes: string[];
  current?: string;
  active_model_only?: boolean;
  mode?: string;
  effort?: string;
};
type Choices = { options: Options; settings: ChatSettings };

function permission(agent: string, mode: string) {
  if (mode === "read-only") return "Read only";
  if (mode === "plan") return "Plan";
  if (mode === "acceptEdits") return "Accept edits";
  if (mode === "default" && agent === "codex") return "Workspace write";
  return "Default";
}

function modelTitle(agent: string, model: string | null) {
  if (agent === "dsh" && model) {
    // DSH passes an opaque provider/model pair as the select value.
    try {
      const pair = JSON.parse(model);
      if (Array.isArray(pair) && typeof pair[1] === "string") return pair[1];
    } catch {
      /* A plain id is already readable. */
    }
  }
  return model;
}

function SettingsDialog({
  chat,
  disabled,
  close,
  sync,
}: {
  chat: Chat;
  disabled: boolean;
  close: () => void;
  sync: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [data, setData] = useState<Choices>();
  const [draft, setDraft] = useState<ChatSettings>({
    model: null,
    effort: null,
    mode: null,
  });
  const [saving, setSaving] = useState(false);
  const [applied, setApplied] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    const element = dialog.current!;
    element.showModal();
    let live = true;
    call<Choices>("options", { id: chat.id })
      .then((result) => {
        if (!live) return;
        setData(result);
        setDraft(result.settings);
      })
      .catch((err) => {
        if (live) setError(reason(err));
      });
    return () => {
      live = false;
      element.close();
    };
  }, [chat.id]);

  const options = data?.options;
  const current = options?.models.find((m) => m.value === options.current);
  const model = draft.model
    ? options?.models.find((m) => m.value === draft.model)
    : current;
  const switching =
    options?.active_model_only &&
    draft.model &&
    draft.model !== options.current;
  const efforts = model?.efforts ?? [];
  const effortLabel =
    chat.agent === "kimi"
      ? "Thinking"
      : chat.agent === "pi"
        ? "Thinking level"
        : "Reasoning effort";
  const unavailable = Boolean(
    (draft.model && !model) ||
      (draft.effort && !efforts.includes(draft.effort)),
  );
  function pickModel(value: string) {
    setApplied(false);
    const next = options?.models.find((m) => m.value === value);
    const choices = next?.efforts ?? [];
    const effort = [draft.effort, next?.default_effort, choices[0]].find(
      (v) => v && choices.includes(v),
    );
    setDraft({ ...draft, model: value || null, effort: effort ?? null });
  }
  async function save() {
    setSaving(true);
    setError("");
    try {
      const result = await call<Choices>("configure", {
        id: chat.id,
        settings: draft,
      });
      sync();
      if (
        switching &&
        result.options?.models.find((m) => m.value === draft.model)?.efforts
          ?.length
      ) {
        setData(result);
        setDraft(result.settings);
        setApplied(true);
        setSaving(false);
      } else close();
    } catch (err) {
      setError(reason(err));
      setSaving(false);
    }
  }

  return (
    <dialog
      className="local-settings"
      ref={dialog}
      aria-labelledby="local-settings-title"
      onCancel={(e) => {
        e.preventDefault();
        if (!saving) close();
      }}
    >
      <h2 id="local-settings-title">{chat.label} settings</h2>
      <p>Changes apply to the next message in this tab.</p>
      {!options && !error && (
        <p role="status">Loading options from {chat.label}...</p>
      )}
      {options && (
        <>
          {options.models.length > 0 && (
            <label>
              Model
              <select
                value={draft.model ?? ""}
                disabled={saving}
                onChange={(e) => pickModel(e.target.value)}
              >
                {!data.settings.model && (
                  <option value="">
                    Agent default{current ? " (" + current.label + ")" : ""}
                  </option>
                )}
                {draft.model && !model && (
                  <option disabled value={draft.model}>
                    {draft.model} (unavailable)
                  </option>
                )}
                {options.models.map((m) => (
                  <option key={m.value} value={m.value}>
                    {m.label}
                  </option>
                ))}
              </select>
            </label>
          )}
          {switching && (
            <p role="status">Save the model to load its thinking options.</p>
          )}
          {applied && (
            <p role="status">
              Model saved. You can now adjust thinking for this model.
            </p>
          )}
          {model && efforts.length > 0 && (
            <label>
              {effortLabel}
              <select
                value={draft.effort ?? ""}
                disabled={saving}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    model: model.value,
                    effort: e.target.value,
                  })
                }
              >
                {(!draft.effort || unavailable) && (
                  <option disabled value={draft.effort ?? ""}>
                    {unavailable
                      ? "Choose an effort"
                      : "Agent default" +
                        (options.effort ? " (" + options.effort + ")" : "")}
                  </option>
                )}
                {efforts.map((level) => (
                  <option key={level} value={level}>
                    {chat.agent === "kimi" &&
                    (level === "on" || level === "off")
                      ? level === "on"
                        ? "On"
                        : "Off"
                      : level}
                  </option>
                ))}
              </select>
            </label>
          )}
          {options.modes.length > 0 && (
            <label>
              Permissions
              <select
                value={draft.mode ?? ""}
                disabled={saving}
                onChange={(e) =>
                  setDraft({ ...draft, mode: e.target.value || null })
                }
              >
                {!data.settings.mode && (
                  <option value="">
                    Use agent settings
                    {options.mode && options.modes.includes(options.mode)
                      ? " (" + permission(chat.agent, options.mode) + ")"
                      : ""}
                  </option>
                )}
                {options.modes.map((mode) => (
                  <option key={mode} value={mode}>
                    {permission(chat.agent, mode)}
                  </option>
                ))}
              </select>
              {draft.mode && (
                <small>
                  {chat.agent === "codex"
                    ? draft.mode === "read-only"
                      ? "Writes require approval."
                      : "Allows workspace edits. Escalations require approval."
                    : chat.agent === "kimi"
                      ? draft.mode === "plan"
                        ? "Plan changes without executing tools."
                        : "Ask for approval before running tools."
                      : draft.mode === "plan"
                        ? "Plan changes before editing files."
                        : draft.mode === "acceptEdits"
                          ? "Allows file edits without individual approvals."
                          : "Use Claude's standard approval prompts."}
                </small>
              )}
            </label>
          )}
          {unavailable && (
            <p role="alert">Choose an available model and reasoning effort.</p>
          )}
          {!options.modes.length && !options.models.length && (
            <p role="status">
              No choices available. Check the agent configuration and sign-in on
              the server.
            </p>
          )}
        </>
      )}
      {error && <p role="alert">{error}</p>}
      <footer>
        <button
          type="button"
          className="secondary-btn"
          disabled={saving}
          onClick={close}
        >
          {applied ? "Close" : "Cancel"}
        </button>
        <button
          type="button"
          className="primary-btn"
          disabled={
            disabled ||
            saving ||
            !options ||
            unavailable ||
            !(options.models.length || options.modes.length)
          }
          onClick={() => void save()}
        >
          {saving ? "Saving..." : switching ? "Save model" : "Save"}
        </button>
      </footer>
    </dialog>
  );
}

export function LocalSettings({
  chat,
  settings,
  disabled,
  sync,
}: {
  chat: Chat;
  settings: ChatSettings;
  disabled: boolean;
  sync: () => void;
}) {
  const [open, setOpen] = useState(false);
  const label = [
    modelTitle(chat.agent, settings.model),
    settings.effort && chat.agent === "kimi"
      ? "Thinking " + settings.effort
      : settings.effort,
    settings.mode && permission(chat.agent, settings.mode),
  ]
    .filter(Boolean)
    .join(" \u00b7 ");
  return (
    <>
      <button
        type="button"
        className="ghost local-settings-trigger"
        aria-label={label ? "Agent settings, " + label : "Agent settings"}
        title={
          disabled
            ? "Settings available when connected and idle"
            : (label || "Agent settings") +
              " (loads options from " +
              chat.label +
              ")"
        }
        aria-haspopup="dialog"
        disabled={disabled}
        onClick={() => setOpen(true)}
      >
        <SlidersHorizontal size={15} aria-hidden />
        <span>{label || "Agent settings"}</span>
        <ChevronDown size={13} aria-hidden />
      </button>
      {open && (
        <SettingsDialog
          chat={chat}
          disabled={disabled}
          close={() => setOpen(false)}
          sync={sync}
        />
      )}
    </>
  );
}

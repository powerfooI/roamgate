import { useCallback, useEffect, useRef, useState } from "react";
import { store } from "../store";
import { UI_LOCALE } from "../uiLocale";
import { useConnectionClient } from "../useConnectionClient";
import "./AutoSyncRepositoriesSettings.css";

type AutoSyncStatus = "updated" | "up_to_date" | "skipped" | "failed";

type AutoSyncConfig = {
  key: string;
  enabled: boolean;
  interval_minutes: number;
  checkout_path?: string;
  host?: string;
  last_run_at?: string;
  last_status?: AutoSyncStatus;
  last_message?: string;
  last_branch?: string;
  running?: boolean;
};

type AutoSyncConfigList = {
  configs: AutoSyncConfig[];
  path: string;
};

export function AutoSyncRepositoriesSettings() {
  const connectionClient = useConnectionClient();
  const [data, setData] = useState<AutoSyncConfigList | null>(null);
  const [savingKeys, setSavingKeys] = useState<Set<string>>(() => new Set());
  const [error, setError] = useState("");
  const loading = !data && !error;
  const requestSequence = useRef(0);

  const load = useCallback(async () => {
    const requestId = ++requestSequence.current;
    try {
      const result = await connectionClient.call(
        "settings.workspace_auto_sync.list",
      );
      if (
        connectionClient.isCurrent() &&
        requestId === requestSequence.current
      ) {
        setData(result as AutoSyncConfigList);
        setError("");
      }
    } catch (loadError) {
      if (
        connectionClient.isCurrent() &&
        requestId === requestSequence.current
      ) {
        setError((loadError as Error).message);
      }
    }
  }, [connectionClient]);

  useEffect(() => {
    setData(null);
    setSavingKeys(new Set());
    setError("");
    // Schedule from completion so a slow connection can finish its first load.
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      await load();
      if (!stopped) timer = setTimeout(poll, 5_000);
    };
    void poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
      requestSequence.current += 1;
    };
  }, [load]);

  const setEnabled = async (config: AutoSyncConfig, enabled: boolean) => {
    if (!connectionClient.isCurrent()) return;
    setSavingKeys((current) => new Set(current).add(config.key));
    const result = await store.setWorkspaceAutoSyncConfigEnabled(
      config.key,
      enabled,
    );
    if (result && connectionClient.isCurrent()) await load();
    if (!connectionClient.isCurrent()) return;
    setSavingKeys((current) => {
      const next = new Set(current);
      next.delete(config.key);
      return next;
    });
  };

  return (
    <>
      {loading ? (
        <div className="auto-sync-config-loading" role="status">
          <span className="hook-loading-mark" />
          <span>Loading repository configurations...</span>
        </div>
      ) : (
        <div className="auto-sync-config-content">
          {error ? <p className="modal-error">{error}</p> : null}
          {data?.configs.length ? (
            <div className="auto-sync-config-list">
              {data.configs.map((config) => {
                const saving = savingKeys.has(config.key);
                return (
                  <div className="auto-sync-config-item" key={config.key}>
                    <div className="auto-sync-config-main">
                      <div className="auto-sync-config-heading">
                        <strong>{configName(config)}</strong>
                        <span
                          className={
                            "auto-sync-status auto-sync-status-" +
                            (config.running
                              ? "syncing"
                              : (config.last_status ?? "idle"))
                          }
                        >
                          {config.running
                            ? "Syncing"
                            : statusLabel(config.last_status)}
                        </span>
                      </div>
                      <code title={configLocation(config)}>
                        {configLocation(config)}
                      </code>
                      <div className="auto-sync-config-meta">
                        <span>Every {config.interval_minutes} min</span>
                        <span>{formatLastRun(config.last_run_at)}</span>
                        {config.last_branch ? (
                          <span>Branch {config.last_branch}</span>
                        ) : null}
                      </div>
                      {config.last_message ? (
                        <p title={config.last_message}>{config.last_message}</p>
                      ) : null}
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-label={"Automatic updates for " + configName(config)}
                      aria-checked={config.enabled}
                      className={
                        "settings-switch" + (config.enabled ? " is-on" : "")
                      }
                      disabled={saving}
                      onClick={() => void setEnabled(config, !config.enabled)}
                    >
                      <span />
                    </button>
                  </div>
                );
              })}
            </div>
          ) : error ? null : (
            <div className="auto-sync-config-empty">
              <strong>No saved repositories</strong>
              <span>
                Enable automatic updates from a Workspace context menu first.
              </span>
            </div>
          )}
          {data?.path ? (
            <div className="auto-sync-config-store">
              <span>Settings</span>
              <code title={data.path}>{data.path}</code>
            </div>
          ) : null}
        </div>
      )}
    </>
  );
}

function configName(config: AutoSyncConfig) {
  const path = config.checkout_path || config.key;
  const parts = path.replace(/\/+$/, "").split("/");
  return parts[parts.length - 1] || path;
}

function configLocation(config: AutoSyncConfig) {
  if (config.checkout_path) {
    return config.host
      ? config.host + ":" + config.checkout_path
      : config.checkout_path;
  }
  return config.key;
}

function statusLabel(status?: AutoSyncStatus) {
  switch (status) {
    case "updated":
      return "Updated";
    case "up_to_date":
      return "Up to date";
    case "skipped":
      return "Skipped";
    case "failed":
      return "Failed";
    default:
      return "Not run";
  }
}

function formatLastRun(value?: string) {
  if (!value) return "Never run";
  const date = new Date(value);
  return Number.isNaN(date.valueOf())
    ? value
    : "Last run " + date.toLocaleString(UI_LOCALE);
}

import { RefreshCw, ShieldCheck, X } from "lucide-react";
import { useEffect, useState } from "react";
import {
  ASSISTANT_MAX_WORKSPACES,
  type AssistantWorkspaceRef,
} from "../../../shared/assistant";
import { assistantWorkspaceKey as workspaceKey } from "../assistant";
import { useSystemBack } from "../systemBack";
import type { AssistantSettingsFields } from "./AssistantSettings";
import { ConfirmDialog } from "./ModalDialogs";
import { truncatedScopeMessage } from "./useAssistantControls";

function includesWorkspace(
  workspaces: AssistantWorkspaceRef[],
  workspace: AssistantWorkspaceRef,
) {
  return workspaces.some(
    (item) => workspaceKey(item) === workspaceKey(workspace),
  );
}

function toggleWorkspace(
  workspaces: AssistantWorkspaceRef[],
  workspace: AssistantWorkspaceRef,
) {
  return includesWorkspace(workspaces, workspace)
    ? workspaces.filter(
        (item) => workspaceKey(item) !== workspaceKey(workspace),
      )
    : [
        ...workspaces,
        {
          connection_id: workspace.connection_id,
          workspace_id: workspace.workspace_id,
        },
      ];
}

export function AssistantWorkspaceAccess({
  controls,
  config,
  setConfig,
  settingsLocked,
  children,
}: AssistantSettingsFields) {
  const {
    snapshot,
    connected,
    authPending,
    executing,
    highPermission,
    allWorkspacesAllowed,
    workspaces,
    contextErrors,
    contextLoading,
    contextTruncated,
    loadContext,
    busy,
    run,
  } = controls;
  const [confirmApproval, setConfirmApproval] = useState(false);
  useSystemBack(confirmApproval, () => setConfirmApproval(false), "popup");
  useEffect(() => {
    if (executing || snapshot.running || !connected || authPending)
      setConfirmApproval(false);
  }, [executing, snapshot.running, connected, authPending]);
  const unavailableWorkspaces = config.allowed_workspaces.filter(
    (ref) => !includesWorkspace(workspaces, ref),
  );

  const allAllowedWorkspaces = Array.from(
    new Map(
      [...config.allowed_workspaces, ...workspaces].map((workspace) => [
        workspaceKey(workspace),
        {
          connection_id: workspace.connection_id,
          workspace_id: workspace.workspace_id,
        },
      ]),
    ).values(),
  );

  return (
    <>
      <div className="config-preference-row assistant-permission-toggle">
        <span className="config-item-icon">
          <ShieldCheck aria-hidden="true" />
        </span>
        <div className="config-item-copy">
          <strong>High-permission mode</strong>
          <span id="ranger-high-permission-description">
            {highPermission && !allWorkspacesAllowed
              ? "Applies only to your selected workspaces."
              : "Allow all current and future workspaces and skip action confirmations."}
          </span>
        </div>
        <button
          type="button"
          role="switch"
          aria-label="High-permission mode"
          aria-describedby="ranger-high-permission-description"
          aria-checked={highPermission}
          className={`settings-switch${highPermission ? " is-on" : ""}`}
          disabled={
            busy ||
            !connected ||
            !!authPending ||
            (!highPermission && (executing || snapshot.running))
          }
          onClick={() => {
            if (highPermission)
              void run("configure_approval", {
                approval_mode: "manual",
              });
            else setConfirmApproval(true);
          }}
        >
          <span />
        </button>
      </div>
      {highPermission && !allWorkspacesAllowed ? (
        <button
          type="button"
          className="assistant-permission-upgrade"
          disabled={
            busy || !connected || !!authPending || executing || snapshot.running
          }
          onClick={() => {
            setConfirmApproval(true);
          }}
        >
          Enable high permission for all workspaces
        </button>
      ) : null}
      <section
        className="assistant-settings-section"
        aria-label="Workspace access"
      >
        <div className="assistant-workspaces-heading">
          <span>
            Allowed workspaces
            <small>
              {allWorkspacesAllowed
                ? "All"
                : `${workspaces.filter((workspace) => includesWorkspace(config.allowed_workspaces, workspace)).length} of ${workspaces.length}`}
            </small>
          </span>
          {!allWorkspacesAllowed ? (
            <>
              <button
                type="button"
                className="ghost"
                aria-label="Select all available Ranger workspaces"
                disabled={
                  contextLoading ||
                  settingsLocked ||
                  !workspaces.length ||
                  allAllowedWorkspaces.length > ASSISTANT_MAX_WORKSPACES ||
                  workspaces.every((workspace) =>
                    includesWorkspace(config.allowed_workspaces, workspace),
                  )
                }
                onClick={() =>
                  setConfig({
                    ...config,
                    allowed_workspaces: allAllowedWorkspaces,
                  })
                }
              >
                Select all
              </button>
              <button
                type="button"
                className="ghost"
                aria-label="Clear allowed Ranger workspaces"
                disabled={
                  contextLoading ||
                  settingsLocked ||
                  !config.allowed_workspaces.length
                }
                onClick={() => setConfig({ ...config, allowed_workspaces: [] })}
              >
                Clear
              </button>
            </>
          ) : null}
          <button
            type="button"
            className="assistant-icon-button"
            aria-label="Refresh Ranger workspaces"
            title="Refresh workspaces"
            disabled={contextLoading || !connected}
            onClick={() => void loadContext()}
          >
            <RefreshCw size={14} />
          </button>
        </div>
        <p className="assistant-hint">
          {allWorkspacesAllowed
            ? "Ranger can access all current and future workspaces. Turn off high-permission mode to restore your selection."
            : highPermission
              ? "Ranger can act without confirmation in the selected workspaces when connected."
              : "Ranger uses the selected workspaces when connected and asks before taking action."}{" "}
          Workspace status, conversations, terminal output, and diffs may be
          sent to your model provider.
        </p>
        {!allWorkspacesAllowed &&
        allAllowedWorkspaces.length > ASSISTANT_MAX_WORKSPACES ? (
          <p className="assistant-hint">
            {`Select up to ${ASSISTANT_MAX_WORKSPACES} workspaces individually; Select all exceeds this limit.`}
          </p>
        ) : null}
        <fieldset className="assistant-workspaces" disabled={settingsLocked}>
          {workspaces.map((workspace) => (
            <label
              key={workspaceKey(workspace)}
              className="assistant-workspace-choice"
            >
              <input
                type="checkbox"
                checked={
                  allWorkspacesAllowed ||
                  includesWorkspace(config.allowed_workspaces, workspace)
                }
                disabled={
                  allWorkspacesAllowed ||
                  (config.allowed_workspaces.length >=
                    ASSISTANT_MAX_WORKSPACES &&
                    !includesWorkspace(config.allowed_workspaces, workspace))
                }
                onChange={() =>
                  setConfig({
                    ...config,
                    allowed_workspaces: toggleWorkspace(
                      config.allowed_workspaces,
                      workspace,
                    ),
                  })
                }
              />
              <span>
                {workspace.label}
                <small>{workspace.connection_label}</small>
              </span>
            </label>
          ))}
          {unavailableWorkspaces.length ? (
            <div role="group" aria-label="Unavailable authorized workspaces">
              <p className="assistant-hint">
                Unavailable authorized workspaces. Remove permissions
                individually, then save settings.
              </p>
              {unavailableWorkspaces.map((ref) => (
                <div
                  key={workspaceKey(ref)}
                  className="assistant-workspace-choice"
                >
                  <span>
                    {ref.workspace_id}
                    <small>{ref.connection_id}</small>
                  </span>
                  <button
                    type="button"
                    className="assistant-icon-button"
                    aria-label={`Remove unavailable workspace ${ref.workspace_id} on ${ref.connection_id}`}
                    title="Remove workspace permission"
                    disabled={allWorkspacesAllowed}
                    onClick={() =>
                      setConfig({
                        ...config,
                        allowed_workspaces: config.allowed_workspaces.filter(
                          (candidate) =>
                            workspaceKey(candidate) !== workspaceKey(ref),
                        ),
                      })
                    }
                  >
                    <X size={12} aria-hidden="true" />
                  </button>
                </div>
              ))}
            </div>
          ) : null}
          {!workspaces.length ? (
            <span className="assistant-hint">
              {contextLoading
                ? "Loading workspaces"
                : "No connected workspaces available"}
            </span>
          ) : null}
        </fieldset>
        {contextTruncated ? (
          <p className="assistant-hint" role="alert">
            {allWorkspacesAllowed
              ? truncatedScopeMessage
              : "Only part of the workspace list is available. Refresh after reducing the number of workspaces."}
          </p>
        ) : null}
        {contextErrors.map((message) => (
          <p key={message} className="assistant-hint">
            {message}
          </p>
        ))}
      </section>
      {children}
      <ConfirmDialog
        open={confirmApproval}
        title="Enable high-permission mode?"
        message="Ranger will be allowed to read and manage all current and future workspaces across your connections. Workspace status, conversations, terminal output, and diffs may be sent to your selected model provider. Ranger can run supported operations and create schedules without approval, including setup hooks and starting agents. Applies to new questions and new or edited tasks until disabled. Disabling restores your manual workspace selection."
        confirmLabel="Enable high-permission mode"
        onConfirm={() =>
          void run("configure_approval", {
            approval_mode: "auto",
            workspace_scope: "all",
          })
        }
        onClose={() => setConfirmApproval(false)}
      />
    </>
  );
}

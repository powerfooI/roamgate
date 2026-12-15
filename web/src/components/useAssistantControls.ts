import {
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import type {
  AssistantConfig,
  AssistantWorkspace,
} from "../../../shared/assistant";
import { bridge } from "../api";
import {
  assistantActionExecuting,
  callAssistant,
  parseAssistantContext,
  pruneAssistantWorkspaceRefs,
  readAssistantState,
  refreshAssistant,
  useAssistantState,
} from "../assistant";
import { useStoreSelector } from "../store";

export const truncatedScopeMessage =
  "The workspace list exceeds Ranger's limit. High-permission questions require the full list. Reduce the number of workspaces or turn off high-permission mode and select a smaller scope.";

// Both chat and Preferences read the bridge snapshot. Only the access editor
// has draft grants that a complete workspace listing can prune.
export function useAssistantControls(
  loadWorkspaces: boolean,
  workspaceDraft?: {
    config: AssistantConfig | null;
    setConfig: Dispatch<SetStateAction<AssistantConfig | null>>;
  },
) {
  const state = useAssistantState();
  const snapshot = state.snapshot;
  const connectionSignature = useStoreSelector((snapshot) =>
    snapshot.connections
      .map(({ id, state, generation }) =>
        JSON.stringify([id, state, generation]),
      )
      .sort()
      .join(","),
  );
  const [workspaces, setWorkspaces] = useState<AssistantWorkspace[]>([]);
  const [contextErrors, setContextErrors] = useState<string[]>([]);
  const [contextLoading, setContextLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [contextTruncated, setContextTruncated] = useState(false);
  const pendingAction = useRef(false);
  const contextSequence = useRef(0);
  const savedWorkspaceGrants = JSON.stringify([
    snapshot?.instance_id,
    snapshot?.config.allowed_workspaces,
  ]);
  const latestSavedWorkspaceGrants = useRef(savedWorkspaceGrants);
  latestSavedWorkspaceGrants.current = savedWorkspaceGrants;
  const highPermission = snapshot?.config.approval_mode === "auto";
  const allWorkspacesAllowed =
    highPermission && snapshot?.config.workspace_scope === "all";
  const connected = state.connectionStatus === "connected";
  const authPending =
    snapshot?.auth?.status === "waiting" ||
    snapshot?.auth?.status === "working";
  const executing = assistantActionExecuting(snapshot);
  const operationBusy = busy || executing;
  const completedActions = (snapshot?.messages ?? [])
    .flatMap((message) => message.actions ?? [])
    .filter((action) => !["pending", "executing"].includes(action.status))
    .map((action) => `${action.id}:${action.status}`)
    .join(",");
  const loadContext = async () => {
    if (!connected || !state.supported) return;
    const sequence = ++contextSequence.current;
    const requestedSavedGrants = savedWorkspaceGrants;
    const requestedDraftGrants = JSON.stringify(
      workspaceDraft?.config?.allowed_workspaces ??
        snapshot?.config.allowed_workspaces,
    );
    setContextLoading(true);
    setContextErrors([]);
    try {
      const result = parseAssistantContext(
        await bridge.call("bridge.assistant.context"),
      );
      if (sequence === contextSequence.current) {
        setWorkspaces(result.workspaces);
        setContextErrors(result.errors);
        setContextTruncated(result.truncated ?? false);
        workspaceDraft?.setConfig((draft) => {
          const current = readAssistantState().snapshot;
          const currentSavedGrants = current
            ? JSON.stringify([
                current.instance_id,
                current.config.allowed_workspaces,
              ])
            : latestSavedWorkspaceGrants.current;
          // A complete listing still predates grants checked locally or pushed
          // from another client while this request was in flight. Only prune
          // the unchanged draft that the request originally observed.
          if (
            !draft ||
            requestedSavedGrants !== currentSavedGrants ||
            requestedDraftGrants !== JSON.stringify(draft.allowed_workspaces)
          )
            return draft;
          return {
            ...draft,
            allowed_workspaces: pruneAssistantWorkspaceRefs(
              draft.allowed_workspaces,
              result,
            ),
          };
        });
      }
      return result;
    } catch (cause) {
      if (sequence === contextSequence.current)
        setContextErrors([
          cause instanceof Error ? cause.message : String(cause),
        ]);
    } finally {
      if (sequence === contextSequence.current) setContextLoading(false);
    }
  };

  useEffect(() => {
    const sequence = contextSequence;
    if (loadWorkspaces && connected && state.supported) void loadContext();
    return () => {
      sequence.current++;
    };
    // Refresh when hosts change or actions finish, keeping unsaved config intact.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    loadWorkspaces,
    connected,
    state.supported,
    completedActions,
    connectionSignature,
    snapshot?.instance_id,
  ]);
  const run = async (action: string, params: Record<string, unknown> = {}) => {
    if (
      pendingAction.current ||
      (executing &&
        action !== "stop" &&
        action !== "configure_approval" &&
        action !== "configure_chat" &&
        !action.startsWith("task.")) ||
      ((action === "action.confirm" || action === "action.cancel") &&
        snapshot?.running) ||
      ((action === "new_session" || action === "select_session") &&
        (!connected || snapshot?.running || authPending))
    )
      return false;
    pendingAction.current = true;
    setBusy(true);
    setError(null);
    try {
      await callAssistant(action, params);
      return true;
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
      if (action === "configure_chat") await refreshAssistant().catch(() => {});
      return false;
    } finally {
      pendingAction.current = false;
      setBusy(false);
    }
  };

  return {
    state,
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
    pendingAction,
    busy,
    setBusy,
    error,
    setError,
    operationBusy,
    run,
  };
}

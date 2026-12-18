import { useEffect, useEffectEvent, useId, useRef, useState } from "react";
import type { WorkBoard, WorkProject } from "../../../shared/work";
import type { WorkspacePathInfo } from "../../../shared/workspacePath";
import { bridge } from "../api";
import {
  type CoordinatorMember,
  coordinatorBrief,
  coordinatorProjectRoots,
  coordinatorRef,
  defaultCoordinatorDir,
  folderProject,
} from "../folderCoordinator";
import { store, useStoreSelector } from "../store";
import { loadWorkBoard, workCall } from "../work";
import { applyWorkspaceTreeOps } from "../workspaceTreeStore";
import { CloseButton } from "./CloseButton";
import { ThemedSelect } from "./ThemedSelect";
import { focusDialogElement } from "./dialogFocus";
import "./CreateWorkspaceDialog.css";

export type FolderCoordinatorTarget = {
  nodeId: string;
  folder: string;
  members: CoordinatorMember[];
};

type Profile = { name: string; label: string; default: boolean };

/** What the directory field leads to on the chosen server. */
type DirCheck =
  | { kind: "ok"; path: string }
  | { kind: "create"; parent: string; name: string }
  | { kind: "error"; message: string };

const PLAIN_CLAUDE = "";

function splitLast(path: string): { parent: string; name: string } | null {
  const trimmed = path.trim().replace(/\/+$/, "");
  const at = trimmed.lastIndexOf("/");
  if (at <= 0 || at === trimmed.length - 1) return null;
  return { parent: trimmed.slice(0, at), name: trimmed.slice(at + 1) };
}

async function checkDir(
  connectionId: string,
  input: string,
): Promise<DirCheck> {
  const info = (await bridge.callConnection(connectionId, "workspace.path", {
    path: input,
  })) as WorkspacePathInfo;
  if (!info.error) return { kind: "ok", path: info.path };
  // One missing level is made: `~/devel/<folder>` most often.
  const split = splitLast(input);
  if (split) {
    const parent = (await bridge.callConnection(
      connectionId,
      "workspace.path",
      { path: split.parent },
    )) as WorkspacePathInfo;
    if (!parent.error)
      return { kind: "create", parent: parent.path, name: split.name };
  }
  return { kind: "error", message: info.error };
}

/**
 * Starts a group's coordinator: its workspace, its agent, the group's
 * link to it, the Work project it coordinates and its brief.
 */
export async function startFolderCoordinator(options: {
  target: FolderCoordinatorTarget;
  connectionId: string;
  connectionLabel: string;
  label: string;
  dir: DirCheck & { kind: "ok" | "create" };
  profile: string;
}): Promise<{ workspaceId: string; paneId: string }> {
  const { target, connectionId, label, dir, profile } = options;
  const created = (await bridge.callConnection(
    connectionId,
    "workspace.create",
    {
      label,
      cwd: dir.kind === "ok" ? dir.path : dir.parent,
      focus: false,
    },
  )) as {
    root_pane?: { pane_id?: string; workspace_id?: string };
    workspace?: { workspace_id?: string };
  };
  const workspaceId =
    created?.workspace?.workspace_id ?? created?.root_pane?.workspace_id;
  const paneId = created?.root_pane?.pane_id;
  if (!workspaceId || !paneId)
    throw new Error("Herdr did not open the coordinator's workspace.");
  let path = dir.kind === "ok" ? dir.path : "";
  const send = (text: string) =>
    bridge.callConnection(connectionId, "pane.send_text", {
      pane_id: paneId,
      text,
    });
  if (dir.kind === "create") {
    const made = (await bridge.callConnection(connectionId, "file.mkdir", {
      workspace_id: workspaceId,
      directory: "",
      name: dir.name,
    })) as { path?: string };
    // file.mkdir answers with the path under the workspace's directory.
    path =
      made?.path && /^(?:\/|[A-Za-z]:[\\/])/.test(made.path)
        ? made.path
        : `${dir.parent.replace(/[\\/]+$/, "")}/${dir.name}`;
    await send(` cd '${path.replace(/'/g, "'\\''")}'\r`);
  }
  let command = "claude";
  if (profile) {
    const launch = (await bridge.callConnection(
      connectionId,
      "agent_profile.launch",
      { pane_id: paneId, profile },
    )) as { text?: string | null };
    if (typeof launch?.text === "string" && launch.text) command = launch.text;
  }
  await send(`${command}\r`);
  const address = `${connectionId}/${paneId}`;
  await applyWorkspaceTreeOps([
    {
      op: "set_coordinator",
      node: target.nodeId,
      coordinator: coordinatorRef({ connectionId, workspaceId, label, path }),
    },
  ]);
  const board: WorkBoard | null = await loadWorkBoard().catch(() => null);
  const existing: WorkProject | null = folderProject(
    board?.projects ?? [],
    target.folder,
  );
  const reply = await workCall<{ project: WorkProject }>("project.set", {
    name: existing?.name ?? target.folder,
    ...(existing ? { id: existing.id } : {}),
    roots: coordinatorProjectRoots(existing, [
      ...target.members,
      { connectionId, path },
    ]),
    coordinator: { session: address },
  });
  await workCall("coordinator.brief", {
    connection_id: connectionId,
    pane_id: paneId,
    text: coordinatorBrief({
      folder: target.folder,
      project: reply?.project?.name ?? target.folder,
      address,
      members: target.members,
    }),
  });
  return { workspaceId, paneId };
}

export function FolderCoordinatorDialog({
  target,
  onClose,
}: {
  target: FolderCoordinatorTarget | null;
  onClose: () => void;
}) {
  const connections = useStoreSelector((state) => state.connections);
  const activeConnectionId = useStoreSelector(
    (state) => state.activeConnectionId,
  );
  const ready = connections.filter((each) => each.state === "ready");
  const open = !!target;
  const [connectionId, setConnectionId] = useState("");
  const [label, setLabel] = useState("");
  const [dir, setDir] = useState("");
  const dirEdited = useRef(false);
  const [profiles, setProfiles] = useState<Profile[] | null>(null);
  const [profile, setProfile] = useState(PLAIN_CLAUDE);
  const [check, setCheck] = useState<{ key: string; result: DirCheck } | null>(
    null,
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const labelRef = useRef<HTMLInputElement>(null);
  const hintId = useId();
  const onCloseEvent = useEffectEvent(onClose);

  // The server most of the group's workspaces are on, else the page's.
  useEffect(() => {
    if (!target) return;
    const counts = new Map<string, number>();
    for (const member of target.members)
      counts.set(
        member.connectionId,
        (counts.get(member.connectionId) ?? 0) + 1,
      );
    const readyIds = new Set(
      store
        .get()
        .connections.filter((each) => each.state === "ready")
        .map((each) => each.id),
    );
    const best = [...counts.entries()]
      .filter(([id]) => readyIds.has(id))
      .sort((a, b) => b[1] - a[1])[0]?.[0];
    setConnectionId(best ?? store.get().activeConnectionId);
    setLabel(`${target.folder} coordinator`);
    dirEdited.current = false;
    setBusy(false);
    setError("");
    const cancelFocus = focusDialogElement(labelRef.current, { select: true });
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onCloseEvent();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      cancelFocus();
      window.removeEventListener("keydown", onKey);
    };
  }, [target]);

  useEffect(() => {
    if (!target || !connectionId || dirEdited.current) return;
    setDir(defaultCoordinatorDir(target.folder, connectionId, target.members));
  }, [target, connectionId]);

  useEffect(() => {
    if (!open || !connectionId) return;
    let live = true;
    setProfiles(null);
    void bridge.callConnection(connectionId, "settings.profiles.get").then(
      (result: { profiles?: Record<string, unknown>[]; default?: string }) => {
        if (!live) return;
        const list = (result?.profiles ?? []).map((each) => ({
          name: String(each.name),
          label: String(each.label ?? each.name),
          default: each.name === result.default,
        }));
        setProfiles(list);
        setProfile(list.find((each) => each.default)?.name ?? PLAIN_CLAUDE);
      },
      () => {
        if (live) setProfiles([]);
      },
    );
    return () => {
      live = false;
    };
  }, [open, connectionId]);

  const input = dir.trim();
  const checkKey = `${connectionId}\n${input}`;
  useEffect(() => {
    if (!open || !connectionId || !input) return;
    let live = true;
    const timer = setTimeout(() => {
      void checkDir(connectionId, input).then(
        (result) => {
          if (live) setCheck({ key: checkKey, result });
        },
        (failure: Error) => {
          if (live)
            setCheck({
              key: checkKey,
              result: { kind: "error", message: failure.message },
            });
        },
      );
    }, 200);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [open, connectionId, input, checkKey]);

  if (!target) return null;
  const checked = check?.key === checkKey ? check.result : null;
  const checking = !!input && !checked;
  const connection = connections.find((each) => each.id === connectionId);
  const reason = !connection
    ? "Choose a connected server."
    : connection.state !== "ready"
      ? "That server is not connected."
      : !input
        ? "Choose the coordinator's directory."
        : null;
  const submit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (busy || reason || !checked || checked.kind === "error") return;
    setBusy(true);
    setError("");
    try {
      const started = await startFolderCoordinator({
        target,
        connectionId,
        connectionLabel: connection?.label ?? connectionId,
        label: label.trim() || `${target.folder} coordinator`,
        dir: checked,
        profile,
      });
      onClose();
      void store.focusWorkspaceSource(
        {
          connectionId,
          runtimeGeneration: connection?.generation ?? 0,
          workspaceId: started.workspaceId,
          paneId: started.paneId,
        },
        { fromKnownList: true },
      );
    } catch (failure) {
      setBusy(false);
      setError(
        failure instanceof Error
          ? failure.message
          : "The coordinator could not start.",
      );
    }
  };
  const profileOptions = [
    ...(profiles ?? []).map((each) => ({
      value: each.name,
      label: each.label,
      ...(each.default ? { detail: "default" } : {}),
    })),
    ...(profiles?.length
      ? []
      : [{ value: PLAIN_CLAUDE, label: "Claude", detail: "claude" }]),
  ];
  return (
    <div className="modal-backdrop" onMouseDown={onClose}>
      <form
        className="modal compact-modal"
        role="dialog"
        aria-modal="true"
        aria-label="Add a coordinator"
        onSubmit={submit}
        onMouseDown={(event) => event.stopPropagation()}
      >
        <div className="modal-head">
          <h2>Coordinator of {target.folder}</h2>
          <CloseButton onClick={onClose} />
        </div>
        <p className="folder-coordinator-intro">
          An agent in a workspace of its own that coordinates the{" "}
          {target.members.length} workspace
          {target.members.length === 1 ? "" : "s"} of this group, as the
          coordinator of its Work project. The group's row opens it.
        </p>
        {ready.length > 1 ? (
          <div className="form-field">
            <span>Server</span>
            <ThemedSelect
              aria-label="Coordinator server"
              value={connectionId || activeConnectionId}
              options={ready.map((each) => ({
                value: each.id,
                label: each.label,
                detail: each.id,
              }))}
              disabled={busy}
              onChange={setConnectionId}
            />
          </div>
        ) : null}
        <label className="form-field">
          <span>Name</span>
          <input
            ref={labelRef}
            value={label}
            disabled={busy}
            onChange={(event) => setLabel(event.currentTarget.value)}
          />
        </label>
        <label className="form-field">
          <span>Directory</span>
          <input
            value={dir}
            disabled={busy}
            spellCheck={false}
            autoComplete="off"
            aria-invalid={checked?.kind === "error"}
            aria-describedby={hintId}
            onChange={(event) => {
              dirEdited.current = true;
              setDir(event.currentTarget.value);
              setError("");
            }}
          />
        </label>
        <div id={hintId} className="workspace-path-hint" aria-live="polite">
          {checking ? (
            <p role="status">Checking directory...</p>
          ) : checked?.kind === "error" ? (
            <p className="modal-error" role="alert">
              {checked.message}
            </p>
          ) : checked?.kind === "create" ? (
            <p>
              Will be made: <code>{`${checked.parent}/${checked.name}`}</code>
            </p>
          ) : checked?.kind === "ok" ? (
            <p>
              Directory: <code>{checked.path}</code>
            </p>
          ) : null}
        </div>
        <div className="form-field">
          <span>Agent</span>
          <ThemedSelect
            aria-label="Coordinator agent"
            value={profile}
            options={profileOptions}
            disabled={busy || profiles === null}
            placeholder="Loading agents..."
            onChange={setProfile}
          />
        </div>
        {error ? (
          <p className="modal-error" role="alert">
            {error}
          </p>
        ) : null}
        {reason ? <p role="status">{reason}</p> : null}
        <div className="modal-actions">
          <button type="button" className="ghost" onClick={onClose}>
            Cancel
          </button>
          <button
            type="submit"
            disabled={busy || !!reason || checking || checked?.kind === "error"}
          >
            {busy ? "Starting..." : "Start coordinator"}
          </button>
        </div>
      </form>
    </div>
  );
}

export type CoordinatorRemovalTarget = {
  nodeId: string;
  folder: string;
  /** The group goes too: it is being deleted. */
  deleting: boolean;
  /** The coordinator's workspace, when it is there. */
  live: {
    connectionId: string;
    workspaceId: string;
    /** Its agents' sessions, `connection/pane`. */
    addresses: string[];
  } | null;
};

/**
 * Takes a group's coordinator away (or deletes the group), asking whether
 * its workspace is closed with it or kept as a workspace of its own.
 */
export async function removeFolderCoordinator(
  target: CoordinatorRemovalTarget,
  closeWorkspace: boolean,
): Promise<void> {
  await applyWorkspaceTreeOps([
    target.deleting
      ? { op: "delete_group", node: target.nodeId }
      : { op: "set_coordinator", node: target.nodeId, coordinator: null },
  ]);
  if (!closeWorkspace || !target.live) return;
  const { connectionId, workspaceId, addresses } = target.live;
  // Its project gets no coordinator rather than a closed session.
  const board: WorkBoard | null = await loadWorkBoard().catch(() => null);
  for (const project of board?.projects ?? [])
    if (project.coordinator && addresses.includes(project.coordinator.session))
      await workCall("project.set", {
        id: project.id,
        name: project.name,
        coordinator: null,
      });
  await bridge.callConnection(connectionId, "workspace.close", {
    workspace_id: workspaceId,
  });
}

export function CoordinatorRemovalDialog({
  target,
  onClose,
}: {
  target: CoordinatorRemovalTarget | null;
  onClose: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const onCloseEvent = useEffectEvent(onClose);
  useEffect(() => {
    setBusy(false);
    setError("");
    if (!target) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onCloseEvent();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [target]);
  if (!target) return null;
  const run = (close: boolean) => {
    setBusy(true);
    setError("");
    void removeFolderCoordinator(target, close).then(onClose, (failure) => {
      setBusy(false);
      setError(
        failure instanceof Error ? failure.message : "That did not work.",
      );
    });
  };
  const title = target.deleting
    ? `Delete group ${target.folder}`
    : `Remove the coordinator of ${target.folder}`;
  return (
    <div className="modal-backdrop" onMouseDown={onClose}>
      <div
        className="modal compact-modal"
        role="dialog"
        aria-modal="true"
        aria-label={title}
        onMouseDown={(event) => event.stopPropagation()}
      >
        <div className="modal-head">
          <h2>{title}</h2>
          <CloseButton onClick={onClose} />
        </div>
        <p>
          {target.deleting
            ? "The group has a coordinator. "
            : "The group's row will no longer show it. "}
          {target.live
            ? "Close its workspace (its agent stops), or keep it as a workspace of its own?"
            : "Its workspace is not open."}
        </p>
        {error ? (
          <p className="modal-error" role="alert">
            {error}
          </p>
        ) : null}
        <div className="modal-actions">
          <button
            type="button"
            className="ghost"
            onClick={onClose}
            disabled={busy}
          >
            Cancel
          </button>
          {target.live ? (
            <button
              type="button"
              className="ghost"
              disabled={busy}
              onClick={() => run(false)}
            >
              Keep its workspace
            </button>
          ) : null}
          <button
            type="button"
            className="danger"
            disabled={busy}
            onClick={() => run(!!target.live)}
          >
            {target.live
              ? "Close its workspace"
              : target.deleting
                ? "Delete group"
                : "Remove"}
          </button>
        </div>
      </div>
    </div>
  );
}

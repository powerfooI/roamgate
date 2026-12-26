import { useState } from "react";
import {
  Check,
  ChevronRight,
  FolderOpen,
  GitBranchPlus,
  MessageSquarePlus,
} from "lucide-react";
import { roamgateLocalStorage } from "../browserStorage";
import { AgentIcon } from "./AgentIcon";
import {
  call,
  FolderPicker,
  reason,
  type Agent,
  type Chat,
} from "./LocalChats";

export type Checkout = {
  workspace: string;
  cwd: string;
  branch: string | null;
  agent: string;
};
export type Creation =
  { kind: "workspace" } | { kind: "worktree" | "tab"; tree: Checkout };
export type Created = Chat & { checkout: Checkout };

export function basename(path: string) {
  return path.split(/[\\/]/).pop() || path;
}
export function treeName(tree: Checkout) {
  return tree.cwd === tree.workspace
    ? "Main checkout"
    : tree.branch || basename(tree.cwd);
}

export function NativeWorkspaceForm({
  agents,
  creation,
  open,
  cancel,
}: {
  agents: Agent[];
  creation: Creation;
  open: (result: Created) => void;
  cancel?: () => void;
}) {
  const { kind } = creation;
  const tree = creation.kind === "workspace" ? undefined : creation.tree;
  const [link, setLink] = useState(false);
  const [cwd, setCwd] = useState("");
  const [branch, setBranch] = useState("");
  const [agent, setAgent] = useState(() => {
    const preferred =
      tree?.agent ?? roamgateLocalStorage.getItem("project.agent");
    return agents.find((a) => a.id === preferred)?.id ?? agents[0]?.id;
  });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [browsing, setBrowsing] = useState(false);
  const worktree = kind === "worktree";
  const folder = kind === "workspace" || (worktree && link);
  const Icon =
    kind === "workspace"
      ? FolderOpen
      : worktree
        ? GitBranchPlus
        : MessageSquarePlus;
  const valid =
    !!agent && (folder ? !!cwd.trim() : worktree ? !!branch.trim() : true);
  const action =
    kind === "workspace"
      ? "Create workspace"
      : worktree
        ? link
          ? "Link worktree"
          : "Create worktree"
        : "Create tab";
  async function create() {
    if (!valid || busy) return;
    setBusy(true);
    setError("");
    try {
      const result =
        creation.kind === "workspace"
          ? await call<Created>("create", { agent, cwd: cwd.trim() })
          : creation.kind === "tab"
            ? await call<Created>("create_tab", {
                agent,
                cwd: creation.tree.cwd,
              })
            : await call<Created>("create_worktree", {
                agent,
                workspace: creation.tree.workspace,
                ...(link ? { cwd: cwd.trim() } : { branch: branch.trim() }),
              });
      if (kind === "workspace") {
        try {
          roamgateLocalStorage.setItem("project.agent", agent);
        } catch {
          /* Optional preference. */
        }
      }
      open(result);
    } catch (err) {
      setError(reason(err));
      setBusy(false);
    }
  }

  return (
    <div className="project-start">
      <section className="local-projects">
        {browsing ? (
          <FolderPicker
            initial={cwd.trim() || tree?.workspace || ""}
            pick={(path) => {
              setCwd(path);
              setBrowsing(false);
            }}
            close={() => setBrowsing(false)}
          />
        ) : (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void create();
            }}
          >
            <div className="project-mark">
              <Icon size={26} />
            </div>
            <h1>
              {kind === "workspace"
                ? "New workspace"
                : worktree
                  ? "New worktree"
                  : "New tab"}
            </h1>
            <p>
              {kind === "workspace"
                ? "Choose a folder and an agent for the first chat tab."
                : worktree
                  ? "Open a separate Git checkout under " +
                    basename(tree!.workspace) +
                    "."
                  : "Start another conversation in " + tree!.cwd + "."}
            </p>
            {worktree && (
              <div className="worktree-mode">
                <button
                  type="button"
                  aria-pressed={!link}
                  onClick={() => {
                    setLink(false);
                    setError("");
                  }}
                >
                  New branch
                </button>
                <button
                  type="button"
                  aria-pressed={link}
                  onClick={() => {
                    setLink(true);
                    setError("");
                  }}
                >
                  Link existing
                </button>
              </div>
            )}
            {folder ? (
              <>
                <div className="local-chat-row local-cwd">
                  <label htmlFor="project-folder">
                    {worktree ? "Worktree folder" : "Workspace folder"}
                  </label>
                  <button
                    type="button"
                    className="ghost"
                    title="Browse folders"
                    onClick={() => {
                      setError("");
                      setBrowsing(true);
                    }}
                  >
                    <FolderOpen size={16} />
                    Browse
                  </button>
                </div>
                <input
                  id="project-folder"
                  autoComplete="off"
                  autoCapitalize="off"
                  spellCheck={false}
                  placeholder="Absolute path on the server"
                  value={cwd}
                  onChange={(e) => setCwd(e.target.value)}
                  required
                />
              </>
            ) : worktree ? (
              <>
                <div className="local-chat-row local-cwd">
                  <label htmlFor="worktree-branch">Branch name</label>
                </div>
                <input
                  id="worktree-branch"
                  autoComplete="off"
                  autoCapitalize="off"
                  spellCheck={false}
                  placeholder="feature/search"
                  value={branch}
                  onChange={(e) => setBranch(e.target.value)}
                  required
                />
                <p className="worktree-base">
                  Creates a sibling folder from the latest commit in{" "}
                  {tree!.workspace}. Uncommitted edits stay in the original
                  folder.
                </p>
              </>
            ) : null}
            <fieldset className="project-agents">
              <legend>{kind === "tab" ? "Agent" : "Default agent"}</legend>
              {agents.map((a) => (
                <label key={a.id} className={agent === a.id ? "selected" : ""}>
                  <input
                    type="radio"
                    name="agent"
                    value={a.id}
                    checked={agent === a.id}
                    onChange={() => setAgent(a.id)}
                  />
                  <AgentIcon agent={a.id} />
                  <span>{a.id === "claude" ? "Claude Code" : a.label}</span>
                  {agent === a.id && <Check size={16} />}
                </label>
              ))}
            </fieldset>
            <p className="project-note">
              Use a trusted folder. The selected CLI runs under your server
              account when you send the first message.
            </p>
            {error && <p role="alert">{error}</p>}
            <div className="native-actions">
              {cancel && (
                <button
                  type="button"
                  className="secondary-btn"
                  disabled={busy}
                  onClick={cancel}
                >
                  Cancel
                </button>
              )}
              <button
                type="submit"
                disabled={busy || !valid}
                className="primary-btn"
              >
                {busy ? "Opening..." : action}
                <ChevronRight size={16} />
              </button>
            </div>
          </form>
        )}
      </section>
    </div>
  );
}

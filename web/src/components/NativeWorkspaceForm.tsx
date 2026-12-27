import { useRef, useState } from "react";
import {
  Check,
  ChevronRight,
  FolderOpen,
  FolderPlus,
  GitBranchPlus,
  MessageSquarePlus,
  Shuffle,
} from "lucide-react";
import { roamgateLocalStorage } from "../browserStorage";
import { normalizedCheckoutPath } from "../checkoutPaths";
import { luckyWorktreeBranchName } from "../luckyName";
import { AgentIcon } from "./AgentIcon";
import { useSuggestedName } from "./useSuggestedName";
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

export function WorkspaceFolderChoice({
  roots,
  choose,
  cancel,
}: {
  roots: Checkout[];
  choose: (root?: Checkout) => void;
  cancel?: () => void;
}) {
  return (
    <div className="project-start">
      <section className="local-projects">
        <h1>
          <span className="project-mark">
            <FolderOpen size={23} />
          </span>
          New workspace
        </h1>
        <p>Choose a workspace folder to start a new branch, or add a folder.</p>
        <div
          className="workspace-folders"
          role="group"
          aria-label="Workspace folders"
        >
          {roots.map((root) => {
            const name = basename(root.cwd);
            return (
              <button
                type="button"
                key={root.cwd}
                title={root.cwd}
                onClick={() => choose(root)}
              >
                <FolderOpen size={19} />
                <span>
                  <strong>{name}</strong>
                  <small>
                    {root.cwd.slice(0, -name.length)}
                    <wbr />
                    {name}
                  </small>
                </span>
                <ChevronRight size={16} />
              </button>
            );
          })}
        </div>
        <div className="native-actions">
          {cancel && (
            <button type="button" className="secondary-btn" onClick={cancel}>
              Cancel
            </button>
          )}
          <button
            type="button"
            className="primary-btn"
            onClick={() => choose()}
          >
            <FolderPlus size={17} />
            Add folder
          </button>
        </div>
      </section>
    </div>
  );
}

export function NativeWorkspaceForm({
  agents,
  creation,
  worktrees,
  open,
  cancel,
  back,
  newBranch,
}: {
  agents: Agent[];
  creation: Creation;
  worktrees: Checkout[];
  open: (result: Created) => void;
  cancel?: () => void;
  back?: () => void;
  newBranch?: (root: Checkout) => void;
}) {
  const { kind } = creation;
  const tree = creation.kind === "workspace" ? undefined : creation.tree;
  const workspace = tree?.workspace ?? "";
  const projectName = basename(workspace);
  const worktree = kind === "worktree";
  const [link, setLink] = useState(false);
  const [cwd, setCwd] = useState("");
  const branchInput = useRef<HTMLInputElement>(null);
  const [branch, setBranch, pending, suggestBranch] = useSuggestedName(
    worktree,
    luckyWorktreeBranchName,
    branchInput,
  );
  const [edited, setEdited] = useState(false);
  const [agent, setAgent] = useState(() => {
    const preferred =
      tree?.agent ?? roamgateLocalStorage.getItem("project.agent");
    return agents.find((a) => a.id === preferred)?.id ?? agents[0]?.id;
  });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [browsing, setBrowsing] = useState(false);
  const folder = kind === "workspace" || (worktree && link);
  function registeredRoot(path: string) {
    if (kind !== "workspace" || !newBranch || !path.trim()) return;
    const target = normalizedCheckoutPath(path);
    return worktrees.find(
      (t) => t.workspace === t.cwd && normalizedCheckoutPath(t.cwd) === target,
    );
  }
  const existing = registeredRoot(cwd);
  const name = branch.trim();
  const destination =
    worktree && !link && name ? workspace + "-" + name.replace(/\//g, "-") : "";
  const conflict =
    destination && worktrees.some((t) => t.cwd === destination)
      ? "This folder is already in use. Choose another branch name."
      : destination && /a branch named .+ already exists/i.test(error)
        ? "This branch already exists. Edit the name or use Shuffle."
        : "";
  const Icon =
    kind === "workspace"
      ? FolderOpen
      : worktree
        ? GitBranchPlus
        : MessageSquarePlus;
  const valid =
    !!agent &&
    (folder ? !!cwd.trim() : !worktree || (!!destination && !conflict));
  const action = existing
    ? "New branch"
    : kind === "workspace"
      ? "Create workspace"
      : worktree
        ? link
          ? "Link worktree"
          : "Create worktree"
        : "Create tab";
  function shuffle() {
    setError("");
    setEdited(false);
    suggestBranch();
  }
  async function create() {
    if (!valid || busy) return;
    if (existing && newBranch) {
      newBranch(existing);
      return;
    }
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
                ...(link ? { cwd: cwd.trim() } : { branch: name }),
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
            initial={cwd.trim() || workspace.slice(0, -projectName.length)}
            pick={(path) => {
              const root = registeredRoot(path);
              if (root && newBranch) {
                newBranch(root);
                return;
              }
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
            <h1>
              <span className="project-mark">
                <Icon size={23} />
              </span>
              {kind === "workspace"
                ? back
                  ? "Add folder"
                  : "New workspace"
                : worktree
                  ? "New worktree"
                  : "New tab"}
            </h1>
            <p>
              {kind === "workspace" ? (
                "Choose a folder and an agent for the first chat tab."
              ) : worktree ? (
                link ? (
                  <>
                    Choose another Git checkout of{" "}
                    <strong>{projectName}</strong>.
                  </>
                ) : (
                  <>
                    Start from the latest commit in{" "}
                    <strong>{projectName}</strong>. Uncommitted changes stay
                    there.
                  </>
                )
              ) : (
                "Start another conversation in " + tree!.cwd + "."
              )}
            </p>
            {worktree && (
              <div className="worktree-mode">
                <button
                  type="button"
                  aria-pressed={!link}
                  disabled={busy}
                  onClick={() => {
                    setLink(false);
                    setError("");
                    if (!edited || !name) shuffle();
                  }}
                >
                  New branch
                </button>
                <button
                  type="button"
                  aria-pressed={link}
                  disabled={busy}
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
                    disabled={busy}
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
                  disabled={busy}
                  onChange={(e) => {
                    setError("");
                    setCwd(e.target.value);
                  }}
                  required
                />
              </>
            ) : worktree ? (
              <>
                <div className="local-chat-row local-cwd">
                  <label htmlFor="worktree-branch">Branch name</label>
                  <button
                    type="button"
                    className="ghost"
                    title="Suggest another branch name"
                    disabled={busy || pending}
                    onClick={shuffle}
                  >
                    <Shuffle size={15} />
                    Shuffle
                  </button>
                </div>
                <input
                  ref={branchInput}
                  id="worktree-branch"
                  autoComplete="off"
                  autoCapitalize="off"
                  autoCorrect="off"
                  spellCheck={false}
                  placeholder={
                    pending ? "Suggesting a name..." : "feature/search"
                  }
                  value={branch}
                  aria-describedby="worktree-destination"
                  aria-invalid={!!conflict}
                  disabled={busy}
                  onFocus={(e) => {
                    if (!edited) e.currentTarget.select();
                  }}
                  onChange={(e) => {
                    setEdited(true);
                    setError("");
                    setBranch(e.target.value);
                  }}
                  required
                />
                <p
                  id="worktree-destination"
                  className="worktree-base"
                  title={destination}
                >
                  {conflict ? (
                    <span role="alert">{conflict}</span>
                  ) : destination ? (
                    <>
                      Creates <strong>{basename(destination)}</strong> beside{" "}
                      {projectName}.
                    </>
                  ) : (
                    "Enter a branch name or use Shuffle."
                  )}
                </p>
              </>
            ) : null}
            {existing ? (
              <p className="worktree-base">
                This folder is already a workspace. Continue to set up a new
                worktree.
              </p>
            ) : (
              <>
                <fieldset className="project-agents" disabled={busy}>
                  <legend>{kind === "tab" ? "Agent" : "Default agent"}</legend>
                  {agents.map((a) => (
                    <label
                      key={a.id}
                      className={agent === a.id ? "selected" : ""}
                    >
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
                  Use a trusted folder. The agent runs under your server
                  account.
                </p>
              </>
            )}
            {error && !conflict && <p role="alert">{error}</p>}
            <div className="native-actions">
              {(back || cancel) && (
                <button
                  type="button"
                  className="secondary-btn"
                  disabled={busy}
                  onClick={back ?? cancel}
                >
                  {back ? "Back" : "Cancel"}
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

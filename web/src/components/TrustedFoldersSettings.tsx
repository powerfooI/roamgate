import { useCallback, useEffect, useRef, useState } from "react";
import { FolderCheck, Info, X } from "lucide-react";
import {
  useConnectionClient,
  useConnectionReady,
} from "../useConnectionClient";
import { Popover, PopoverContent, PopoverTrigger } from "./ui/popover";

const SHARE_TRUST_DESCRIPTION =
  "Each agent (Claude, Codex, AGY, Pi) asks once whether to trust a " +
  "folder. Roamgate keeps the folders you trusted in any of them, per " +
  "machine, and before it starts or switches an agent in one of them, or " +
  "below one, it marks the folder trusted in that agent's own settings, " +
  "so it does not ask again. Remove takes a folder off the list and " +
  "untrusts it in every agent on that machine.";

export type TrustedFolder = {
  path: string;
  from: string;
  added_at: number;
};

const SOURCES: Record<string, string> = {
  claude: "Claude",
  codex: "Codex",
  agy: "AGY",
  pi: "Pi",
  roamgate: "Roamgate",
};

/** Where a folder was first trusted, as the list says it. */
export function trustedFromLabel(from: string): string {
  return `Trusted in ${SOURCES[from] ?? from}`;
}

function isFolder(value: unknown): value is TrustedFolder {
  const folder = value as TrustedFolder | null;
  return (
    !!folder &&
    typeof folder.path === "string" &&
    typeof folder.from === "string" &&
    typeof folder.added_at === "number"
  );
}

/** The folders of a `settings.trusted_folders.*` reply, sorted by path. */
export function foldersOf(result: unknown): TrustedFolder[] {
  const folders = (result as { folders?: unknown } | null)?.folders;
  if (!Array.isArray(folders)) throw new Error("Invalid trusted folders");
  return folders.filter(isFolder).sort((a, b) => a.path.localeCompare(b.path));
}

/** Preferences > Permissions & trust: folders trusted in one agent, shared. */
export function TrustedFoldersSettings() {
  const client = useConnectionClient();
  const ready = useConnectionReady(client);
  const [share, setShare] = useState<boolean | null>(null);
  const [folders, setFolders] = useState<TrustedFolder[] | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const sequence = useRef(0);
  const mounted = useRef(false);
  const pending = useRef(false);

  const current = useCallback(
    (request: number) =>
      mounted.current && client.isCurrent() && request === sequence.current,
    [client],
  );

  const take = useCallback((result: unknown) => {
    setFolders(foldersOf(result));
    const said = (result as { error?: unknown } | null)?.error;
    setError(typeof said === "string" ? said : null);
  }, []);

  const load = useCallback(async () => {
    const request = ++sequence.current;
    try {
      const settings = await client.call("settings.conversation.get");
      if (!current(request)) return;
      setShare(
        typeof settings?.share_trust === "boolean"
          ? settings.share_trust
          : null,
      );
      const result = await client.call("settings.trusted_folders.get", {});
      if (!current(request)) return;
      take(result);
    } catch (e) {
      if (!current(request)) return;
      setError((e as Error).message);
    }
  }, [client, current, take]);

  useEffect(() => {
    mounted.current = true;
    pending.current = false;
    setSaving(false);
    setShare(null);
    setFolders(null);
    setError(null);
    if (ready) void load();
    return () => {
      mounted.current = false;
      sequence.current += 1;
    };
  }, [client, load, ready]);

  const run = async (work: (request: number) => Promise<void>) => {
    if (pending.current || !client.isCurrent()) return;
    pending.current = true;
    setSaving(true);
    setError(null);
    const request = ++sequence.current;
    try {
      await work(request);
    } catch (e) {
      if (current(request)) setError((e as Error).message);
    } finally {
      if (mounted.current && request === sequence.current) {
        pending.current = false;
        setSaving(false);
      }
    }
  };

  const saveShare = (value: boolean) =>
    run(async (request) => {
      const result = await client.call("settings.conversation.update", {
        share_trust: value,
      });
      if (!current(request)) return;
      if (typeof result?.share_trust !== "boolean")
        throw new Error("Invalid trusted folders setting");
      setShare(result.share_trust);
      if (result.share_trust) {
        const listed = await client.call("settings.trusted_folders.get", {});
        if (current(request)) take(listed);
      }
    });

  const remove = (path: string) =>
    run(async (request) => {
      const result = await client.call("settings.trusted_folders.remove", {
        path,
      });
      if (current(request)) take(result);
    });

  const disabled = saving || !client.isCurrent();
  return (
    <>
      <div className="config-preference-row">
        <span className="config-item-icon">
          <FolderCheck size={15} />
        </span>
        <div className="config-item-copy">
          <div className="configuration-setting-label">
            <strong id="share-trust-label">
              Share trusted folders between agents
            </strong>
            <Popover>
              <PopoverTrigger asChild>
                <button
                  type="button"
                  className="configuration-help"
                  aria-label="About sharing trusted folders"
                  title={SHARE_TRUST_DESCRIPTION}
                >
                  <Info size={14} aria-hidden="true" />
                </button>
              </PopoverTrigger>
              <PopoverContent
                className="configuration-help-content"
                aria-label="About sharing trusted folders"
                collisionPadding={12}
              >
                {SHARE_TRUST_DESCRIPTION}
              </PopoverContent>
            </Popover>
          </div>
          <span role="status" id="share-trust-description">
            {share === null
              ? error
                ? "Unavailable"
                : "Loading..."
              : share
                ? "A folder trusted in one agent is trusted in the others"
                : "Each agent asks for itself"}
          </span>
        </div>
        <button
          type="button"
          role="switch"
          aria-labelledby="share-trust-label"
          aria-describedby="share-trust-description"
          aria-checked={share === true}
          disabled={share === null || disabled}
          className={"settings-switch" + (share ? " is-on" : "")}
          onClick={() => {
            if (share !== null) void saveShare(!share);
          }}
        >
          <span />
        </button>
      </div>
      {folders && folders.length > 0 ? (
        <ul className="trusted-folders" aria-label="Trusted folders">
          {folders.map((folder) => (
            <li key={folder.path} className="trusted-folder">
              <span className="trusted-folder-path" title={folder.path}>
                {folder.path}
              </span>
              <span className="trusted-folder-from">
                {trustedFromLabel(folder.from)}
              </span>
              <button
                type="button"
                className="trusted-folder-remove"
                aria-label={`Remove ${folder.path}`}
                title="Remove: untrust it in every agent on this machine"
                disabled={disabled}
                onClick={() => void remove(folder.path)}
              >
                <X size={14} aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      ) : folders ? (
        <div className="trusted-folders-empty">
          No trusted folder on this machine yet.
        </div>
      ) : null}
      {error ? (
        <div className="configuration-error" role="alert">
          <span>{error}</span>
        </div>
      ) : null}
    </>
  );
}

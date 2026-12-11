import { useCallback, useEffect, useRef, useState } from "react";
import { Info, Puzzle } from "lucide-react";
import {
  useConnectionClient,
  useConnectionReady,
} from "../useConnectionClient";
import { Popover, PopoverContent, PopoverTrigger } from "./ui/popover";
import "./ClaudeModSettings.css";

/** What every installable integration's state says. */
export type HostIntegrationState = {
  available: boolean;
  reason?: string;
  installed: boolean;
  current: boolean;
  permission: boolean;
};

/**
 * Configuration > Integrations: one integration Roamgate installs on the
 * connection's host through `<prefix>.status|install|uninstall` (the AGY
 * plugin, the maki integration).
 */
export function HostIntegrationRow<State extends HostIntegrationState>({
  id,
  title,
  about,
  description,
  prefix,
  parse,
  describe,
}: {
  id: string;
  title: string;
  about: string;
  description: string;
  prefix: string;
  parse: (value: unknown) => State;
  describe: (state: State) => string;
}) {
  const client = useConnectionClient();
  const ready = useConnectionReady(client);
  const [state, setState] = useState<State | null>(null);
  const [busy, setBusy] = useState<"install" | "uninstall" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const sequence = useRef(0);
  const mounted = useRef(false);

  const call = useCallback(
    async (action: "status" | "install" | "uninstall") => {
      const request = ++sequence.current;
      const current = () =>
        mounted.current && client.isCurrent() && request === sequence.current;
      try {
        const result = parse(await client.call(`${prefix}.${action}`));
        if (!current()) return;
        setState(result);
        setError(action === "status" ? null : (result.reason ?? null));
      } catch (e) {
        if (!current()) return;
        setError((e as Error).message);
      }
    },
    [client, parse, prefix],
  );

  useEffect(() => {
    mounted.current = true;
    setState(null);
    setError(null);
    setBusy(null);
    if (ready) void call("status");
    return () => {
      mounted.current = false;
      sequence.current += 1;
    };
  }, [call, ready]);

  const act = async (action: "install" | "uninstall") => {
    if (busy || !client.isCurrent()) return;
    setBusy(action);
    try {
      await call(action);
    } finally {
      if (mounted.current) setBusy(null);
    }
  };

  const upToDate = !!state?.installed && state.current && state.permission;
  const label = !state?.installed ? "Install" : upToDate ? "Remove" : "Update";
  return (
    <>
      <div className="config-preference-row">
        <span className="config-item-icon">
          <Puzzle size={15} />
        </span>
        <div className="config-item-copy">
          <div className="configuration-setting-label">
            <strong id={`${id}-label`}>{title}</strong>
            <Popover>
              <PopoverTrigger asChild>
                <button
                  type="button"
                  className="configuration-help"
                  aria-label={about}
                  title={description}
                >
                  <Info size={14} aria-hidden="true" />
                </button>
              </PopoverTrigger>
              <PopoverContent
                className="configuration-help-content"
                aria-label={about}
                collisionPadding={12}
              >
                {description}
              </PopoverContent>
            </Popover>
          </div>
          <span role="status">
            {busy === "install"
              ? "Installing..."
              : busy === "uninstall"
                ? "Removing..."
                : state
                  ? describe(state)
                  : error
                    ? "Unavailable"
                    : "Loading..."}
          </span>
        </div>
        {state && (state.available || state.installed) ? (
          <button
            type="button"
            className="claude-mod-action"
            aria-labelledby={`${id}-label ${id}-action`}
            id={`${id}-action`}
            disabled={!!busy || !client.isCurrent()}
            onClick={() => void act(upToDate ? "uninstall" : "install")}
          >
            {label}
          </button>
        ) : null}
      </div>
      {error ? (
        <div className="configuration-error" role="alert">
          <span>{error}</span>
        </div>
      ) : null}
    </>
  );
}

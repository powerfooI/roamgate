import { useCallback, useEffect, useRef, useState } from "react";
import { bridge } from "../api";
import {
  type NodeSetupStep,
  type NodeSetupSummary,
  type NodeStatus,
  nodeLinkLabel,
  runNodeSetup,
} from "../nodeSetup";

const STEP_MARK: Record<NodeSetupStep["state"], string> = {
  run: "..",
  ok: "ok",
  changed: "->",
  skip: "--",
  warn: "!!",
  fail: "XX",
};

/** An SSH profile's node link and node page, in the connection form. */
export function NodePagePanel({
  connectionId,
  disabled,
}: {
  connectionId: string;
  disabled: boolean;
}) {
  const [status, setStatus] = useState<NodeStatus | null>(null);
  const [statusError, setStatusError] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  const [publicOrigin, setPublicOrigin] = useState("");
  const [tailscale, setTailscale] = useState(false);
  const [homeOrigin, setHomeOrigin] = useState(() => window.location.origin);
  const [running, setRunning] = useState(false);
  const [steps, setSteps] = useState<NodeSetupStep[]>([]);
  const [summary, setSummary] = useState<NodeSetupSummary | null>(null);
  const [runError, setRunError] = useState<string | null>(null);
  const mounted = useRef(true);

  const refresh = useCallback(async () => {
    try {
      const next = (await bridge.call("connections.node_status", {
        id: connectionId,
      })) as NodeStatus;
      if (!mounted.current) return;
      setStatus(next);
      setStatusError(null);
      if (next.page?.home) setHomeOrigin(next.page.home);
    } catch (error) {
      if (!mounted.current) return;
      setStatusError(error instanceof Error ? error.message : String(error));
    }
  }, [connectionId]);

  useEffect(() => {
    mounted.current = true;
    void refresh();
    return () => {
      mounted.current = false;
    };
  }, [refresh]);

  const run = async (mode: "setup" | "check" | "remove") => {
    setRunning(true);
    setSteps([]);
    setSummary(null);
    setRunError(null);
    try {
      const done = await runNodeSetup(
        {
          target: connectionId,
          ...(publicOrigin.trim()
            ? { public_origin: publicOrigin.trim() }
            : {}),
          ...(tailscale && !publicOrigin.trim() ? { tailscale: true } : {}),
          ...(homeOrigin.trim() ? { home_origin: homeOrigin.trim() } : {}),
          ...(mode === "check" ? { check: true } : {}),
          ...(mode === "remove" ? { remove: true } : {}),
        },
        (line) => {
          if (!mounted.current) return;
          if (line.kind === "step") {
            setSteps((current) => [...current, line.step]);
          }
        },
      );
      if (mounted.current) setSummary(done);
    } catch (error) {
      if (mounted.current) {
        setRunError(error instanceof Error ? error.message : String(error));
      }
    } finally {
      if (mounted.current) {
        setRunning(false);
        void refresh();
      }
    }
  };

  return (
    <section className="node-page-panel" aria-label="Node page">
      <div className="node-page-status">
        <div>
          <span className="node-page-status-label">Node link</span>
          <span
            className={`node-page-link node-page-link-${status?.link?.state ?? (status?.node ? "on" : "off")}`}
          >
            {status ? nodeLinkLabel(status) : statusError ? "Unknown" : "..."}
          </span>
        </div>
        <div>
          <span className="node-page-status-label">Node page</span>
          {status?.page ? (
            <span>
              <a href={status.page.origin} target="_blank" rel="noreferrer">
                {status.page.origin}
              </a>{" "}
              {status.page_up === true
                ? "(answers)"
                : status.page_up === false
                  ? "(does not answer)"
                  : ""}
            </span>
          ) : (
            <span>None set up</span>
          )}
        </div>
        {statusError ? (
          <div className="modal-error" role="alert">
            {statusError}
          </div>
        ) : null}
      </div>
      {open ? (
        <div className="node-page-setup">
          <p>
            Installs this home&apos;s Roamgate on the host, runs its node page
            as a user service there, gives it an HTTPS address, turns the node
            link on and checks it end to end. Running it again changes only what
            differs.
          </p>
          <label className="form-field">
            <span>Page address (optional)</span>
            <input
              value={publicOrigin}
              onChange={(event) => setPublicOrigin(event.target.value)}
              placeholder={
                status?.page?.origin ?? "https://host.your-tailnet.ts.net"
              }
              autoCapitalize="none"
              spellCheck={false}
            />
          </label>
          <label className="connection-profile-checkbox">
            <input
              type="checkbox"
              checked={tailscale}
              disabled={!!publicOrigin.trim()}
              onChange={(event) => setTailscale(event.target.checked)}
            />
            Serve it with tailscale serve on the host (its tailnet name)
          </label>
          <label className="form-field">
            <span>This home&apos;s address</span>
            <input
              value={homeOrigin}
              onChange={(event) => setHomeOrigin(event.target.value)}
              autoCapitalize="none"
              spellCheck={false}
            />
          </label>
          {steps.length > 0 ? (
            <ol className="node-page-steps" aria-live="polite">
              {steps.map((step, index) => (
                <li
                  // Steps only grow while a run lasts.
                  // biome-ignore lint/suspicious/noArrayIndexKey: append-only
                  key={index}
                  className={`node-page-step node-page-step-${step.state}`}
                >
                  <span aria-hidden="true">{STEP_MARK[step.state]}</span>{" "}
                  <strong>{step.step}</strong> {step.detail}
                </li>
              ))}
            </ol>
          ) : null}
          {summary ? (
            <div
              role={summary.ok ? "status" : "alert"}
              className={summary.ok ? "modal-message" : "modal-error"}
            >
              {summary.message}
            </div>
          ) : null}
          {runError ? (
            <div role="alert" className="modal-error">
              {runError}
            </div>
          ) : null}
          <div className="modal-actions">
            <button
              type="button"
              disabled={disabled || running}
              onClick={() => void run("check")}
            >
              Check only
            </button>
            {status?.page ? (
              <button
                type="button"
                disabled={disabled || running}
                onClick={() => void run("remove")}
              >
                Remove
              </button>
            ) : null}
            <button
              type="button"
              disabled={disabled || running}
              onClick={() => void run("setup")}
            >
              {running ? "Running..." : "Set up"}
            </button>
          </div>
        </div>
      ) : (
        <button
          type="button"
          className="node-page-open"
          disabled={disabled}
          onClick={() => setOpen(true)}
        >
          {status?.page ? "Check or update node page" : "Set up node page"}
        </button>
      )}
    </section>
  );
}

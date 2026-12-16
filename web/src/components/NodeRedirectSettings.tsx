import { useEffect, useRef, useState } from "react";
import { Monitor } from "lucide-react";
import { bridge } from "../api";
import {
  NODE_REDIRECT_SETTING_KEY,
  nodeRedirectEnabled,
} from "../nodeRedirect";

const DESCRIPTION =
  "When this page is opened in a browser on a machine that runs a Roamgate " +
  "node (the Mac's own page), the server sends it to that node's page, the " +
  "same path kept, while that page is up. Add ?stay=home to the address, or " +
  "use the node page's Open on the desktop, to stay here once.";

export interface NodeRedirectClient {
  load(): Promise<boolean>;
  save(on: boolean): Promise<void>;
}

export const nodeRedirectClient: NodeRedirectClient = {
  async load() {
    const result = await bridge.call("bridge.ui_settings.get");
    return nodeRedirectEnabled(result?.ui);
  },
  async save(on) {
    await bridge.call("bridge.ui_settings.update", {
      key: NODE_REDIRECT_SETTING_KEY,
      value: on,
    });
  },
};

/** The server's switch of the node page redirect: on unless turned off. */
export function NodeRedirectSettings({
  client = nodeRedirectClient,
}: {
  client?: NodeRedirectClient;
}) {
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const mounted = useRef(false);

  useEffect(() => {
    mounted.current = true;
    client.load().then(
      (on) => {
        if (mounted.current) setEnabled(on);
      },
      (cause: Error) => {
        if (mounted.current) setError(cause.message);
      },
    );
    return () => {
      mounted.current = false;
    };
  }, [client]);

  const save = async (on: boolean) => {
    setSaving(true);
    setError(null);
    try {
      await client.save(on);
      if (mounted.current) setEnabled(on);
    } catch (cause) {
      if (mounted.current) setError((cause as Error).message);
    } finally {
      if (mounted.current) setSaving(false);
    }
  };

  return (
    <>
      <div className="config-preference-row">
        <span className="config-item-icon">
          <Monitor size={15} />
        </span>
        <div className="config-item-copy">
          <strong id="node-redirect-label">
            Open a node machine's own page
          </strong>
          <span id="node-redirect-description" role="status">
            {saving
              ? "Saving..."
              : enabled === null
                ? error
                  ? "Unavailable"
                  : "Loading..."
                : enabled
                  ? "A browser on a node's machine goes to that node's page"
                  : "Disabled: every browser stays here"}
          </span>
        </div>
        <button
          type="button"
          role="switch"
          id="node-redirect-toggle"
          aria-labelledby="node-redirect-label"
          aria-describedby="node-redirect-description"
          aria-checked={enabled === true}
          title={DESCRIPTION}
          disabled={enabled === null || saving}
          className={"settings-switch" + (enabled ? " is-on" : "")}
          onClick={() => {
            if (enabled !== null) void save(!enabled);
          }}
        >
          <span />
        </button>
      </div>
      {error ? (
        <div className="configuration-error" role="alert">
          <span>{error}</span>
        </div>
      ) : null}
    </>
  );
}

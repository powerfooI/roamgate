// A connection's node page from the connection form: its status
// (`connections.node_status`) and the setup the server runs
// (`POST /api/node-setup`, its steps streamed as JSON lines), as
// `roamgate setup node` runs it (docs/DEPLOYMENT.md, Node pages).

export type NodeLinkState = "starting" | "up" | "fallback";

export type NodeStatus = {
  id: string;
  node_capable: boolean;
  node: boolean;
  link: {
    state: NodeLinkState;
    version: string | null;
    reason: string | null;
    since: number;
  } | null;
  page: {
    origin: string;
    managed?: boolean;
    platform?: string;
    port?: number;
    tailscale?: boolean;
    home?: string;
  } | null;
  page_up: boolean | null;
};

export type NodeSetupStepState =
  | "run"
  | "ok"
  | "changed"
  | "skip"
  | "warn"
  | "fail";

export type NodeSetupStep = {
  step: string;
  state: NodeSetupStepState;
  detail: string;
};

export type NodeSetupSummary = {
  ok: boolean;
  connection_id: string;
  origin: string | null;
  version: string | null;
  changed: string[];
  message: string;
};

export type NodeSetupOptions = {
  target: string;
  public_origin?: string;
  tailscale?: boolean;
  home_origin?: string;
  check?: boolean;
  remove?: boolean;
  keep_binary?: boolean;
};

export type NodeSetupLine =
  | { kind: "step"; step: NodeSetupStep }
  | { kind: "summary"; summary: NodeSetupSummary };

const STEP_STATES = new Set<NodeSetupStepState>([
  "run",
  "ok",
  "changed",
  "skip",
  "warn",
  "fail",
]);

/** One line of the setup's answer, or null for anything else. */
export function parseNodeSetupLine(text: string): NodeSetupLine | null {
  const trimmed = text.trim();
  if (!trimmed) return null;
  let value: unknown;
  try {
    value = JSON.parse(trimmed);
  } catch {
    return null;
  }
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const item = value as Record<string, unknown>;
  if (item.summary && typeof item.summary === "object") {
    const summary = item.summary as Record<string, unknown>;
    if (
      typeof summary.ok !== "boolean" ||
      typeof summary.message !== "string"
    ) {
      return null;
    }
    return {
      kind: "summary",
      summary: {
        ok: summary.ok,
        connection_id:
          typeof summary.connection_id === "string"
            ? summary.connection_id
            : "",
        origin: typeof summary.origin === "string" ? summary.origin : null,
        version: typeof summary.version === "string" ? summary.version : null,
        changed: Array.isArray(summary.changed)
          ? summary.changed.filter(
              (entry): entry is string => typeof entry === "string",
            )
          : [],
        message: summary.message,
      },
    };
  }
  if (
    typeof item.step === "string" &&
    typeof item.state === "string" &&
    STEP_STATES.has(item.state as NodeSetupStepState) &&
    typeof item.detail === "string"
  ) {
    return {
      kind: "step",
      step: {
        step: item.step,
        state: item.state as NodeSetupStepState,
        detail: item.detail,
      },
    };
  }
  return null;
}

/** Splits a stream's text into whole lines, keeping the unfinished rest. */
export function splitLines(pending: string, chunk: string): [string[], string] {
  const text = pending + chunk;
  const parts = text.split("\n");
  const rest = parts.pop() ?? "";
  return [parts, rest];
}

/** What the connection form says of a node link. */
export function nodeLinkLabel(status: NodeStatus): string {
  if (!status.node) return "Off: Herdr and host commands go over SSH";
  const link = status.link;
  if (!link) return "On: connects when the connection does";
  switch (link.state) {
    case "up":
      return `Up${link.version ? `: node ${link.version}` : ""}`;
    case "starting":
      return "Starting";
    case "fallback":
      return `Using the SSH tunnel${link.reason ? `: ${link.reason}` : ""}`;
  }
}

/** Runs the setup on the server, each line handed to `onLine`. */
export async function runNodeSetup(
  options: NodeSetupOptions,
  onLine: (line: NodeSetupLine) => void,
  fetcher: typeof fetch = fetch,
): Promise<NodeSetupSummary> {
  const response = await fetcher("/api/node-setup", {
    method: "POST",
    credentials: "same-origin",
    headers: {
      "content-type": "application/json",
      "x-roamgate-node-setup": "1",
    },
    body: JSON.stringify(options),
  });
  if (!response.ok || !response.body) {
    const body = (await response.json().catch(() => null)) as {
      error?: string;
    } | null;
    throw new Error(body?.error ?? response.statusText);
  }
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let pending = "";
  let summary: NodeSetupSummary | null = null;
  const take = (lines: string[]) => {
    for (const text of lines) {
      const line = parseNodeSetupLine(text);
      if (!line) continue;
      if (line.kind === "summary") summary = line.summary;
      onLine(line);
    }
  };
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    const [lines, rest] = splitLines(
      pending,
      decoder.decode(value, { stream: true }),
    );
    pending = rest;
    take(lines);
  }
  take([pending + decoder.decode()]);
  if (!summary) throw new Error("The setup ended without its summary.");
  return summary;
}

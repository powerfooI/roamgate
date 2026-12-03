import type { ConnectionClient } from "./api";
import { connectionHttpPath } from "./connectionHttp";
import { isPageHttpOrigin } from "./httpRoute";

/**
 * Uploads an image through the connection's HTTP endpoint and returns the
 * server-side path as text ready to insert at a shell or agent prompt. The
 * server formats it because only the host knows its path conventions. Callers
 * decide when (or whether) that text reaches a terminal; uploading here never
 * writes to a PTY by itself.
 */
export async function uploadTerminalImage(
  client: ConnectionClient,
  file: File,
): Promise<string> {
  const ext = (file.type.split("/")[1] || "png").toLowerCase();
  return uploadTerminalPayload(client, file, "/upload-image", {
    "x-image-ext": ext,
    "content-type": file.type || "image/png",
  });
}

/**
 * An image uploaded to the connection's host, as Markdown linking its path
 * there: for a comment an agent on that host reads.
 */
export async function uploadedImageMarkdown(
  client: ConnectionClient,
  file: File,
): Promise<string> {
  const text = (await uploadTerminalImage(client, file)).trim();
  // The path as a prompt takes it, quoted when it has to be.
  const path = text
    .replace(/^'(.*)'$/s, "$1")
    .split("'\\''")
    .join("'");
  return `![screenshot](<${path}>)`;
}

export function uploadTerminalFile(
  client: ConnectionClient,
  file: File,
): Promise<string> {
  return uploadTerminalPayload(client, file, "/terminal-upload");
}

async function uploadTerminalPayload(
  client: ConnectionClient,
  file: File,
  endpoint: "/upload-image" | "/terminal-upload",
  headers?: Record<string, string>,
): Promise<string> {
  if (!client.isCurrent()) throw new Error("connection changed during upload");
  const uploadUrl = new URL(
    connectionHttpPath(
      client.connectionId,
      endpoint,
      client.serverRuntimeGeneration,
    ),
    window.location.origin,
  );
  if (endpoint === "/terminal-upload") {
    uploadUrl.searchParams.set("filename", file.name);
  }
  if (!isPageHttpOrigin(uploadUrl.origin)) {
    throw new Error("invalid upload origin");
  }
  const res = await fetchRetried(client, uploadUrl, {
    method: "POST",
    headers,
    body: file,
  });
  if (!res.ok) {
    const body = (await res.text()).trim();
    if (!client.isCurrent()) {
      throw new Error("connection changed during upload");
    }
    let detail = body;
    if (body) {
      try {
        const payload: unknown = JSON.parse(body);
        if (payload && typeof payload === "object" && !Array.isArray(payload)) {
          const error = (payload as { error?: unknown }).error;
          if (typeof error === "string" && error) detail = error;
        }
      } catch {
        // Auth proxies and generic HTTP servers commonly return plain text or
        // HTML errors. The response is already a failure, so preserve its body.
      }
    }
    throw new Error(
      detail ||
        res.statusText ||
        (GATEWAY_STATUSES.has(res.status)
          ? `the server did not answer (${res.status})`
          : `Upload failed (${res.status})`),
    );
  }

  const data: unknown = await res.json();
  // Return successful paths even if navigation retired the client while the
  // response was in flight. The caller must guard delivery and retain failures.
  if (data === null || typeof data !== "object" || Array.isArray(data)) {
    throw new Error("upload response was not an object");
  }
  const payload = data as { path?: unknown; text?: unknown };
  if (typeof payload.text === "string" && payload.text.length > 0) {
    return payload.text;
  }
  if (typeof payload.path !== "string" || payload.path.length === 0) {
    throw new Error("upload response did not include a path");
  }
  return payload.path;
}

/** What a proxy in front answers while the server restarts or drops it. */
const GATEWAY_STATUSES = new Set([502, 503, 504]);

/**
 * The waits before each further try of an upload the network or a proxy in
 * front lost (a phone on a mobile network, the server restarting).
 */
export const UPLOAD_RETRY_MS = [1000, 3000] as const;

/**
 * `fetch`, tried again after a network error or a gateway status: the
 * body is a File, read anew each time, and a retried upload only stages
 * another copy, which the server sweeps.
 */
async function fetchRetried(
  client: ConnectionClient,
  url: URL,
  init: RequestInit,
): Promise<Response> {
  for (let attempt = 0; ; attempt++) {
    const last = attempt >= UPLOAD_RETRY_MS.length;
    try {
      const res = await fetch(url, init);
      if (last || !GATEWAY_STATUSES.has(res.status)) return res;
    } catch (error) {
      if (last) throw error;
    }
    await new Promise((resolve) =>
      setTimeout(resolve, UPLOAD_RETRY_MS[attempt]),
    );
    if (!client.isCurrent())
      throw new Error("connection changed during upload");
  }
}

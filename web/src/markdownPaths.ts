/**
 * Markdown links and resources resolved against their document's path,
 * without the app's state: what the Markdown renderer (markdownRender.ts)
 * and the workspace's files (workspaceFileUrl.ts) share.
 */

/**
 * Resolve a Markdown resource reference against its workspace-relative document.
 * Undefined means the source is not workspace-local; null means it attempted to
 * address a local path but could not be resolved inside the workspace root.
 */
export function resolveWorkspaceMarkdownPath(
  source: string,
  markdownPath: string,
): string | null | undefined {
  const trimmed = source.trim();
  if (!trimmed || trimmed.startsWith("//") || trimmed.startsWith("#")) {
    return undefined;
  }
  if (/^[a-z][a-z0-9+.-]*:/i.test(trimmed)) return undefined;

  const encodedPath = trimmed.split(/[?#]/, 1)[0] ?? "";
  let resourcePath: string;
  try {
    resourcePath = decodeURIComponent(encodedPath).replace(/\\/g, "/");
  } catch {
    return null;
  }
  if (!resourcePath) return null;

  const document = markdownPath.replace(/\\/g, "/");
  const prefix = document.match(/^(?:[a-z]:)?\//i)?.[0] ?? "";
  const parts = resourcePath.startsWith("/")
    ? []
    : document.slice(prefix.length).split("/").slice(0, -1);
  for (const part of resourcePath.split("/")) {
    if (!part || part === ".") continue;
    if (part.includes("\0")) return null;
    if (part === "..") {
      if (parts.length === 0) return null;
      parts.pop();
      continue;
    }
    parts.push(part);
  }
  return parts.length > 0 ? `${prefix}${parts.join("/")}` : null;
}

export function resolveWorkspaceMarkdownLink(
  source: string,
  markdownPath: string,
): { path: string; fragment: string } | null | undefined {
  const trimmed = source.trim();
  const path = trimmed.startsWith("#")
    ? markdownPath
    : resolveWorkspaceMarkdownPath(trimmed, markdownPath);
  if (path === null || path === undefined) return path;
  const hashIndex = trimmed.indexOf("#");
  let fragment = hashIndex < 0 ? "" : trimmed.slice(hashIndex + 1);
  try {
    fragment = decodeURIComponent(fragment);
  } catch {
    /* Keep malformed fragments literal. */
  }
  return { path, fragment };
}

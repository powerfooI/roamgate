/**
 * A path in a checkout, without the app's state: what the Markdown renderer
 * (markdownRender.ts) and the workspace's resources (workspaceResource.ts)
 * share.
 */

export function normalizedCheckoutPath(path: string): string {
  const normalized = path
    .trim()
    .replace(/\\/g, "/")
    .replace(/\/{2,}/g, "/");
  if (normalized === "/") return normalized;
  return normalized.replace(/\/+$/, "");
}

export function relativePathWithinCheckout(
  checkoutPath: string,
  candidatePath?: string | null,
): string | undefined {
  if (!candidatePath) return undefined;
  const root = normalizedCheckoutPath(checkoutPath);
  const candidate = normalizedCheckoutPath(candidatePath);
  if (!root || !candidate) return undefined;
  if (candidate === root) return "";
  const prefix = root === "/" ? "/" : `${root}/`;
  if (!candidate.startsWith(prefix)) return undefined;
  const relative = candidate.slice(prefix.length);
  if (!relative || relative.split("/").some((part) => part === "..")) {
    return undefined;
  }
  return relative;
}

/**
 * A browser on a node's machine (the Mac) that opens the home's page (the
 * desktop's) is sent by the home to the node's own page, the path, query
 * and fragment kept (docs/ARCHITECTURE.md, Node pages). `?stay=home` keeps
 * a browser on the home for its session; the node page's "Open on the
 * desktop" link uses it. The interface setting below turns it off for
 * every browser; absent, it is on.
 */
export const NODE_REDIRECT_SETTING_KEY = "nodePageRedirect";

/** The query parameter, and its value, that keep a browser on the home. */
export const STAY_HOME_PARAM = "stay";
export const STAY_HOME_VALUE = "home";

/** Whether the server's interface settings leave the redirect on. */
export function nodeRedirectEnabled(ui: unknown): boolean {
  if (!ui || typeof ui !== "object") return true;
  return (ui as Record<string, unknown>)[NODE_REDIRECT_SETTING_KEY] !== false;
}

/**
 * The same page on the home (`home`, its origin), kept there: the path,
 * the query with `stay=home` and the fragment.
 */
export function desktopPageUrl(
  home: string,
  here: Pick<Location, "pathname" | "search" | "hash">,
): string {
  const params = new URLSearchParams(here.search);
  params.set(STAY_HOME_PARAM, STAY_HOME_VALUE);
  return `${home.replace(/\/+$/, "")}${here.pathname}?${params.toString()}${here.hash}`;
}

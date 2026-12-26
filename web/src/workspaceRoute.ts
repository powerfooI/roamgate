import { desktopPageUrl } from "./nodeRedirect";

type Page = Pick<Location, "search" | "hash">;

export function terminalWorkspace(
  page: Page,
  nodeHome: string | null,
): boolean {
  return (
    nodeHome !== null ||
    new URLSearchParams(page.search).get("herdr") === "1" ||
    /^#roamgate-(work|task|review)=/.test(page.hash)
  );
}

// A node has no project processes of its own. Keep the new page on the home
// even when the home normally redirects this browser to a nearby node.
export function projectsUrl(nodeHome: string | null) {
  return nodeHome
    ? desktopPageUrl(nodeHome, { pathname: "/", search: "", hash: "" })
    : "/";
}

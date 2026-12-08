import { renderMarkdown } from "./markdownRender";

/**
 * The script of a Work board shared as static pages (the server's
 * `roamgate_work::share` renders them; docs/ARCHITECTURE.md, "Sharing a
 * board"): each `<pre class="md-src">` holds a description's or a
 * comment's Markdown as text, and is drawn here with the app's own
 * renderer and sanitizer (markdownRender.ts). Without JavaScript the page
 * shows the Markdown as written.
 *
 * Built by the web toolchain (`bun run build:assets`,
 * vite.share.config.ts) into contract/assets/js/share-board.js, a classic
 * script the server copies next to the pages. A link to another RFC's file
 * (`0053-videotestsrc.md`) goes to that RFC's page when the board has it
 * (the page's `#rfc-pages` map); any other relative link has nowhere to
 * go on the share site and is left as text.
 */
export default function shareBoard() {
  const d = document;
  const map = d.getElementById("rfc-pages");
  let pages: Record<string, string> = {};
  try {
    pages = map ? (JSON.parse(map.textContent ?? "{}") as typeof pages) : {};
  } catch {
    pages = {};
  }
  const rfcOf = (href: string) => {
    const found = /(?:^|\/)(\d{4})-[^/]*\.md(?:#.*)?$/.exec(href);
    return found ? pages[found[1]!] : undefined;
  };
  for (const source of d.querySelectorAll<HTMLElement>("pre.md-src")) {
    const holder = d.createElement("div");
    holder.className = source.dataset.inline ? "md md-inline" : "md";
    holder.innerHTML = renderMarkdown(source.textContent ?? "", {
      breaks: !!source.dataset.breaks,
    });
    for (const link of holder.querySelectorAll<HTMLAnchorElement>("a[href]")) {
      const href = link.getAttribute("href") ?? "";
      if (/^(https?:|mailto:|#)/i.test(href)) continue;
      const page = rfcOf(href);
      if (page) {
        link.setAttribute("href", page);
        link.removeAttribute("target");
        link.removeAttribute("rel");
      } else {
        link.removeAttribute("href");
        link.removeAttribute("target");
        link.removeAttribute("rel");
        link.title = "A file of the project: not on this site";
      }
    }
    source.replaceWith(holder);
  }
}

if (typeof document !== "undefined") {
  if (document.readyState === "loading")
    document.addEventListener("DOMContentLoaded", () => shareBoard());
  else shareBoard();
}

import { afterAll, beforeAll, expect, test } from "bun:test";
import { Window as BrowserWindow } from "happy-dom";
import shareBoard from "./shareBoard";

/*
 * A shared board's page (roamgate_work::share::render): its Markdown,
 * written as text in `pre.md-src`, drawn with the app's own renderer; a
 * link to another RFC's file goes to its page, any other relative link
 * goes nowhere.
 */

const browser = new BrowserWindow({ url: "https://share.example/gst2/" });
const globalsUsed = {
  document: browser.document,
  DOMParser: browser.DOMParser,
  NodeFilter: browser.NodeFilter,
};
const saved = new Map<string, PropertyDescriptor | undefined>();

beforeAll(() => {
  for (const [key, value] of Object.entries(globalsUsed)) {
    saved.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
    Object.defineProperty(globalThis, key, {
      configurable: true,
      writable: true,
      value,
    });
  }
});

afterAll(() => {
  for (const [key, descriptor] of saved) {
    if (descriptor) Object.defineProperty(globalThis, key, descriptor);
    else Reflect.deleteProperty(globalThis, key);
  }
});

test("a page's Markdown is drawn, sanitized, its RFC links made pages", () => {
  const document = browser.document;
  document.body.innerHTML = `<pre class="md-src"># Title

- [ ] **D1. The codec.** See [RFC-0053](0053-video.md), [the plan](plan.md) and [docs](https://example.org/).

<script>alert(1)</script></pre><script type="application/json" id="rfc-pages">{"0053":"aaaa.html"}</script>`;
  shareBoard();
  const drawn = document.querySelector(".md");
  expect(drawn).not.toBeNull();
  expect(drawn?.querySelector("h1")?.textContent).toBe("Title");
  expect(drawn?.querySelector("input[type=checkbox]")).not.toBeNull();
  const links = [...(drawn?.querySelectorAll("a") ?? [])].map((link) => [
    link.textContent,
    link.getAttribute("href"),
  ]);
  expect(links).toEqual([
    ["RFC-0053", "aaaa.html"],
    ["the plan", null],
    ["docs", "https://example.org/"],
  ]);
  expect(drawn?.innerHTML).not.toContain("<script");
  expect(document.querySelector("pre.md-src")).toBeNull();
});

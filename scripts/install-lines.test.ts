import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import {
  agentLine,
  type InstallLines,
  renderInstallAgent,
} from "./pages-content";

// The getting-started lines have one source, site/install.json: the README,
// the deployment guide and the site show them with its base, and
// `cargo xtask getting-started` runs them against a local mirror.
const root = join(import.meta.dir, "..");
const read = (path: string) => readFileSync(join(root, path), "utf8");
const install = JSON.parse(read("site/install.json")) as InstallLines & {
  variable: string;
};
const unix = install.unix.replace("{base}", install.base);
const windows = install.windows.replace("{base}", install.base);

test("the README and the deployment guide show the getting-started lines", () => {
  for (const path of ["README.md", "docs/DEPLOYMENT.md"]) {
    const text = read(path);
    expect(text).toContain(`\`\`\`bash\n${unix}\n\`\`\``);
    expect(text).toContain(`\`\`\`powershell\n${windows}\n\`\`\``);
    expect(text).toContain(`\`${install.url}\``);
  }
  // At the top of the README: before its first screenshot.
  const readme = read("README.md");
  expect(readme.indexOf(unix)).toBeLessThan(readme.indexOf("## Screenshots"));
});

test("the site shows them in one tab per system, copying the line itself", () => {
  const html = read("site/index.html");
  const commands = [...html.matchAll(/data-install-command="([^"]*)"/g)].map(
    (match) => match[1],
  );
  expect(commands).toEqual([unix, unix, windows]);
  for (const [system, line] of [
    ["linux", unix],
    ["macos", unix],
    ["windows", windows],
  ]) {
    expect(html).toContain(`id="install-tab-${system}"`);
    expect(html).toContain(`aria-controls="install-panel-${system}"`);
    expect(html).toContain(`</span>${line}</code>`);
  }
  expect(html).toContain('role="tablist"');
  // Near the top: the first section after the hero.
  expect(html.indexOf('id="install"')).toBeLessThan(
    html.indexOf('id="product"'),
  );
  // The script copies the shown line, not a copy of its own.
  expect(read("site/main.js")).not.toContain("install-roamgate.sh");
});

test("the installers download from the variable, else the lines' base", () => {
  const sh = read("scripts/install-roamgate.sh");
  const repository = /^github_repository="([^"]+)"$/m.exec(sh)?.[1];
  expect(`https://github.com/${repository}/releases/latest/download`).toBe(
    install.base,
  );
  expect(sh).toContain(install.variable);
  const ps1 = read("scripts/install-roamgate.ps1");
  const psRepository = /^\s*\$githubRepository = '([^']+)'$/m.exec(ps1)?.[1];
  expect(psRepository).toBe(repository);
  expect(ps1).toContain(
    "https://github.com/$githubRepository/releases/latest/download",
  );
  expect(ps1).toContain(
    `Setting '${install.variable.replace("ROAMGATE_", "")}'`,
  );
});

test("the README and the site show the line for a coding agent", () => {
  const line = agentLine(install);
  expect(line).toBe(
    `Install Roamgate on this machine by following ${install.site}install-agent.md`,
  );
  expect(install.site).toEndWith("/");
  expect(read("README.md")).toContain(`\`\`\`text\n${line}\n\`\`\``);
  const html = read("site/index.html");
  expect(html).toContain(`data-agent-line>${line}</p>`);
  expect(html).toContain("data-copy-agent");
  // Beside the OS tabs, in the same install card.
  expect(html.indexOf("data-agent-line")).toBeGreaterThan(
    html.indexOf('id="install-panel-windows"'),
  );
  expect(html.indexOf("data-agent-line")).toBeLessThan(
    html.indexOf('id="product"'),
  );
});

test("install-agent.md runs install.json's own lines, and only those", () => {
  const template = read("site/install-agent.md");
  // The template copies no line: it names install.json's slots.
  expect(template).not.toContain("install-roamgate.sh");
  expect(template).not.toContain("install-roamgate.ps1");
  expect(template).not.toContain(install.base);
  const page = renderInstallAgent(template, install);
  expect(page).not.toMatch(/\{[a-z]+\}/);
  const blocks = [...page.matchAll(/```(\w+)\n([\s\S]*?)\n```/g)].map(
    (match) => [match[1], match[2]],
  );
  expect(blocks).toEqual([
    ["bash", unix],
    ["powershell", windows],
    ["bash", install.url],
  ]);
  expect(page).not.toContain("roamgate herdr status");
  // Every installer it names is the one install.json's lines download.
  for (const url of page.match(/https:\/\/\S*install-roamgate\.\w+/g) ?? []) {
    expect([unix, windows].some((line) => line.includes(url))).toBe(true);
  }
  expect(page).toContain(`${install.site}tutorial/`);
  // It asks before sudo, a service, or listening beyond localhost.
  for (const words of ["sudo", "background service", "beyond localhost"]) {
    expect(page).toContain(words);
  }
  expect(() => renderInstallAgent("{unix} {windows}", install)).toThrow(
    "Missing install slot: {url}",
  );
  expect(() =>
    renderInstallAgent("{unix} {windows} {url} {nope}", install),
  ).toThrow("Unknown install slot: {nope}");
});

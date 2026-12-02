import { cp, copyFile, mkdir, rm, stat, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  type InstallLines,
  renderInstallAgent,
  renderTutorial,
  verifySiteReferences,
} from "./pages-content";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const sourceDirectory = join(root, "site");
const outputDirectory = join(root, ".pages-dist");
const assetDirectory = join(outputDirectory, "assets");

const assets = [
  ["docs/images/roamgate-handoff.gif", "roamgate-handoff.gif"],
  ["docs/images/roamgate-handoff.mp4", "roamgate-handoff.mp4"],
  ["docs/images/roamgate-handoff.webp", "roamgate-handoff.webp"],
  ["docs/images/roamgate-desktop-changes.png", "roamgate-desktop-changes.png"],
  ["docs/images/roamgate-desktop-files.png", "roamgate-desktop-files.png"],
  ["docs/images/roamgate-desktop-threads.png", "roamgate-desktop-threads.png"],
  ["docs/images/roamgate-review-thread.png", "roamgate-review-thread.png"],
  ["docs/images/roamgate-mobile-changes.png", "roamgate-mobile-changes.png"],
  ["docs/images/roamgate-mobile-files.png", "roamgate-mobile-files.png"],
  ["docs/images/roamgate-mobile-terminal.png", "roamgate-mobile-terminal.png"],
  ["docs/images/roamgate-desktop-ranger.png", "roamgate-desktop-ranger.png"],
  ["docs/images/roamgate-mobile-ranger.png", "roamgate-mobile-ranger.png"],
  ["docs/images/roamgate-desktop-work.png", "roamgate-desktop-work.png"],
  [
    "docs/images/roamgate-desktop-work-item.png",
    "roamgate-desktop-work-item.png",
  ],
  ["docs/images/roamgate-mobile-work.png", "roamgate-mobile-work.png"],
  ["docs/images/roamgate-desktop-review.png", "roamgate-desktop-review.png"],
  [
    "docs/images/roamgate-desktop-agent-chat.png",
    "roamgate-desktop-agent-chat.png",
  ],
  [
    "docs/images/roamgate-mobile-agent-chat.png",
    "roamgate-mobile-agent-chat.png",
  ],
  ["docs/images/roamgate-agents-sidebar.png", "roamgate-agents-sidebar.png"],
  ["docs/images/roamgate-terminal-tests.png", "roamgate-terminal-tests.png"],
  [
    "docs/images/roamgate-desktop-rendered-comments.png",
    "roamgate-desktop-rendered-comments.png",
  ],
] as const;

function siteUrlFrom(value: string | undefined): string {
  if (!value?.trim()) return "https://roamgate.dev/";
  const url = new URL(value.trim());
  if (url.protocol !== "https:") {
    throw new Error(`ROAMGATE_SITE_URL must be an https URL: ${value}`);
  }
  return url.href.endsWith("/") ? url.href : `${url.href}/`;
}

async function ensureFile(path: string): Promise<void> {
  const file = await stat(path);
  if (!file.isFile()) throw new Error(`Expected a file at ${path}`);
}

await rm(outputDirectory, { force: true, recursive: true });
await cp(sourceDirectory, outputDirectory, { recursive: true });
await mkdir(assetDirectory, { recursive: true });

for (const [source, destination] of assets) {
  const sourcePath = join(root, source);
  await ensureFile(sourcePath);
  await copyFile(sourcePath, join(assetDirectory, destination));
}

const tutorial = await renderTutorial(
  await Bun.file(join(root, "docs/TUTORIAL.md")).text(),
);
const tutorialPath = join(outputDirectory, "tutorial/index.html");
const template = await Bun.file(tutorialPath).text();
for (const slot of ["content", "navigation"]) {
  if (!template.includes(`<!-- tutorial:${slot} -->`)) {
    throw new Error(`Missing tutorial template slot: ${slot}`);
  }
}
await writeFile(
  tutorialPath,
  template
    .replace("<!-- tutorial:content -->", () => tutorial.content)
    .replace("<!-- tutorial:navigation -->", () => tutorial.navigation),
);

const build = await Bun.build({
  entrypoints: [
    join(sourceDirectory, "main.js"),
    join(sourceDirectory, "styles.css"),
    join(sourceDirectory, "tutorial.js"),
    join(sourceDirectory, "tutorial.css"),
  ],
  outdir: outputDirectory,
  minify: true,
  target: "browser",
});
if (!build.success) {
  throw new AggregateError(build.logs, "Failed to optimize the Pages site");
}

const install = (await Bun.file(
  join(sourceDirectory, "install.json"),
).json()) as InstallLines;
await writeFile(
  join(outputDirectory, "install-agent.md"),
  renderInstallAgent(
    await Bun.file(join(sourceDirectory, "install-agent.md")).text(),
    install,
  ),
);

// The canonical and social URLs name roamgate.dev; a deployment served
// elsewhere (a fork's github.io Pages) passes its own address as
// ROAMGATE_SITE_URL, the Pages base URL, so they point at the site served.
const productionUrl = "https://roamgate.dev/";
const siteUrl = siteUrlFrom(process.env.ROAMGATE_SITE_URL);
if (siteUrl !== productionUrl) {
  for (const path of [
    "index.html",
    "tutorial/index.html",
    "robots.txt",
    "sitemap.xml",
  ]) {
    const file = join(outputDirectory, path);
    const text = await Bun.file(file).text();
    await writeFile(file, text.replaceAll(productionUrl, siteUrl));
  }
}

await writeFile(join(outputDirectory, ".nojekyll"), "");
await verifySiteReferences(outputDirectory);

const size = await Array.fromAsync(
  new Bun.Glob("**/*").scan({ cwd: outputDirectory, onlyFiles: true }),
  async (path) => {
    const file = await stat(join(outputDirectory, path));
    return file.size;
  },
).then((sizes) => sizes.reduce((total, fileSize) => total + fileSize, 0));

process.stdout.write(
  `Built GitHub Pages site in .pages-dist (${assets.length} shared media assets, ${(size / 1024 / 1024).toFixed(2)} MiB)\n`,
);

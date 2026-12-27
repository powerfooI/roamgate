// Local cache shared by checkouts with identical inputs. Never share a
// writable output tree, compiler state or Vite's development cache.
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  constants,
  cpSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  renameSync,
  rmSync,
  utimesSync,
  writeFileSync,
} from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { makeRunTemp } from "./stale-temp";

const output = "server/public";

function digest(root: string, files: string[], context = "") {
  const hash = createHash("sha256").update(context);
  function visit(path: string) {
    const file = join(root, path);
    const stat = lstatSync(file);
    if (stat.isDirectory()) {
      for (const name of readdirSync(file).sort()) visit(join(path, name));
    } else if (stat.isFile()) {
      const data = readFileSync(file);
      // Vite dotenv expansion may depend on arbitrary shell variables.
      if (
        root === "." &&
        /^(web[\\/])?\.env($|\.)/.test(path) &&
        data.includes("$")
      )
        throw new Error("Variable expansion in dotenv file");
      hash.update(JSON.stringify([path, data.length])).update(data);
    } else {
      throw new Error(`Unsupported cache input: ${file}`);
    }
  }
  for (const file of files) visit(file);
  return hash.digest("hex");
}

function inputKey(task: string) {
  // Include untracked inputs as well as tracked ones. The lockfile describes
  // the frozen install. Never hash workspace paths or generated outputs.
  const files = [
    "bun.lock",
    "bunfig.toml",
    "package.json",
    "tsconfig.json",
    "node_modules/typescript/package.json",
    "web/node_modules/vite/package.json",
    "shared",
    "server/src",
    "server/package.json",
    "server/tsconfig.json",
    "server/claude-mod/hooks",
    "contract/assets",
    "contract/tools",
    "contract/vectors/vectors.ts",
    "scripts",
    ...readdirSync("web")
      .sort()
      .filter(
        (name) =>
          ![
            "node_modules",
            "dist",
            "vite.config.js",
            "vite.config.d.ts",
          ].includes(name) && !name.endsWith(".tsbuildinfo"),
      )
      .map((name) => join("web", name)),
    ...readdirSync(".")
      .sort()
      .filter((name) =>
        /^(\.env($|\.)|postcss\.config\.|\.postcssrc|\.browserslistrc)/.test(
          name,
        ),
      ),
  ];
  const env = Object.keys(process.env)
    .filter((name) =>
      /^(VITE_|NODE_ENV$|NODE_OPTIONS$|BROWSERSLIST)/.test(name),
    )
    .sort()
    .map((name) => [name, process.env[name]]);
  return digest(
    ".",
    files,
    JSON.stringify([
      task,
      process.platform,
      process.arch,
      Bun.revision,
      execFileSync("node", ["-v"], { encoding: "utf8" }).trim(),
      env,
    ]),
  );
}

function copyTree(from: string, to: string) {
  // Request copy-on-write where supported. Never hard-link writable assets.
  cpSync(from, to, { recursive: true, mode: constants.COPYFILE_FICLONE });
}

function restore(entry: string, build: boolean) {
  const stamp = join(entry, "success");
  if (!existsSync(stamp)) return false;
  const expected = readFileSync(stamp, "utf8");
  if (build) {
    const stage = mkdtempSync("server/.restore-");
    try {
      const tree = join(stage, "public");
      mkdirSync(tree);
      copyTree(join(entry, "public"), tree);
      if (digest(tree, ["."]) !== expected) return false;
      rmSync(output, { recursive: true, force: true });
      renameSync(tree, output);
    } finally {
      rmSync(stage, { recursive: true, force: true });
    }
  } else if (expected !== "ok") return false;
  const now = new Date();
  utimesSync(entry, now, now);
  return true;
}

// The postbuild check caps each build at 32 MiB. Keep the last 16 builds
// (512 MiB at most) and a separate set of small typecheck success markers.
export function prune(cache: string) {
  let builds = 16;
  let checks = 128;
  const entries = readdirSync(cache)
    .filter((name) => /^(web|check)-[a-f0-9]{64}$/.test(name))
    .map((name) => ({ name, time: lstatSync(join(cache, name)).mtimeMs }))
    .sort((a, b) => b.time - a.time);
  for (const { name } of entries) {
    if ((name.startsWith("web-") ? --builds : --checks) < 0)
      rmSync(join(cache, name), { recursive: true, force: true });
  }
}

function publish(cache: string, entry: string, build: boolean) {
  mkdirSync(cache, { recursive: true, mode: 0o700 });
  const stage = makeRunTemp(".write-", cache);
  try {
    const tree = join(stage, "public");
    if (build) copyTree(output, tree);
    writeFileSync(join(stage, "success"), build ? digest(tree, ["."]) : "ok");
    // A concurrent build of the same key may have published first.
    try {
      renameSync(stage, entry);
    } catch (error) {
      if (!existsSync(entry)) throw error;
    }
    prune(cache);
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

function bun(...args: string[]) {
  const result = spawnSync(process.execPath, args, { stdio: "inherit" });
  if (result.error) throw result.error;
  return result.status ?? 1;
}

function main(task: string, args: string[]) {
  const run = () => bun("run", `uncached:${task}`, ...args);
  if (process.env.CI || process.env.ROAMGATE_TS_CACHE === "0" || args.length)
    return run();

  const build = task === "build:web";
  const dir =
    process.platform === "darwin" && tmpdir().includes("/var/folders/")
      ? tmpdir()
      : process.env.XDG_CACHE_HOME || join(homedir(), ".cache");
  const cache = join(
    process.env.ROAMGATE_TS_CACHE_DIR || dir,
    "roamgate-ts-v1",
  );
  let key: string;
  try {
    key = inputKey(task);
  } catch (error) {
    console.warn("[ts-cache] bypass", error);
    return run();
  }
  const entry = join(cache, `${build ? "web" : "check"}-${key}`);
  if (existsSync(entry)) {
    let hit = false;
    try {
      hit = restore(entry, build);
    } catch (error) {
      console.warn("[ts-cache] cannot restore", error);
    }
    if (hit) {
      console.log(`[ts-cache] hit ${task}`);
      return build ? bun("scripts/check-web-assets.mjs") : 0;
    }
    // Discard incomplete or corrupt entries so a fresh run can repair them.
    try {
      rmSync(entry, { recursive: true, force: true });
    } catch (error) {
      console.warn("[ts-cache] cannot discard entry", error);
    }
  }
  console.log(`[ts-cache] miss ${task}`);
  const status = run();
  if (status === 0) {
    try {
      // Do not publish an in-flight edit under the old source digest.
      if (inputKey(task) === key) publish(cache, entry, build);
    } catch (error) {
      console.warn("[ts-cache] cannot save", error);
    }
  }
  return status;
}

if (import.meta.main)
  process.exit(main(process.argv[2], process.argv.slice(3)));

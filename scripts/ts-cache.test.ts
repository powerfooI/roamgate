import { afterEach, beforeEach, expect, test } from "bun:test";
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  utimesSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { prune } from "./ts-cache";

let root: string;
let a: string;
let b: string;
let cache: string;

function write(dir: string, path: string, data = "") {
  mkdirSync(dirname(join(dir, path)), { recursive: true });
  writeFileSync(join(dir, path), data);
}

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), "ts-cache-test-"));
  a = join(root, "first");
  b = join(root, "second");
  cache = join(root, "roamgate-ts-v1");
  for (const path of [
    "bun.lock",
    "bunfig.toml",
    "tsconfig.json",
    "node_modules/typescript/package.json",
    "web/node_modules/vite/package.json",
    "web/src/app.ts",
    "shared/model.ts",
    "server/src/types.ts",
    "server/package.json",
    "server/tsconfig.json",
    "server/claude-mod/hooks/tools.ts",
    "contract/assets/data.json",
    "contract/tools/catalog.json",
    "contract/vectors/vectors.ts",
  ])
    write(a, path, path.endsWith(".json") ? "{}" : "");
  write(
    a,
    "package.json",
    JSON.stringify({
      scripts: {
        "uncached:build:web": "bun scripts/fake.ts",
        "uncached:typecheck": "bun scripts/fake.ts",
        "uncached:typecheck:bun": "bun scripts/fake.ts",
      },
    }),
  );
  write(
    a,
    "scripts/fake.ts",
    `
    console.log("ran compiler");
    if (process.env.FAIL) process.exit(23);
    if (process.env.EDIT) await Bun.write("shared/model.ts", "edit");
    await Bun.write("server/public/index.html", "fresh");
  `,
  );
  write(a, "scripts/check-web-assets.mjs", 'console.log("checked assets")');
  cpSync(a, b, { recursive: true });
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

async function run(cwd: string, task = "build:web", env = {}, status = 0) {
  const child = Bun.spawn(
    [process.execPath, join(import.meta.dir, "ts-cache.ts"), task],
    {
      cwd,
      env: {
        ...process.env,
        CI: "",
        FAIL: "",
        EDIT: "",
        ROAMGATE_TS_CACHE: "1",
        ROAMGATE_TS_CACHE_DIR: root,
        ...env,
      },
      stdout: "pipe",
      stderr: "pipe",
    },
  );
  const [log, errors, code] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);
  expect(code, errors).toBe(status);
  return log;
}

test("web hits replace stale assets with isolated, verified copies", async () => {
  expect(await run(a)).toContain("ran compiler");
  write(a, "server/public/index.html", "edited");
  write(b, "server/public/stale.js");
  write(b, "crates/example/src/lib.rs");
  write(b, "web/tsconfig.tsbuildinfo");
  const hit = await run(b);
  expect(hit).toContain("checked assets");
  expect(hit).not.toContain("ran compiler");
  expect(readFileSync(join(b, "server/public/index.html"), "utf8")).toBe(
    "fresh",
  );
  expect(existsSync(join(b, "server/public/stale.js"))).toBe(false);
  write(cache, join(readdirSync(cache)[0], "public/index.html"), "damaged");
  expect(await run(b)).toContain("ran compiler");
  expect(await run(b)).toContain("hit build:web");
});

test("input changes, CI and explicit bypass run the original task", async () => {
  await run(a);
  for (const path of [
    "shared/model.ts",
    "web/public/new.svg",
    "bun.lock",
    "web/.env.production",
  ]) {
    write(b, path, "changed");
    expect(await run(b)).toContain("ran compiler");
  }
  for (const env of [
    { VITE_FEATURE: "1" },
    { CI: "true" },
    { ROAMGATE_TS_CACHE: "0" },
  ])
    expect(await run(b, "build:web", env)).toContain("ran compiler");
});

test("only passing checks are reused and checkers have separate keys", async () => {
  await run(a, "typecheck", { FAIL: "1" }, 23);
  await run(a, "typecheck", { EDIT: "1" });
  write(a, "shared/model.ts");
  expect(await run(b, "typecheck")).toContain("ran compiler");
  expect(await run(a, "typecheck")).toContain("hit typecheck");
  expect(await run(a, "typecheck:bun")).toContain("ran compiler");
  write(b, "server/src/types.ts", "changed");
  expect(await run(b, "typecheck")).toContain("ran compiler");
});

test("parallel publishers leave a usable entry and eviction keeps recent builds", async () => {
  await Promise.all([run(a), run(b)]);
  expect(await run(a)).toContain("hit build:web");
  for (let i = 0; i < 16; i++) {
    const dir = join(cache, "web-" + String(i).padStart(64, "0"));
    mkdirSync(dir);
    utimesSync(dir, 100 + i, 100 + i);
  }
  prune(cache);
  expect(readdirSync(cache)).toHaveLength(16);
  expect(existsSync(join(cache, "web-" + "0".repeat(64)))).toBe(false);
  expect(await run(b)).toContain("hit build:web");
});

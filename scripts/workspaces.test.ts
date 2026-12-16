import { expect, test } from "bun:test";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { createRequire } from "node:module";

const root = new URL("../", import.meta.url);

test("workspaces share one lockfile and root development tooling", () => {
  const requireRoot = createRequire(new URL("package.json", root));
  const manifest = requireRoot("./package.json");
  const lock = Bun.JSONC.parse(
    readFileSync(new URL("bun.lock", root), "utf8"),
  ) as { workspaces: Record<string, unknown> };
  expect(manifest.workspaces).toEqual(["web", "server"]);
  expect(Object.keys(lock.workspaces).sort()).toEqual(["", "server", "web"]);
  for (const workspace of manifest.workspaces) {
    const requireWorkspace = createRequire(
      new URL(`${workspace}/package.json`, root),
    );
    const child = requireWorkspace("./package.json");
    for (const lockfile of [
      "bun.lock",
      "bun.lockb",
      "package-lock.json",
      "yarn.lock",
      "pnpm-lock.yaml",
    ]) {
      expect(existsSync(new URL(`${workspace}/${lockfile}`, root))).toBe(false);
    }
    for (const tool of ["typescript", "bun-types"]) {
      expect(manifest.devDependencies[tool]).toBeDefined();
      expect(child.devDependencies?.[tool]).toBeUndefined();
      expect(child.dependencies?.[tool]).toBeUndefined();
      expect(requireWorkspace.resolve(`${tool}/package.json`)).toBe(
        requireRoot.resolve(`${tool}/package.json`),
      );
    }
  }
});

test("development bridge and Vite proxies stay off the production port", async () => {
  const requireRoot = createRequire(new URL("package.json", root));
  const { scripts } = requireRoot("./package.json");
  expect(scripts["dev:server"]).toBe(
    "NODE_ENV=development HOST=127.0.0.1 PORT=8788 cargo run -p roamgate --",
  );

  const { default: config } = await import("../web/vite.config");
  for (const path of ["/api", "/ws", "/login"]) {
    expect(config.server?.proxy?.[path]).toMatchObject({
      target: "http://127.0.0.1:8788",
    });
  }
  expect(config.server?.proxy?.["/ws"]).toMatchObject({ ws: true });
});

test("CI keeps the complete non-browser validation gate", () => {
  const workflow = Bun.YAML.parse(
    readFileSync(new URL(".github/workflows/ci.yml", root), "utf8"),
  ) as {
    on: { pull_request: { "paths-ignore": string[] } };
    jobs: Record<string, { if?: string; steps: { run?: string }[] }>;
  };
  expect(workflow.on.pull_request["paths-ignore"]).toEqual([
    "crates/**/*.rs",
    "parity/**/*.rs",
    "xtask/**/*.rs",
  ]);
  const requireRoot = createRequire(new URL("package.json", root));
  const { scripts } = requireRoot("./package.json");
  expect(scripts.test).toBe("bun test");
  expect(scripts["test:quick"]).toBe("bun test --parallel=4");
  expect(scripts["typecheck:bun"]).toBe(
    "bun check -p tsconfig.json && bun check -p web/tsconfig.json && bun check -p server/tsconfig.json",
  );
  expect(scripts["test:browser"]).toBeUndefined();
  expect(Object.keys(workflow.jobs)).toEqual(["validate"]);
  const windows = Bun.YAML.parse(
    readFileSync(
      new URL(".github/workflows/windows-installers.yml", root),
      "utf8",
    ),
  ) as {
    on: { pull_request: { paths: string[] }; push: { paths: string[] } };
    jobs: typeof workflow.jobs;
  };
  expect(windows.on.pull_request.paths).toContain("scripts/install-*.ps1");
  expect(windows.on.push.paths).toEqual(windows.on.pull_request.paths);
  expect(
    windows.jobs["windows-scripts"].steps.flatMap((step) =>
      step.run ? [step.run] : [],
    ),
  ).toEqual([
    "bun install --frozen-lockfile",
    "bun test scripts/install-plugin.windows.test.ts scripts/install-roamgate.windows.test.ts",
  ]);
  expect(workflow.jobs.validate.if).toBeUndefined();
  expect(
    workflow.jobs.validate.steps.flatMap((step) =>
      step.run ? [step.run] : [],
    ),
  ).toEqual([
    "bun install --frozen-lockfile",
    "bun run format:check",
    "bun run lint",
    "bun run typecheck",
    "bun run typecheck:bun",
    "bun run build:site",
    // The tests in an empty temporary directory, left empty.
    'mkdir -p "$RUNNER_TEMP/tests-tmp"\necho "TMPDIR=$RUNNER_TEMP/tests-tmp" >> "$GITHUB_ENV"\n',
    "bun run test:quick",
    'bash scripts/check-temp-clean.sh "$TMPDIR"',
  ]);
});

test("CI and release jobs install once from the workspace root", () => {
  for (const file of [
    "ci.yml",
    "windows-installers.yml",
    "prepare-release.yml",
    "release.yml",
  ]) {
    const workflow = Bun.YAML.parse(
      readFileSync(new URL(`.github/workflows/${file}`, root), "utf8"),
    ) as {
      jobs: Record<
        string,
        {
          uses?: string;
          steps: { run?: string; "working-directory"?: string }[];
        }
      >;
    };
    for (const [name, job] of Object.entries(workflow.jobs)) {
      // A reusable workflow's call: rust-checks.yml is checked on its own.
      if (job.uses) continue;
      const installs = job.steps.filter((step) =>
        step.run?.includes("bun install"),
      );
      // Jobs without Bun: the release's publish, its target list and the
      // runs of its packages.
      const withoutBun =
        name === "publish" ||
        (file === "release.yml" && (name === "targets" || name === "check"));
      expect(installs).toEqual(
        withoutBun ? [] : [{ run: "bun install --frozen-lockfile" }],
      );
    }
  }
});

test("all workflows use the pinned Bun runtime and matching types", () => {
  const manifest = JSON.parse(
    readFileSync(new URL("package.json", root), "utf8"),
  );
  const version = "1.4.4";
  expect(manifest.packageManager).toBe(`bun@${version}`);
  expect(manifest.engines.bun).toBe(`>=${version}`);
  expect(manifest.devDependencies["bun-types"]).toBe(version);
  let setups = 0;
  for (const file of readdirSync(new URL(".github/workflows/", root))) {
    if (!/\.ya?ml$/.test(file)) continue;
    const workflow = Bun.YAML.parse(
      readFileSync(new URL(`.github/workflows/${file}`, root), "utf8"),
    ) as {
      jobs: Record<
        string,
        { steps?: { uses?: string; with?: Record<string, unknown> }[] }
      >;
    };
    for (const job of Object.values(workflow.jobs)) {
      for (const step of job.steps ?? []) {
        if (!step.uses?.startsWith("oven-sh/setup-bun@")) continue;
        setups++;
        expect(step.with?.["bun-version"]).toBe(version);
      }
    }
  }
  expect(setups).toBeGreaterThan(0);
});

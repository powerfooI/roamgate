import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { affectedCrates, nextestArgs } from "./rust-ci";

function member(dir: string, name: string, deps: string[] = []) {
  return {
    name,
    manifest_path: `/repo/${dir}/Cargo.toml`,
    dependencies: deps.map((name) => ({ name })),
  };
}

const workspace = {
  workspace_root: "/repo",
  packages: [
    member("crates/server", "server", ["review"]),
    member("crates/review", "review", ["base"]),
    member("crates/base", "base", ["review"]),
    member("crates/base-extra", "extra"),
    member("crates/roamgate-http", "roamgate-http"),
    member("crates/roamgate-claude", "roamgate-claude"),
    member("parity", "roamgate-parity", ["herdr-api"]),
    member("parity/herdr-api", "herdr-api"),
  ],
};

test("Rust PRs cover transitive users, cycles, nested crates and strict gates", () => {
  expect(affectedCrates(workspace, ["crates/base/src/lib.rs"])).toEqual([
    "base",
    "review",
    "roamgate-parity",
    "server",
  ]);
  expect(
    affectedCrates(workspace, [
      "crates/base-extra/tests/a.rs",
      "parity/herdr-api/src/lib.rs",
      "web/src/App.tsx",
      "README.md",
      "docs/DEPLOYMENT.md",
      "scripts/workspaces.test.ts",
      ".github/workflows/ci.yml",
    ]),
  ).toEqual(["extra", "herdr-api", "roamgate-parity"]);
  expect(
    affectedCrates(workspace, [
      "web/public/manifest.json",
      "server/claude-mod/hooks/client.ts",
    ]),
  ).toEqual(["roamgate-claude", "roamgate-http", "roamgate-parity"]);
  expect(nextestArgs(["review"], true)).toEqual([
    "nextest",
    "run",
    "--locked",
    "-p",
    "review",
    "-E",
    "not binary(=scenarios)",
  ]);
});

test("shared inputs and removed crates fall back to the workspace", () => {
  for (const path of [
    "Cargo.lock",
    "unknown/build-input",
    "crates/review/Cargo.toml",
    "contract/env.md",
    "crates/gone/src/lib.rs",
  ]) {
    expect(
      affectedCrates(workspace, ["crates/base/src/lib.rs", path]),
    ).toBeNull();
  }
  expect(nextestArgs(null, true)).toContain("--workspace");
  const main = nextestArgs(null, false);
  expect(main).toContain("--workspace");
  const scenarios = [
    ...main.at(-1)!.matchAll(/test\(=(parity\/scenarios\/[^)]+)\)/g),
  ];
  expect(scenarios).toHaveLength(3);
  for (const [, path] of scenarios) {
    expect(
      readFileSync(new URL(`../${path}`, import.meta.url), "utf8"),
    ).toContain("steps:");
  }
});

test("Linux checks skip unrelated files and full checks still cover all platforms", () => {
  const read = (name: string) =>
    Bun.YAML.parse(
      readFileSync(
        new URL(`../.github/workflows/${name}.yml`, import.meta.url),
        "utf8",
      ),
    );
  const rust = read("rust-linux") as {
    on: {
      pull_request: { paths: string[] };
      push: { paths: string[] };
    };
    jobs: {
      linux: { steps: { uses?: string; with?: Record<string, string> }[] };
    };
  };
  const paths = rust.on.pull_request.paths.map((glob) => new Bun.Glob(glob));
  const triggers = (path: string) => paths.some((glob) => glob.match(path));
  expect(triggers("web/src/App.tsx")).toBe(false);
  expect(triggers("README.md")).toBe(false);
  for (const path of [
    "Cargo.lock",
    "crates/roamgate/src/main.rs",
    "parity/tests/gate.rs",
    "server/claude-mod/hooks/client.ts",
    "web/public/manifest.json",
    "contract/env.md",
    "xtask/src/main.rs",
  ]) {
    expect(triggers(path)).toBe(true);
  }
  expect(rust.on.push.paths).toEqual(rust.on.pull_request.paths);
  const full = read("rust") as {
    on: { schedule: { cron: string }[] };
    jobs: { checks: { uses: string } };
  };
  expect(full.on.schedule).toHaveLength(1);
  expect(full.on).not.toHaveProperty("pull_request");
  const cache = rust.jobs.linux.steps.find((step) =>
    step.uses?.startsWith("Swatinem/rust-cache@"),
  );
  expect(cache?.with?.["save-if"]).toBe(
    "${{ github.event_name == 'push' && github.ref == 'refs/heads/main' }}",
  );
  expect(read("release")).toMatchObject({
    jobs: { checks: { uses: full.jobs.checks.uses } },
  });
  expect(read("rust-checks")).toMatchObject({
    jobs: {
      checks: {
        strategy: {
          matrix: { os: ["ubuntu-latest", "macos-latest", "windows-latest"] },
        },
      },
    },
  });
});

import { expect, test } from "bun:test";
import { execFileSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { runWithTempTarget } from "./cargo-temp";

test("one-shot builds clean their private target and return the command status", () => {
  const root = mkdtempSync(join(tmpdir(), "cargo-temp-test-"));
  try {
    const record = join(root, "target.txt");
    for (const status of [0, 23]) {
      const result = runWithTempTarget(process.execPath, [
        "-e",
        `const env = process.env;
         if (env.CARGO_INCREMENTAL !== "0" ||
             env.CARGO_TARGET_DIR !== env.CARGO_BUILD_BUILD_DIR ||
             !require("fs").existsSync(env.CARGO_TARGET_DIR)) process.exit(1);
         require("fs").writeFileSync(${JSON.stringify(record)}, env.CARGO_TARGET_DIR);
         process.exit(${status});`,
      ]);
      expect(result).toBe(status);
      expect(existsSync(readFileSync(record, "utf8"))).toBe(false);
    }
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test.skipIf(process.platform === "win32")(
  "the checkout hook shares sccache and disables incremental builds only in linked trees",
  () => {
    const root = mkdtempSync(join(tmpdir(), "cargo-hook-test-"));
    try {
      const main = join(root, "main");
      const linked = join(root, "linked");
      mkdirSync(join(main, ".cargo"), { recursive: true });
      mkdirSync(join(main, ".githooks"));
      for (const file of [".cargo/config.toml", ".githooks/post-checkout"]) {
        copyFileSync(new URL(`../${file}`, import.meta.url), join(main, file));
      }
      writeFileSync(join(root, "sccache"), "#!/bin/sh\nexit 1\n", {
        mode: 0o755,
      });
      const git = (...args: string[]) =>
        execFileSync("git", args, {
          cwd: main,
          env: { ...process.env, PATH: `${root}:${process.env.PATH}` },
        });
      git("init", "-q");
      git("config", "core.hooksPath", ".githooks");
      git("add", ".");
      git("commit", "-qm", "fixture");
      git("hook", "run", "post-checkout");
      git("worktree", "add", "-q", "--detach", linked);
      for (const dir of [main, linked]) {
        const config = readFileSync(
          join(dir, ".cargo/worktree-cache.toml"),
          "utf8",
        );
        expect(config).toContain('rustc-wrapper = "sccache"');
        expect(config).toContain('SCCACHE_CACHE_SIZE = "5G"');
        expect(config.includes("incremental = false")).toBe(dir === linked);
        expect(config).not.toMatch(/target-dir|build-dir/);
      }
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  },
);

// One-shot validation. Keep both Cargo directories private, including for
// nested builds started by parity. Only remove the directory we created.
import { spawnSync } from "node:child_process";
import { rmSync } from "node:fs";
import { makeRunTemp } from "./stale-temp";

export function runWithTempTarget(command: string, args: string[]): number {
  const target = makeRunTemp("roamgate-cargo-target-");
  try {
    const result = spawnSync(command, args, {
      stdio: "inherit",
      env: {
        ...process.env,
        CARGO_INCREMENTAL: "0",
        CARGO_TARGET_DIR: target,
        CARGO_BUILD_BUILD_DIR: target,
      },
    });
    if (result.error) throw result.error;
    return result.status ?? 1;
  } finally {
    rmSync(target, { recursive: true, force: true });
  }
}

if (import.meta.main) {
  process.exit(runWithTempTarget("cargo", process.argv.slice(2)));
}

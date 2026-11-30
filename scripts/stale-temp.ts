// Temporary directories a test run makes under the system's temporary root,
// named so that the next run can tell a dead run's from a live one's.
//
// A run removes what it makes when it ends, but one killed (a timeout, ^C,
// a crash) cannot: on 2026-11-25 and 2026-11-30 such leftovers took every
// inode of /tmp (a tmpfs) and broke every shell and test of the machine.
// So the name carries the process that made it (`<prefix><pid>-XXXXXX`),
// and a run first removes the ones of its prefix whose process is gone.
// The Rust side does the same (roamgate_base::stale_temp).
import { mkdtempSync, readdirSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

/** A name without a process (an older run's) is left this long. */
const UNOWNED_GRACE_MS = 6 * 60 * 60 * 1000;

function alive(pid: number): boolean {
  if (pid === process.pid) return true;
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    // Another user's process is alive too.
    return (error as NodeJS.ErrnoException).code === "EPERM";
  }
}

/**
 * Removes the directories `prefix` names under `root` whose process is gone,
 * and those without one older than a few hours. Never throws.
 */
export function sweepStaleTemp(
  prefix: string,
  root: string = tmpdir(),
  now: number = Date.now(),
): string[] {
  const removed: string[] = [];
  let names: string[];
  try {
    names = readdirSync(root);
  } catch {
    return removed;
  }
  for (const name of names) {
    if (!name.startsWith(prefix)) continue;
    const path = join(root, name);
    const owner = /^(\d+)-/.exec(name.slice(prefix.length));
    try {
      if (owner) {
        if (alive(Number(owner[1]))) continue;
      } else if (now - statSync(path).mtimeMs < UNOWNED_GRACE_MS) continue;
      rmSync(path, { recursive: true, force: true });
      removed.push(path);
    } catch {
      // Another run removing it too, or not ours to remove.
    }
  }
  return removed;
}

/**
 * A new directory `<prefix><pid>-XXXXXX` under `root`, once the dead runs'
 * of that prefix are removed.
 */
export function makeRunTemp(prefix: string, root: string = tmpdir()): string {
  sweepStaleTemp(prefix, root);
  return mkdtempSync(join(root, `${prefix}${process.pid}-`));
}

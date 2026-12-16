import { afterEach, beforeEach, expect, test } from "bun:test";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  rmSync,
  utimesSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { makeRunTemp, sweepStaleTemp } from "./stale-temp";

let root: string;
beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), "stale-temp-test-"));
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

async function deadPid(): Promise<number> {
  const child = Bun.spawn([process.execPath, "--version"], {
    stdout: "ignore",
  });
  await child.exited;
  return child.pid;
}

test("a dead run's directory goes, a live run's stays", async () => {
  const dead = await deadPid();
  mkdirSync(join(root, `rt-${dead}-aaaaaa`, "inside"), { recursive: true });
  mkdirSync(join(root, `rt-${process.pid}-bbbbbb`));
  mkdirSync(join(root, "other-1-cccccc"));
  sweepStaleTemp("rt-", root);
  expect(readdirSync(root).sort()).toEqual(
    ["other-1-cccccc", `rt-${process.pid}-bbbbbb`].sort(),
  );
});

test("a directory without its process goes once it is a few hours old", () => {
  const now = Date.now();
  mkdirSync(join(root, "rt-old"));
  mkdirSync(join(root, "rt-new"));
  const old = new Date(now - 7 * 60 * 60 * 1000);
  utimesSync(join(root, "rt-old"), old, old);
  sweepStaleTemp("rt-", root, now);
  expect(readdirSync(root)).toEqual(["rt-new"]);
});

test("a run's directory names its process, and is swept for a dead one", async () => {
  const dead = await deadPid();
  mkdirSync(join(root, `rt-${dead}-dddddd`));
  const made = makeRunTemp("rt-", root);
  expect(made.startsWith(join(root, `rt-${process.pid}-`))).toBe(true);
  expect(existsSync(join(root, `rt-${dead}-dddddd`))).toBe(false);
  expect(readdirSync(root).length).toBe(1);
});

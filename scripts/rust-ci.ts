import { execFileSync } from "node:child_process";
import { dirname, relative } from "node:path";

type Workspace = {
  workspace_root: string;
  packages: {
    name: string;
    manifest_path: string;
    dependencies: { name: string }[];
  }[];
};

// Cargo metadata includes dev, optional and platform-specific dependencies.
// Include their users transitively, even when a dependency has a local alias.
export function affectedCrates(workspace: Workspace, files: string[]) {
  const roots = workspace.packages.map((pkg) => ({
    name: pkg.name,
    dir: relative(workspace.workspace_root, dirname(pkg.manifest_path)) + "/",
  }));
  roots.sort((a, b) => b.dir.length - a.dir.length);
  const selected = new Set<string>();
  for (const file of files) {
    // A documentation, UI or tooling edit alongside a crate doesn't change
    // the Cargo graph. Unknown paths still select the whole workspace.
    if (
      /^(docs|site|web\/src|\.github\/workflows)\//.test(file) ||
      /^[^/]+\.md$/.test(file) ||
      /^scripts\/[^/]+\.ts$/.test(file)
    )
      continue;
    // These assets are included by Rust source outside their own directory.
    if (file === "web/public/manifest.json") {
      selected.add("roamgate-http");
      continue;
    }
    if (file.startsWith("server/claude-mod/")) {
      selected.add("roamgate-claude");
      continue;
    }
    const owner = roots.find(({ dir }) => file.startsWith(dir));
    // Shared inputs, deleted crates and changes to the graph need all tests.
    if (!owner || file.endsWith("/Cargo.toml")) return null;
    selected.add(owner.name);
  }
  if (!selected.size) return null;
  const users = new Map<string, Set<string>>();
  for (const pkg of workspace.packages) {
    for (const dep of pkg.dependencies) {
      if (!users.has(dep.name)) users.set(dep.name, new Set());
      users.get(dep.name)!.add(pkg.name);
    }
  }
  // Iterating a Set also visits new entries, once each, including in cycles.
  for (const name of selected) {
    for (const user of users.get(name) ?? []) selected.add(user);
  }
  selected.add("roamgate-parity");
  return [...selected].sort();
}

export function nextestArgs(crates: string[] | null, pullRequest: boolean) {
  const packages = crates
    ? crates.flatMap((name) => ["-p", name])
    : ["--workspace"];
  // Exclude the scenarios binary before test discovery on PRs. Listing its
  // tests alone can build a second copy of the server.
  const filter = ["not binary(=scenarios)"];
  if (!pullRequest) {
    filter.push(
      "test(=parity/scenarios/auth/pin-disabled.yaml)",
      "test(=parity/scenarios/auth/pin-login.yaml)",
      "test(=parity/scenarios/connections/resync.yaml)",
    );
  }
  return ["nextest", "run", "--locked", ...packages, "-E", filter.join(" or ")];
}

if (import.meta.main) {
  const pr = process.env.GITHUB_EVENT_NAME === "pull_request";
  let crates = null;
  if (pr) {
    const workspace = JSON.parse(
      execFileSync(
        "cargo",
        ["metadata", "--locked", "--format-version=1", "--no-deps"],
        { encoding: "utf8" },
      ),
    ) as Workspace;
    const files = execFileSync(
      "git",
      ["diff", "--no-renames", "--name-only", "-z", "HEAD^1", "HEAD"],
      { encoding: "utf8" },
    );
    crates = affectedCrates(workspace, files.split("\0").filter(Boolean));
  }
  const args = nextestArgs(crates, pr);
  console.log("cargo", ...args);
  execFileSync("cargo", args, { stdio: "inherit" });
}

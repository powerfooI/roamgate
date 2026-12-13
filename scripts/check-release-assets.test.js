import { describe, expect, test } from "bun:test";
import { readFile } from "node:fs/promises";
import { URL } from "node:url";
import {
  releaseAssetNames,
  verifyReleaseAssetNames,
} from "./check-release-assets.mjs";

describe("Roamgate release boundary", () => {
  const names = releaseAssetNames("0.7.0");

  test("publishes exactly the seven Roamgate targets and no legacy discovery paths", () => {
    expect(names).toHaveLength(35);
    expect(names).toContain("roamgate-linux-x64-musl.update.json");
    expect(names).toContain("roamgate-linux-x64.update.json");
    expect(names).toContain("roamgate-v0.7.0-windows-arm64.zip.sha256");
    expect(names).toContain("roamgate-windows-x64.zip");
    expect(names).not.toContain("roamgate-windows-x64.tar.xz");
    expect(names).toContain("roamgate-v0.7.0-linux-x64-musl.tar.xz");
    expect(() => verifyReleaseAssetNames(names, "0.7.0")).not.toThrow();
    for (const prefix of ["herdr-gui", "herdr-studio"]) {
      for (const suffix of [
        "linux-x64.update.json",
        "linux-x64.tar.xz",
        "linux-x64.tar.xz.sha256",
      ]) {
        expect(() =>
          verifyReleaseAssetNames([...names, `${prefix}-${suffix}`], "0.7.0"),
        ).toThrow("unexpected");
      }
      expect(() =>
        verifyReleaseAssetNames([...names, `install-${prefix}.sh`], "0.7.0"),
      ).toThrow("unexpected");
    }
  });

  test("rejects missing or wrong-version assets", () => {
    expect(() => verifyReleaseAssetNames(names.slice(1), "0.7.0")).toThrow(
      "missing",
    );
    expect(() => verifyReleaseAssetNames(names, "0.7.1")).toThrow("missing");
    expect(() => releaseAssetNames("../bad")).toThrow(
      "Invalid release version",
    );
  });

  test("checks alpha assets with their full tag version", () => {
    const alpha = "0.9.0-alpha.1";
    const alphaNames = releaseAssetNames(alpha);
    expect(alphaNames).toContain("roamgate-v0.9.0-alpha.1-linux-arm64.tar.xz");
    expect(() => verifyReleaseAssetNames(alphaNames, alpha)).not.toThrow();
    expect(() => verifyReleaseAssetNames(alphaNames, "0.9.0")).toThrow(
      "missing",
    );
    expect(() => releaseAssetNames("0.9.0-alpha.0")).toThrow(
      "Invalid release version",
    );
  });

  test("the publish workflow enforces the boundary and installs only Roamgate", async () => {
    const workflow = await readFile(
      new URL("../.github/workflows/release.yml", import.meta.url),
      "utf8",
    );
    const publish = workflow.slice(workflow.indexOf("  publish:"));
    expect(publish).toContain(
      'node scripts/check-release-assets.mjs "${RELEASE_TAG#v}"',
    );
    expect(publish).toContain("scripts/install-roamgate.sh");
    expect(publish).toContain("scripts/install-roamgate.ps1");
    expect(publish).toContain("dist/roamgate-*.zip.sha256");
    expect(publish).not.toContain("herdr-gui");
    expect(publish).toContain("options=(--prerelease --latest=false");
    expect(publish).toContain("options=(--latest --generate-notes)");
  });
});

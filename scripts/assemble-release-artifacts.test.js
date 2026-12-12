// scripts/assemble-release-artifacts.test.js
import { afterEach, describe, expect, test } from "bun:test";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  assembleReleaseArtifacts,
  expectedReleaseFilenames,
  verifyChecksums,
} from "./assemble-release-artifacts.js";
import { finalizeDebianPackage } from "./debian-package.js";

const temporaryDirectories = [];
const linuxPackaging = process.platform === "linux" ? test : test.skip;

afterEach(() => {
  for (const directory of temporaryDirectories.splice(0)) {
    rmSync(directory, { recursive: true, force: true });
  }
});

function temporaryDirectory() {
  const directory = mkdtempSync(join(tmpdir(), "unfocus-assembly-test-"));
  temporaryDirectories.push(directory);
  return directory;
}

function populateInventory(version) {
  const work = temporaryDirectory();
  const downloads = join(work, "downloads");
  const output = join(work, "output");
  mkdirSync(downloads, { recursive: true });

  for (const [index, name] of expectedReleaseFilenames(version).entries()) {
    const artifactDirectory = join(downloads, `artifact-${index}`);
    mkdirSync(artifactDirectory, { recursive: true });
    if (name.endsWith(".deb")) {
      const root = join(work, "debian-root");
      mkdirSync(join(root, "DEBIAN"), { recursive: true });
      mkdirSync(join(root, "usr", "bin"), { recursive: true });
      writeFileSync(
        join(root, "DEBIAN", "control"),
        `Package: unfocus\nVersion: ${version}\nArchitecture: amd64\nDepends: libgtk-3-0\nMaintainer: Unfocus\nDescription: fixture\n`,
      );
      writeFileSync(join(root, "usr", "bin", "unfocus"), "fixture\n");
      const packagePath = join(artifactDirectory, name);
      execFileSync("dpkg-deb", ["--build", "--root-owner-group", root, packagePath]);
      finalizeDebianPackage(packagePath, version);
    } else {
      writeFileSync(join(artifactDirectory, name), `${name}\n`);
    }
  }
  return { downloads, output, work };
}

describe("release artifact assembly", () => {
  linuxPackaging("requires the exact inventory and verifies generated checksums", () => {
    const version = "0.2.0-alpha.1";
    const { downloads, output } = populateInventory(version);
    const assembled = assembleReleaseArtifacts(downloads, output, version);
    expect(assembled).toEqual([...expectedReleaseFilenames(version), "SHA256SUMS"].sort());
    verifyChecksums(output, expectedReleaseFilenames(version));
    const checksumPath = join(output, "SHA256SUMS");
    const canonicalChecksums = readFileSync(checksumPath, "utf8");
    expect(canonicalChecksums).toContain(`  Unfocus_${version}_amd64.deb`);

    writeFileSync(checksumPath, `${canonicalChecksums.trimEnd().split("\n").reverse().join("\n")}\n`);
    expect(() => verifyChecksums(output, expectedReleaseFilenames(version))).toThrow("sorted canonical");
    writeFileSync(checksumPath, `${canonicalChecksums}\n`);
    expect(() => verifyChecksums(output, expectedReleaseFilenames(version))).toThrow("one trailing LF");
    writeFileSync(checksumPath, canonicalChecksums.replaceAll("\n", "\r\n"));
    expect(() => verifyChecksums(output, expectedReleaseFilenames(version))).toThrow("canonical size");
  });

  linuxPackaging("rejects unexpected files", () => {
    const version = "0.2.0-alpha.1";
    const { downloads, output } = populateInventory(version);
    writeFileSync(join(downloads, "unexpected.zip"), "unexpected\n");
    expect(() => assembleReleaseArtifacts(downloads, output, version)).toThrow("unexpected: unexpected.zip");
  });

  linuxPackaging("rejects missing files", () => {
    const version = "0.2.0-alpha.1";
    const { downloads, output } = populateInventory(version);
    const [missing] = expectedReleaseFilenames(version);
    rmSync(join(downloads, "artifact-0"), { recursive: true, force: true });
    expect(() => assembleReleaseArtifacts(downloads, output, version)).toThrow(`missing: ${missing}`);
  });

  linuxPackaging("rejects basename collisions from separate build jobs", () => {
    const version = "0.2.0-alpha.1";
    const { downloads, output } = populateInventory(version);
    const duplicateDirectory = join(downloads, "duplicate");
    mkdirSync(duplicateDirectory);
    writeFileSync(join(duplicateDirectory, "THIRD_PARTY_NOTICES.txt"), "duplicate\n");
    expect(() => assembleReleaseArtifacts(downloads, output, version)).toThrow(
      "two build jobs produced an asset named THIRD_PARTY_NOTICES.txt",
    );
  });
});

describe("release artifact collection", () => {
  const version = JSON.parse(readFileSync("package.json", "utf8")).version;

  function collect(output, paths) {
    return spawnSync("bun", ["run", "scripts/collect-release-artifacts.js", output], {
      encoding: "utf8",
      env: { ...process.env, TAURI_ARTIFACT_PATHS: JSON.stringify(paths) },
    });
  }

  test("validates every entry before copying the first installer", () => {
    const work = temporaryDirectory();
    const bundle = join(work, "bundle", "msi");
    mkdirSync(bundle, { recursive: true });
    const msi = join(bundle, `Unfocus_${version}_x64_en-US.msi`);
    const zip = join(bundle, "unexpected.zip");
    const empty = join(bundle, `Unfocus_${version}_x64-setup.exe`);
    const output = join(work, "output");
    writeFileSync(msi, "installer");
    writeFileSync(zip, "archive");
    writeFileSync(empty, "");

    for (const invalid of [zip, null, "", 123, empty, join(bundle, "missing.dmg"), msi]) {
      const result = collect(output, [msi, invalid]);
      expect(result.status).toBe(1);
      expect(existsSync(output) ? readdirSync(output) : []).toEqual([]);
    }
  });

  test("recognizes the macOS app directory and stages only the DMG", () => {
    const work = temporaryDirectory();
    const app = join(work, "bundle", "macos", "Unfocus.app");
    const dmg = join(work, "bundle", "dmg");
    const output = join(work, "output");
    const filename = `Unfocus_${version}_x64.dmg`;
    mkdirSync(app, { recursive: true });
    mkdirSync(dmg, { recursive: true });
    writeFileSync(join(dmg, filename), "disk image");
    expect(collect(output, [app]).status).toBe(1);
    expect(collect(output, [app, join(dmg, filename)]).status).toBe(0);
    expect(readdirSync(output)).toEqual([filename]);
  });
});

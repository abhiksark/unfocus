// scripts/collect-release-artifacts.js
import { constants, copyFileSync, lstatSync, mkdirSync, readFileSync } from "node:fs";
import { basename, dirname, isAbsolute, resolve } from "node:path";
import { expectedReleaseFilenames } from "./assemble-release-artifacts.js";
import { finalizeDebianPackage } from "./debian-package.js";
import { resolveArtifactPaths } from "./verify-macos-bundle-signature.js";

const outputDirectory = resolve(process.argv[2] ?? "release-artifacts");
const artifactPaths = resolveArtifactPaths(process.env.TAURI_ARTIFACT_PATHS);
const canonicalVersion = JSON.parse(readFileSync(resolve("package.json"), "utf8")).version;
const bundles = new Set(expectedReleaseFilenames(canonicalVersion).filter((name) =>
  /\.(AppImage|deb|dmg|exe|msi|rpm)$/.test(name)
));
const seen = new Set();
const artifacts = [];

for (const path of artifactPaths) {
  const source = resolve(path);
  const filename = basename(source);
  const parent = dirname(source);
  if (!isAbsolute(path) || basename(dirname(parent)) !== "bundle") {
    throw new Error(`expected an absolute Tauri bundle path: ${path}`);
  }
  if (seen.has(filename)) throw new Error(`duplicate release artifact name: ${filename}`);
  seen.add(filename);
  const stat = lstatSync(source);
  // The macOS verification step checks this directory before DMG collection.
  if (filename === "Unfocus.app" && basename(parent) === "macos" && stat.isDirectory()) continue;
  if (!bundles.has(filename)) throw new Error(`unexpected release artifact: ${filename}`);
  if (!stat.isFile() || stat.size <= 0) throw new Error(`expected a nonempty release file: ${source}`);
  if (lstatSync(resolve(outputDirectory, filename), { throwIfNoEntry: false })) {
    throw new Error(`release artifact destination already exists: ${filename}`);
  }
  artifacts.push({ filename, source });
}

if (artifacts.length === 0) throw new Error("Tauri did not report any distributable bundle artifacts");
mkdirSync(outputDirectory, { recursive: true });
for (const { filename, source } of artifacts) {
  if (filename.endsWith(".deb")) finalizeDebianPackage(source, canonicalVersion);
  copyFileSync(source, resolve(outputDirectory, filename), constants.COPYFILE_EXCL);
  console.log(`collected ${filename}`);
}

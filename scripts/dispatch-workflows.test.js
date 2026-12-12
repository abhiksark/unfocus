// scripts/dispatch-workflows.test.js
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");

function workflow(name) {
  return readFileSync(join(root, ".github", "workflows", name), "utf8");
}

function occurrences(contents, value) {
  return contents.split(value).length - 1;
}

function checkDispatchSteps(contents, expected) {
  const steps = Object.values(Bun.YAML.parse(contents).jobs)
    .flatMap((job) => job.steps)
    .filter((step) => step.run?.includes("gh api --method POST"));
  expect(steps).toHaveLength(expected);
  const stubs = `
    git() {
      case "$*" in
        "fetch --no-tags origin +refs/tags/$TAG_NAME:refs/tags/$TAG_NAME") fetched=$REMOTE_COMMIT ;;
        "rev-parse --verify $TAG_NAME^{commit}") echo "$fetched" ;;
        *) return 1 ;;
      esac
    }
    jq() { echo '{}'; }
    gh() { read -r payload; echo dispatched; }
  `;
  for (const step of steps) {
    expect(step.env.TAG_NAME).toBe("${{ steps.release.outputs.tag_name }}");
    expect(step.env.TARGET_COMMIT).toBe("${{ steps.release.outputs.target_commit }}");
    for (const moved of [false, true]) {
      const result = Bun.spawnSync([Bun.which("bash"), "--noprofile", "--norc", "-c", stubs + step.run], {
        env: {
          PATH: "/no-external-commands",
          GH_TOKEN: "fixture",
          GITHUB_REPOSITORY: "fixture/unfocus",
          RELEASE_ID: "42",
          TAG_NAME: "v1.0.0",
          TARGET_COMMIT: "a".repeat(40),
          REMOTE_COMMIT: (moved ? "b" : "a").repeat(40),
        },
      });
      expect(result.stdout.toString().trim()).toBe(moved ? "" : "dispatched");
      expect(result.exitCode).toBe(moved ? 1 : 0);
      if (moved) expect(result.stderr.toString()).toContain("moved after release validation");
    }
  }
}

describe("release dispatch workflow immutability", () => {
  for (const [channel, expected] of [["alpha", 1], ["beta", 1], ["stable", 1]]) {
    test(`binds the APT ${channel} tag to the release target commit and rechecks it before dispatch`, () => {
      const contents = workflow(`apt-${channel}-dispatch.yml`);

      expect(contents).toContain(`event_type: "unfocus-${channel}-published"`);
      const pattern = channel === "stable"
        ? "TAG_PATTERN='^v(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)$'"
        : `TAG_PATTERN='^v(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)-${channel}\\.(0|[1-9][0-9]*)$'`;
      expect(contents).toContain(pattern);
      if (channel === "stable") {
        expect(contents).toContain('PRERELEASE" != false');
        expect(contents).toContain('IMMUTABLE" != true');
      }
      expect(occurrences(contents, "TARGET_COMMITISH=$(jq -r '.target_commitish // empty' <<<\"$RELEASE\")")).toBe(expected);
      expect(occurrences(contents, "Release target_commitish must be an exact lowercase commit SHA.")).toBe(expected);
      expect(occurrences(contents, "[ \"$TAG_COMMIT\" = \"$TARGET_COMMIT\" ] || {")).toBe(2);
      expect(contents).toContain("$TAG does not point to the release target commit.");
      expect(contents).toContain("echo \"target_commit=$TARGET_COMMIT\"");
      checkDispatchSteps(contents, expected);
    });
  }

  for (const [channel, expected] of [["alpha", 2], ["beta", 2], ["stable", 2]]) {
    test(`binds both Homebrew ${channel} paths to the release target commit and rechecks before each dispatch`, () => {
      const contents = workflow(`homebrew-${channel}-dispatch.yml`);

      expect(contents).toContain(`types: [unfocus-homebrew-${channel}-published]`);
      expect(contents).toContain(`event_type: "unfocus-homebrew-${channel}-published"`);
      expect(contents).toContain(`event_type: "unfocus-${channel}-published"`);
      if (channel === "stable") {
        expect(contents).toContain('PRERELEASE" != false');
        expect(contents).toContain('IMMUTABLE" != true');
      }
      expect(occurrences(contents, "TARGET_COMMITISH=$(jq -r '.target_commitish // empty'")).toBe(expected);
      expect(occurrences(contents, "Release target_commitish must be an exact lowercase commit SHA.")).toBe(expected);
      expect(occurrences(contents, "[ \"$TAG_COMMIT\" = \"$TARGET_COMMIT\" ] || {")).toBe(4);
      expect(occurrences(contents, "echo \"target_commit=$TARGET_COMMIT\"")).toBe(expected);
      checkDispatchSteps(contents, expected);
    });
  }
});

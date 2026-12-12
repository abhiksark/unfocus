// scripts/audit.test.js
import { describe, expect, test } from "bun:test";

const bunReport = {
  cookie: [{ url: "https://github.com/advisories/GHSA-pxg6-pf52-xh8x", severity: "low" }]
};
const finding = { advisory: { id: "RUSTSEC-2024-0429" }, package: { name: "glib" } };
const rustReport = { vulnerabilities: { found: true, count: 1, list: [finding] }, warnings: {} };
const noVulnerabilities = { found: false, count: 0, list: [] };

// The wrappers can exit the process. Isolate each run and never invoke a real audit.
function runAudit(tool, report, exitCode, signalCode, allowed = true) {
  const result = Bun.spawnSync([process.execPath, "-e", `
    import { spyOn } from "bun:test";
    import * as policy from "./check-dependency-exceptions.js";
    spyOn(policy, "loadDependencyExceptions").mockReturnValue(${allowed} ? [
      { ecosystem: "javascript", id: "GHSA-pxg6-pf52-xh8x" },
      { ecosystem: "rust", id: "RUSTSEC-2024-0429" }
    ] : []);
    spyOn(Bun, "spawnSync").mockReturnValue({
      exitCode: ${exitCode}, signalCode: ${JSON.stringify(signalCode)},
      stdout: Buffer.from(${JSON.stringify(JSON.stringify(report))}), stderr: Buffer.alloc(0)
    });
    await import("./audit-${tool}.js");
  `], { cwd: import.meta.dir });
  return { code: result.exitCode, output: result.stdout.toString() + result.stderr.toString() };
}

describe("dependency audit process results", () => {
  test("empty reports require a successful exit, and unapproved findings fail", () => {
    for (const [tool, clean, flagged] of [
      ["bun", {}, bunReport],
      ["rust", { vulnerabilities: noVulnerabilities, warnings: { unmaintained: [finding] } }, rustReport]
    ]) {
      expect(runAudit(tool, clean, 0, null, false).code).toBe(0);
      expect(runAudit(tool, clean, 1, null, false).code).toBe(1);
      expect(runAudit(tool, flagged, 1, null, false).code).toBe(1);
    }
  });

  test("Bun rejects malformed package entries alongside an allowed advisory", () => {
    for (const entries of [[], null, [null], [{ url: 1 }]]) {
      expect(runAudit("bun", { ...bunReport, other: entries }, 1).code).toBe(1);
    }
  });

  test("rejects yanked crates and malformed warnings independently of advisory exceptions", () => {
    for (const warnings of [
      { yanked: [{ package: { name: "removed" } }] },
      { unmaintained: [{}] },
      { unsound: {} }
    ]) {
      const report = { vulnerabilities: noVulnerabilities, warnings };
      expect(runAudit("rust", report, 0, null, false).code).toBe(1);
    }
  });

  for (const [tool, report] of [["bun", bunReport], ["rust", rustReport]]) {
    test(`${tool} accepts an exact exception only for a matching findings exit`, () => {
      expect(runAudit(tool, report, 1).code).toBe(0);
      for (const [exit, signal] of [[2], [1, "SIGTERM"], [0]]) {
        const result = runAudit(tool, report, exit, signal);
        expect(result.code).toBe(1);
        expect(result.output).not.toContain("audit passed");
      }
    });
  }

  test("Rust accepts allowed warning-only reports with a successful exit", () => {
    const report = { vulnerabilities: noVulnerabilities, warnings: { unsound: [finding] } };
    expect(runAudit("rust", report, 0).code).toBe(0);
    expect(runAudit("rust", report, 1).code).toBe(1);
  });

  test("Rust rejects contradictory or incomplete vulnerability summaries", () => {
    for (const vulnerabilities of [
      { ...rustReport.vulnerabilities, count: 0 },
      { ...rustReport.vulnerabilities, found: false },
      { found: true, count: 1, list: [] },
      { list: [finding] }
    ]) {
      const result = runAudit("rust", { vulnerabilities, warnings: { unsound: [finding] } }, 1);
      expect(result.code).toBe(1);
      expect(result.output).toContain("inconsistent vulnerability summary");
    }
  });
});

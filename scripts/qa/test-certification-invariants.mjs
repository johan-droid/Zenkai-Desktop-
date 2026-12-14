#!/usr/bin/env node
/**
 * Negative & positive tests for ZD-QA Certification Invariants (A-F).
 */
import assert from "node:assert/strict";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { buildCertificationReport, validateCertificationReport } from "./generate-release-certification.mjs";

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const clone = (x) => JSON.parse(JSON.stringify(x));

// 0. Baseline valid report passes
const base = buildCertificationReport(rootDir);
assert.deepEqual(validateCertificationReport(base, rootDir), [], "Valid baseline report should pass");

// 1. Invariant A: Reject stale commitSha on a PASS check
{
  const c = clone(base);
  c.checks[0].commitSha = "0000000000000000000000000000000000000000";
  const errs = validateCertificationReport(c, rootDir);
  assert.ok(errs.some((e) => e.includes("Invariant A")), "Should reject stale commitSha");
}

// 2. Invariant B: Reject 15s endurance sample claiming 30m PASS
{
  const c = clone(base);
  const end = c.checks.find((x) => x.testName === "endurance-full-30m-2h-6h-profiles");
  end.status = "PASS";
  end.durationSec = 15;
  end.enduranceReportPath = "qa/reports/endurance-30m-4k-anime4k-15s.json";
  const errs = validateCertificationReport(c, rootDir);
  assert.ok(errs.some((e) => e.includes("Invariant B")), "Should reject 15s sample for 30m requirement");
}

// 3. Invariant C: Reject Windows certification PASS with only YAML/script evidence
{
  const c = clone(base);
  const win = c.checks.find((x) => x.testName === "windows-runtime-certification");
  win.status = "PASS";
  const errs = validateCertificationReport(c, rootDir);
  assert.ok(errs.some((e) => e.includes("Invariant C")), "Should reject Windows PASS without runtime logs");
}

// 4. Invariant D: Reject production signing PASS when artifactHashes contain -devtrust
{
  const c = clone(base);
  const sign = c.checks.find((x) => x.testName === "production-signed-artifacts-and-e2e-updater");
  sign.status = "PASS";
  sign.artifactHashes = { "Zenkai-Desktop-1.1.1-x86_64-devtrust.AppImage": "abc" };
  const errs = validateCertificationReport(c, rootDir);
  assert.ok(errs.some((e) => e.includes("Invariant D")), "Should reject -devtrust for production signing");
}

// 5. Invariant E: Reject missing evidencePath and tampered artifact SHA-256
{
  const c = clone(base);
  c.checks[0].evidencePaths.push("nonexistent/missing-evidence.log");
  c.artifactHashes["Zenkai-Desktop-1.1.1-x86_64-devtrust.AppImage"] = "f".repeat(64);
  const errs = validateCertificationReport(c, rootDir);
  assert.ok(errs.some((e) => e.includes("non-existent evidencePath")), "Should reject missing evidencePath");
  assert.ok(errs.some((e) => e.includes("SHA-256 mismatch")), "Should reject tampered SHA-256");
}

// 6. Invariant E/F: Reject verdict RELEASE READY while mandatory gates are NOT_TESTED/BLOCKED
{
  const c = clone(base);
  c.verdict = "RELEASE READY";
  const errs = validateCertificationReport(c, rootDir);
  assert.ok(errs.some((e) => e.includes("RELEASE READY")), "Should reject premature RELEASE READY verdict");
}

console.log("ALL_6_NEGATIVE_INVARIANT_TESTS_PASSED");

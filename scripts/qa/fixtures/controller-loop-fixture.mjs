#!/usr/bin/env node
/**
 * Isolated test fixture for ZD-QA Autonomous Controller validation.
 * Contains a deliberate assertion defect (expected 200, actual 503) when
 * FIXTURE_REPAIRED !== "1" (or when run in a fresh temp copy before repair).
 */
import assert from "node:assert/strict";

const mode = process.argv[2] || "targeted";

if (mode === "targeted") {
  // Deliberate defect: simulated health endpoint status mismatch until repaired
  const status = 503; // DEFECT_MARKER: should be 200
  assert.equal(status, 200, "Expected health status 200, got 503");
  console.log("TARGETED_REGRESSION_OK");
} else if (mode === "related") {
  // Related invariant check that must continue passing after repair
  const payload = { ok: true, version: "1.1.1" };
  assert.equal(payload.ok, true);
  console.log("RELATED_TESTS_OK");
} else if (mode === "unexplained") {
  // Unexplained non-deterministic/unknown failure to verify controller escalates without auto-repair
  throw new Error("UNEXPLAINED_HW_FAULT: opaque external state");
}

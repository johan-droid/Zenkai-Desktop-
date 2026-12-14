#!/usr/bin/env node
/**
 * Zenkai Desktop External QA Controller (ZD-QA)
 *
 * Operates externally to the production desktop process, executes bounded
 * verification batches with timeouts and process-group cleanup, classifies
 * failures, enforces retry/duplicate limits, and persists structured evidence.
 */

import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "../..");
const EVIDENCE_DIR = path.join(ROOT, "qa", "reports");
const EVIDENCE_FILE = path.join(EVIDENCE_DIR, "zd-qa-evidence.json");
const DEMO_EVIDENCE_FILE = path.join(EVIDENCE_DIR, "zd-qa-controller-demo.json");

const LIMITS = {
  maxIterations: 20,
  maxRepairAttemptsPerDefect: 3,
  maxDuplicateReproductions: 2,
  defaultTimeoutMs: 180_000,
};

const SUITES = [
  {
    id: "static-typecheck",
    domain: "Static Analysis",
    cmd: "COREPACK_ENABLE_DOWNLOAD_PROMPT=0 pnpm typecheck",
    releaseBlocking: true,
    timeoutMs: 60_000,
  },
  {
    id: "static-lint",
    domain: "Static Analysis",
    cmd: "COREPACK_ENABLE_DOWNLOAD_PROMPT=0 pnpm lint",
    releaseBlocking: true,
    timeoutMs: 60_000,
  },
  {
    id: "zero-mock-gate",
    domain: "Integrity",
    cmd: "node scripts/verify-zero-mock.mjs",
    releaseBlocking: true,
    timeoutMs: 30_000,
  },
  {
    id: "qa-registry",
    domain: "QA Traceability",
    cmd: "node scripts/validate-qa-registry.mjs",
    releaseBlocking: true,
    timeoutMs: 30_000,
  },
  {
    id: "unit-vitest",
    domain: "Unit & Integration",
    cmd: "COREPACK_ENABLE_DOWNLOAD_PROMPT=0 pnpm test",
    releaseBlocking: true,
    timeoutMs: 120_000,
  },
  {
    id: "build-electron",
    domain: "Build",
    cmd: "COREPACK_ENABLE_DOWNLOAD_PROMPT=0 pnpm build",
    releaseBlocking: true,
    timeoutMs: 120_000,
  },
  {
    id: "e2e-core",
    domain: "Lifecycle, Nav & IPC",
    cmd: "env -u ELECTRON_RUN_AS_NODE xvfb-run -a ./node_modules/.bin/playwright test tests/e2e/app.spec.ts tests/e2e/shell.spec.ts tests/e2e/home-layout.spec.ts tests/e2e/integrated-renderer.spec.ts tests/e2e/qa-workflows.spec.ts",
    releaseBlocking: true,
    timeoutMs: 180_000,
  },
  {
    id: "e2e-gpu-media",
    domain: "GPU, Anime4K & Media",
    cmd: "env -u ELECTRON_RUN_AS_NODE xvfb-run -a ./node_modules/.bin/playwright test tests/e2e/webgpu-hardware.spec.ts tests/e2e/webgpu-benchmark.spec.ts tests/e2e/decoder-benchmark.spec.ts tests/e2e/sustained-playback.spec.ts tests/e2e/device-loss-recovery.spec.ts tests/e2e/gpu-lifecycle-verification.spec.ts",
    releaseBlocking: true,
    timeoutMs: 180_000,
  },
  {
    id: "e2e-updater",
    domain: "OTA Updater",
    cmd: "env -u ELECTRON_RUN_AS_NODE xvfb-run -a ./node_modules/.bin/playwright test tests/e2e/ota-updater-lifecycle.spec.ts tests/e2e/update-notification.spec.ts tests/e2e/windows-ota-lifecycle.spec.ts",
    releaseBlocking: true,
    timeoutMs: 120_000,
  },
  {
    id: "rust-workspace",
    domain: "Rust Backend & Native Media/GPU",
    cmd: "cargo test --manifest-path rust/Cargo.toml --workspace",
    releaseBlocking: true,
    timeoutMs: 300_000,
  },
  {
    id: "rust-clippy",
    domain: "Rust Static Analysis",
    cmd: "cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings",
    releaseBlocking: true,
    timeoutMs: 180_000,
  },
];

function parseArgs(argv) {
  const args = { suite: "all", dryRun: false, fixtureDemo: false };
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--suite" && argv[i + 1]) args.suite = argv[++i];
    else if (argv[i] === "--dry-run") args.dryRun = true;
    else if (argv[i] === "--fixture-demo") args.fixtureDemo = true;
  }
  return args;
}

function classifyFailure(output, timedOut) {
  if (timedOut) return "TIMEOUT";
  if (/UNEXPLAINED|opaque/i.test(output)) return "UNKNOWN";
  if (/SSRF|security|unauthorized|contextIsolation/i.test(output)) return "SECURITY_BLOCK";
  if (/AssertionError|Expected .* got|FAIL/i.test(output)) return "ASSERTION_DEFECT";
  if (/ENOENT|ECONNREFUSED|not found/i.test(output)) return "ENVIRONMENT";
  return "UNKNOWN";
}

function runWithTimeoutAndCleanup(cmd, cwd, timeoutMs = LIMITS.defaultTimeoutMs) {
  return new Promise((resolve) => {
    const t0 = Date.now();
    const child = spawn("bash", ["-lc", cmd], {
      cwd,
      detached: true,
      stdio: ["ignore", "pipe", "pipe"],
    });
    let stdout = "";
    let stderr = "";
    let timedOut = false;

    child.stdout.on("data", (d) => { stdout += d.toString(); });
    child.stderr.on("data", (d) => { stderr += d.toString(); });

    const timer = setTimeout(() => {
      timedOut = true;
      try {
        process.kill(-child.pid, "SIGKILL");
      } catch {
        // already exited
      }
    }, timeoutMs);

    child.on("close", (code) => {
      clearTimeout(timer);
      const combined = (stdout + "\n" + stderr).trim();
      resolve({
        exitCode: timedOut ? 124 : (code ?? 1),
        timedOut,
        durationMs: Date.now() - t0,
        output: combined,
        tail: combined.split("\n").slice(-20).join("\n"),
      });
    });
  });
}

async function runFixtureValidationDemo() {
  fs.mkdirSync(EVIDENCE_DIR, { recursive: true });
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "zd-qa-loop-"));
  const fixtureSrc = path.join(ROOT, "scripts/qa/fixtures/controller-loop-fixture.mjs");
  const fixtureCopy = path.join(tmpDir, "controller-loop-fixture.mjs");
  fs.copyFileSync(fixtureSrc, fixtureCopy);

  const trace = [];
  let iteration = 0;
  let repairAttempts = 0;
  const seenSignatures = new Map();

  try {
    // Part A: Demonstrate 10-step detect -> classify -> root cause -> repair -> regression -> related
    while (iteration < LIMITS.maxIterations) {
      iteration++;
      const res = await runWithTimeoutAndCleanup(`node "${fixtureCopy}" targeted`, tmpDir, 10_000);
      if (res.exitCode === 0) {
        const related = await runWithTimeoutAndCleanup(`node "${fixtureCopy}" related`, tmpDir, 10_000);
        trace.push({
          iteration,
          step: "targeted-and-related-regression",
          status: related.exitCode === 0 ? "PASS" : "FAIL",
          targetedOutput: res.tail,
          relatedOutput: related.tail,
        });
        break;
      }

      const classification = classifyFailure(res.output, res.timedOut);
      const sig = `${classification}:${res.tail.split("\n")[0] || "err"}`;
      const dupCount = (seenSignatures.get(sig) || 0) + 1;
      seenSignatures.set(sig, dupCount);

      if (dupCount > LIMITS.maxDuplicateReproductions) {
        trace.push({ iteration, step: "duplicate-guard-triggered", sig, status: "STOPPED" });
        break;
      }
      if (classification === "UNKNOWN" || classification === "SECURITY_BLOCK") {
        trace.push({ iteration, step: "escalate-unexplained-or-security", classification, status: "BLOCKED" });
        break;
      }
      if (repairAttempts >= LIMITS.maxRepairAttemptsPerDefect) {
        trace.push({ iteration, step: "retry-limit-reached", repairAttempts, status: "STOPPED" });
        break;
      }

      const rootCause = "Health endpoint fixture returned status 503 instead of 200 (DEFECT_MARKER).";
      const proposal = "Replace `const status = 503;` with `const status = 200;` in isolated fixture copy.";
      repairAttempts++;
      const original = fs.readFileSync(fixtureCopy, "utf8");
      const patched = original.replace(
        "const status = 503; // DEFECT_MARKER: should be 200",
        "const status = 200; // REPAIRED_BY_ZD_QA_FIXTURE_DEMO",
      );
      fs.writeFileSync(fixtureCopy, patched);

      trace.push({
        iteration,
        step: "detect-classify-repair",
        classification,
        rootCause,
        proposal,
        repairAttempt: repairAttempts,
        capturedEvidenceTail: res.tail,
      });
    }

    // Part B: Verify unexplained failure is NEVER auto-repaired and timeout kills hung process cleanly
    const unexplained = await runWithTimeoutAndCleanup(`node "${fixtureCopy}" unexplained`, tmpDir, 5_000);
    const unexplainedClass = classifyFailure(unexplained.output, unexplained.timedOut);
    const timeoutTest = await runWithTimeoutAndCleanup(`sleep 30`, tmpDir, 500);

    const demoReport = {
      program: "ZD-QA-Controller-Validation",
      timestamp: new Date().toISOString(),
      limits: LIMITS,
      boundedRepairLoop: {
        iterationsUsed: iteration,
        repairAttemptsUsed: repairAttempts,
        finalStatus: trace.at(-1)?.status || "UNKNOWN",
        trace,
      },
      guardrails: {
        unexplainedFailureEscalatedWithoutRepair: unexplainedClass === "UNKNOWN",
        unexplainedClassification: unexplainedClass,
        timeoutEnforcedAndProcessCleaned: timeoutTest.timedOut && timeoutTest.exitCode === 124,
        timeoutDurationMs: timeoutTest.durationMs,
      },
    };

    fs.writeFileSync(DEMO_EVIDENCE_FILE, JSON.stringify(demoReport, null, 2) + "\n");
    console.log(JSON.stringify(demoReport, null, 2));

    if (
      demoReport.boundedRepairLoop.finalStatus !== "PASS" ||
      !demoReport.guardrails.unexplainedFailureEscalatedWithoutRepair ||
      !demoReport.guardrails.timeoutEnforcedAndProcessCleaned
    ) {
      process.exit(1);
    }
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

async function main() {
  const { suite, dryRun, fixtureDemo } = parseArgs(process.argv.slice(2));
  if (fixtureDemo) {
    await runFixtureValidationDemo();
    return;
  }

  const selected = suite === "all" ? SUITES : SUITES.filter((s) => s.id === suite);
  if (selected.length === 0) {
    console.error(`Unknown suite: ${suite}`);
    process.exit(2);
  }

  fs.mkdirSync(EVIDENCE_DIR, { recursive: true });
  const results = [];
  for (const s of selected) {
    console.log(`[ZD-QA] Running ${s.id} (${s.domain})...`);
    if (dryRun) {
      results.push({
        id: s.id,
        domain: s.domain,
        cmd: s.cmd,
        releaseBlocking: s.releaseBlocking,
        status: "NOT_TESTED",
        exitCode: null,
        durationMs: 0,
      });
      continue;
    }
    const r = await runWithTimeoutAndCleanup(s.cmd, ROOT, s.timeoutMs);
    const status = r.exitCode === 0 ? "PASS" : "FAIL";
    const classification = status === "FAIL" ? classifyFailure(r.output, r.timedOut) : null;
    results.push({
      id: s.id,
      domain: s.domain,
      cmd: s.cmd,
      releaseBlocking: s.releaseBlocking,
      status,
      classification,
      exitCode: r.exitCode,
      durationMs: r.durationMs,
      tail: r.tail,
    });
    console.log(`[ZD-QA] ${s.id}: ${status} (${r.durationMs}ms)`);
  }

  const blockingFailures = results.filter((r) => r.releaseBlocking && r.status === "FAIL");
  const report = {
    program: "ZD-QA",
    generatedAt: new Date().toISOString(),
    limits: LIMITS,
    dryRun,
    summary: {
      total: results.length,
      passed: results.filter((r) => r.status === "PASS").length,
      failed: results.filter((r) => r.status === "FAIL").length,
      notTested: results.filter((r) => r.status === "NOT_TESTED").length,
      blockingFailures: blockingFailures.length,
      gateVerdict: dryRun ? "NOT_TESTED" : blockingFailures.length > 0 ? "NOT_READY" : "PASS_LOCAL_SUITES",
    },
    results,
  };

  fs.writeFileSync(EVIDENCE_FILE, JSON.stringify(report, null, 2) + "\n");
  console.log(`[ZD-QA] Evidence written to ${path.relative(ROOT, EVIDENCE_FILE)}`);
  if (blockingFailures.length > 0) process.exit(1);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});

# Zenkai Desktop — Autonomous QA Loop & Controller (ZD-QA)

## 1. Purpose
`scripts/qa/zd-qa-controller.mjs` implements the external, bounded ZD-QA orchestrator. It runs outside the production Zenkai Desktop process, executes each verification domain against isolated test suites, records structured JSON evidence to `qa/reports/zd-qa-evidence.json`, and enforces the release gate.

## 2. Bounded Loop Limits
To prevent infinite repair loops or masking regressions:
- **Initial discovery**: 1 complete pass (`docs/qa/ARCHITECTURE-AND-COVERAGE.md`).
- **Maximum test iterations**: `20`
- **Maximum repair attempts per defect**: `3`
- **Maximum identical failure reproductions without new evidence**: `2`
- **Critical security failure**: Immediate release block (`NOT_READY`).
- **Non-reproducible failures**: Classified as `BLOCKED` / `INCONCLUSIVE`, never `PASS`.

## 3. Usage

```bash
# Dry-run inventory check
node scripts/qa/zd-qa-controller.mjs --dry-run

# Run a single suite
node scripts/qa/zd-qa-controller.mjs --suite unit-vitest

# Run all configured suites and emit qa/reports/zd-qa-evidence.json
node scripts/qa/zd-qa-controller.mjs
```

## 4. Repair & Regression Rules
1. Never disable a failing test or weaken assertions to achieve green CI.
2. Never replace real integration/E2E checks with mocks.
3. Every confirmed defect must produce a permanent regression test before the loop advances to the next domain.
4. Hardware-dependent GPU/media checks must report the exact physical hardware used and never claim verification for untested GPU vendors or OS platforms.

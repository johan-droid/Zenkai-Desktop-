# Rust 2.0 Migration Documentation Index

This directory tracks the migration from Electron (`src/main/`, `src/preload/`) to the 5-crate Rust-native desktop runtime (`rust/crates/*`).

---

## Authoritative Current Documents

Use these documents for the current architecture, qualification status, and exit gates:

| Document | Role |
|---|---|
| [RUST_RC_BASELINE_CHECKLIST.md](RUST_RC_BASELINE_CHECKLIST.md) | M8-B CI qualification record (`905eacce`, 11/11 PASS), platform test-count reconciliation, and pending M8-C physical Linux qualification checklist |
| [ELECTRON_MIGRATION_RC_POLICY.md](ELECTRON_MIGRATION_RC_POLICY.md) | Explicit RC decision deferring automatic Electron→Rust migration, exact key matrix, and Electron profile preservation guarantee |
| [RUST_MIGRATION_STATUS.md](RUST_MIGRATION_STATUS.md) | Chronological milestone status table (M0–M9) |
| [RUST_PLATFORM_SUPPORT_SCOPE.md](RUST_PLATFORM_SUPPORT_SCOPE.md) | Tiered OS support scope (Linux Tier 1, Windows Preview, macOS Deferred) and Essential/Important/Optional matrix |
| [RUST_FEATURE_PARITY_MATRIX.md](RUST_FEATURE_PARITY_MATRIX.md) | Current React ↔ Rust `window.zenkai` and subsystem parity matrix |
| [RUST_CROSS_PLATFORM_QUALIFICATION.md](RUST_CROSS_PLATFORM_QUALIFICATION.md) | Cross-platform compilation, packaging, and IPC contract qualification record |
| [RUST_MIGRATION_RISK_REGISTER.md](RUST_MIGRATION_RISK_REGISTER.md) | Open migration risks and mitigations |

---

## Historical & Superseded Snapshots (Preserved for Audit Trail)

Do **not** treat these files as the current state of `main`; they capture earlier milestones (including the superseded Iced `0.13.1` PoC and pre-PR #17 `1a4afbe` audits):

- [FEATURE_PARITY_MATRIX.md](FEATURE_PARITY_MATRIX.md) — Superseded Phase 7 Iced UI parity matrix (replaced by `RUST_FEATURE_PARITY_MATRIX.md`)
- [RUST_DEPENDENCY_INVENTORY.md](RUST_DEPENDENCY_INVENTORY.md) — Point-in-time dependency snapshot at `1a4afbe`
- [RUST_MIGRATION_MASTER_PLAN.md](RUST_MIGRATION_MASTER_PLAN.md) — Original M0–M9 plan
- [RUST_IPC_MIGRATION_MAP.md](RUST_IPC_MIGRATION_MAP.md) — Initial IPC mapping snapshot
- [RUST_PRODUCTION_INTEGRATION_AUDIT.md](RUST_PRODUCTION_INTEGRATION_AUDIT.md) — M7.5 integration audit
- [RUST_NATIVE_PLATFORM_INTEGRATION_AUDIT.md](RUST_NATIVE_PLATFORM_INTEGRATION_AUDIT.md) — M7.6 native platform audit
- [RUST_NATIVE_BACKEND_COMPLETION_AUDIT.md](RUST_NATIVE_BACKEND_COMPLETION_AUDIT.md) — M7.7 native backend audit
- [RUST_FINAL_PRE_M8_AUDIT.md](RUST_FINAL_PRE_M8_AUDIT.md) — M7.8 pre-M8 audit (NO-GO findings resolved in M7.9A+)
- [RUST_IPC_AND_WINDOWS_QUALIFICATION.md](RUST_IPC_AND_WINDOWS_QUALIFICATION.md) — M7.9D IPC closure & baseline Windows CI note
- [RUST_MIGRATION_FINAL_REPORT.md](RUST_MIGRATION_FINAL_REPORT.md) — Pre-PR #17 (`1a4afbe`) M0–M9 summary (superseded by `RUST_RC_BASELINE_CHECKLIST.md` for M8-B CI results)

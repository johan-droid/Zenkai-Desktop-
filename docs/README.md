# Zenkai Desktop — Engineering Documentation Hub

Welcome to the central technical documentation repository for **Zenkai Desktop** (Zenkai 2 dual-runtime architecture: Rust-native desktop runtime + preserved Electron shell).

---

## Documentation Sitemap

```text
docs/
├── architecture/          # System topology, Electron & Rust architecture, data flow
├── migration/             # Rust 2.0 migration index, M8-B CI checklist, parity & risks
├── gpu/                   # Universal GPU acceleration & hardware decoding architecture
├── development/           # Developer environment setup, commands, testing, and debugging
├── releases/              # Release engineering, signing ceremony, packaging specs
├── operations/            # Update infrastructure operations and incident response
├── decisions/             # Architecture Decision Records (ADRs 0001–0006)
├── audit/                 # Rust deep audits and upstream security reviews
├── audits/                # Historical product baseline audit
├── qa/                    # QA reports, host verification evidence, and matrices
├── reports/               # Preserved Phase 7–9.3 historical acceptance reports
├── repository/            # Cleanup inventories, health audits, and repository status
├── security/              # Security qualification and remediation records
├── upstream/              # Upstream sync manifest and parity reports
├── vision/                # Zenkai Vision enhancement gate reports
└── archive/               # Archived historical screenshots and artifacts
```

---

## 1. System Architecture

- [Architecture Overview](architecture/OVERVIEW.md) — Zenkai 2 dual-runtime topology (Rust `zenkai-*` + preserved Electron + shared React 19).
- [Electron Architecture](architecture/ELECTRON_ARCHITECTURE.md) — Sandbox security parameters, preload context isolation, and IPC contracts.
- [Production Data Flow](architecture/PRODUCTION_DATA_FLOW.md) — Media discovery, HLS loopback proxying, and in-memory AES-128 decryption.
- [Update Architecture](architecture/UPDATE_ARCHITECTURE.md) — Dual-track OTA renderer updates vs. native desktop runtime releases.
- [Historical Iced PoC Architecture](architecture/SYSTEM_ARCHITECTURE.md) — *Superseded* Phase 7 Iced `0.13.1` architecture record.

---

## 2. Rust 2.0 Migration & Audits

- [Rust Migration Index](migration/README.md) — Authoritative current docs vs. preserved historical milestone audits.
- [RC Baseline & M8-C Checklist](migration/RUST_RC_BASELINE_CHECKLIST.md) — M8-B CI qualification (`905eacce`, 11/11 PASS) and pending physical Linux QA checklist.
- [Migration Status (M0–M9)](migration/RUST_MIGRATION_STATUS.md) — Chronological milestone summary.
- [Platform Support Scope](migration/RUST_PLATFORM_SUPPORT_SCOPE.md) — Tier 1 Linux, Windows Preview, macOS Deferred.
- [Feature Parity Matrix](migration/RUST_FEATURE_PARITY_MATRIX.md) — React ↔ Rust `window.zenkai` and subsystem parity.
- [Cross-Platform Qualification](migration/RUST_CROSS_PLATFORM_QUALIFICATION.md) — Compilation, packaging, and contract qualification.
- [Migration Risk Register](migration/RUST_MIGRATION_RISK_REGISTER.md) — Open technical risks.

---

## 3. GPU & Hardware Video Decoding

- [Universal GPU Architecture & Diagnostics](gpu/README.md) — WebGPU flag matrices, Linux VA-API, Windows D3D11, macOS VideoToolbox, capability scaling tiers, and physical vs. structural verification evidence.

---

## 4. Development & Testing

- [Development Setup](development/SETUP.md) — Prerequisites, system dependencies, and initial setup steps.
- [Commands Reference](development/COMMANDS.md) — Canonical reference for `pnpm` and `scripts/` commands.
- [Testing Strategy](development/TESTING.md) — Unit testing with Vitest, E2E testing with Playwright, and automated screen detectors.
- [Debugging Guide](development/DEBUGGING.md) — Logging, DevTools, GPU internals, and Playwright tracing.

---

## 5. Releases & Distribution

- [Production Release Process](releases/RELEASE_PROCESS.md) — Tag-driven CI/CD release pipeline and quality gates.
- [Rust Signing Ceremony](releases/RUST_SIGNING_CEREMONY.md) — Ed25519 key generation and GitHub Actions configuration.
- [Multi-Platform Packaging](releases/PLATFORM_PACKAGING.md) — Packaging specifications across Linux, Windows, and macOS.
- [Zero-Mock Production Integrity Audit](releases/PRODUCTION_DATA_INTEGRITY_AUDIT.md) — Production data verification and zero-mock policy.
- [Installation Guide](releases/INSTALLATION_GUIDE.md) — User installation instructions.
- [Inaugural Release Notes (v0.0.1)](releases/GITHUB_RELEASE_NOTES_v0.0.1.md) — Historical initial release notes.

---

## 6. Operations & Security

- [Updater Operations & Rollout Playbook](operations/UPDATER_OPERATIONS.md) — Staged rollouts, canary monitoring, and rollback procedures.
- [Update Security & Protection](releases/UPDATE_SECURITY.md) — Cryptographic signing, hash validation, and MITM defense.
- [Security Policy](../SECURITY.md) — Vulnerability reporting and security posture.

---

## 7. Architecture Decision Records (ADRs)

- [ADR Index](decisions/README.md)
  - [ADR-0001: Decoupled Electron Shell & Bundled React 19 Frontend](decisions/0001-decoupled-electron-architecture.md)
  - [ADR-0002: Dual-Track Release & Over-The-Air Update Engine](decisions/0002-dual-track-release-and-ota-updates.md)
  - [ADR-0003: Safe In-Memory AES-128 HLS Stream Decryption](decisions/0003-in-memory-aes128-stream-decryption.md)
  - [ADR-0004: Vendor-Aware GPU Switches & Linux VA-API Decoding](decisions/0004-universal-gpu-webgpu-and-vaapi-decoding.md)
  - [ADR-0005: Zero-Mock Production Data Integrity & Authentic Fallbacks](decisions/0005-zero-mock-production-data-integrity.md)
  - [ADR-0006: Dual-Track QA Automation, Registries & Release Gates](decisions/0006-dual-track-qa-automation-and-acceptance-gates.md)

---

## 8. QA Automation & Quality Gates

- [QA Portal & Strategy](../qa/README.md) — Quality assurance hub and test matrix.
- [Feature Inventory](../qa/FEATURE_INVENTORY.md) — Cataloged application features.
- [Component Inventory](../qa/COMPONENT_INVENTORY.md) — Interactive UI controls.
- [Acceptance Gates Index](../qa/ACCEPTANCE_GATES.md) — Formal release acceptance gates.
- [QA Artifact & Evidence Index](../qa/ARTIFACT_INDEX.md) — Reports, logs, and screenshots.

---

## 9. Repository Maintenance & Health

- [Cleanup Inventory](repository/CLEANUP_INVENTORY.md) — Historical classification of repository paths.
- [Cleanup Report](repository/CLEANUP_REPORT.md) — Historical November 2026 cleanup report.
- [Repository Health Report](repository/REPOSITORY_HEALTH_REPORT.md) — Historical health audit.
- [Agent Reference Guide](../AGENTS.md) — Mandatory execution guidelines for autonomous coding agents.

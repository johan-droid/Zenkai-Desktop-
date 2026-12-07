# Nyyrox/Zenkai — License, Attribution & Legal Compliance Audit

**Reference Repository:** `https://github.com/Nyyrox/Zenkai`
**Audit Mode:** Strict Read-Only Metadata & Documentation Audit (no external executables downloaded or run; no repository cloning into project trees)
**Target Codebase:** `johan-droid/Zenkai-Desktop-` (`feat/rust-poc` branch)

---

## 1. Repository & Licensing Status

| Field | Observed Finding | Compliance Implication |
|---|---|---|
| GitHub `license` metadata | `None` (no `LICENSE`, `COPYING`, or `NOTICE` file in repository tree) | Under standard copyright law and GitHub Terms of Service, code and assets in a repository without a license are **"All Rights Reserved"** to the respective authors. |
| Repository language & contents | GitHub detects `HTML` solely from `wallpaper/onepiece/wallpaper.html` (`README.md`, `CHANGELOG.md`, `assets/`, `screenshots/`, `wallpaper/onepiece/`). | Zero Android (Kotlin/Jetpack Compose) or Desktop source code is published in `Nyyrox/Zenkai`; releases distribute compiled `.apk`, `.exe`, and `.zip` binaries only. |
| Release binary licensing | 33 GitHub releases (`v1.0.0` .. `v1.7.6` `.apk` and `v1.0.4/1.0.5/1.1.1-windows` `.exe`/`.zip`) shipped without source or license notice. | Binaries (`ZENKAI.apk`, `Zenkai-Desktop-1.1.1-Portable-x64.exe`, installers) must **not** be decompiled, redistributed, or embedded. |
| `wallpaper/onepiece/` credit | `wallpaper/onepiece/README.md` credits `SinghalAyushh/One-Piece` (`one-piece-gear5-reveal.html`) for the original canvas hover-reveal concept alongside `Program.cs` (C# WinForms + `WebView2`). | **Do not copy** `wallpaper.html`, `Program.cs`, `.bat` launchers, or bundled `One Piece` character artwork (`Gear 5` / `Luffy` PNGs) into Zenkai Desktop. |
| Windows desktop lineage credit | Both `Nyyrox/Zenkai` `README.md` and `v1.1.1-windows` reference `johan-droid/Zenkai-Desktop-` / Electron shell lineage for Windows binary distribution. | Confirms `Nyyrox/Zenkai` did not open-source modifications to the Electron shell; no code may be pulled back from Nyyrox binary releases. |

---

## 2. Third-Party Services & Legal / Content Boundary Check

Inspection of `Nyyrox/Zenkai` `README.md`, `CHANGELOG.md`, `screenshots/`, and Issues `#1`–`#6` surfaced several third-party providers and extension mechanisms used in that app:

| Referenced Mechanism in `Nyyrox/Zenkai` | Zenkai Desktop (`feat/rust-poc`) Decision | Rationale |
|---|---|---|
| `.cs3` (CloudStream-style) / QuickJS / Stremio external extractor plugins | **DO NOT IMPLEMENT / DO NOT BUNDLE** | Unaudited third-party piracy/DRM-circumvention scrapers create legal, supply-chain, and remote-code-execution risks. |
| Third-party scraped Novel/Manga hosts shown in screenshots (`NovelFire`, `NovelFull`, `Lnori`, `Demonic Scans`, `ComicK`, `WeebCentral`) | **DO NOT INTEGRATE** | Zenkai Desktop restricts remote catalog/chapter data to documented APIs (`AniList GraphQL`, `MangaDex REST v5`, authenticated Supabase community) and **user-supplied local documents** (`.txt` / `.md` / stripped `.html` chapters) in the native Novel Reader. |
| Windows `Out-Of-Process` WebView2 desktop wallpaper overlay (`wallpaper/onepiece/`) | **DO NOT COPY** | Windows-only WinForms overlay referencing copyrighted franchise art falls outside clean cross-platform native desktop media playback and copyright safety. |
| User-hostile anti-DevTools window-size heuristic (reported in Issue `#4`) | **DO NOT REPLICATE** | Issue `#4` documents false-positive "Busted!" lockouts triggered merely by opening a browser sidebar. |
| Dual-color theme system, Reading modes (`LTR`/`RTL`/Strip/Double), Continue Watching strip, Adaptation cross-links, Airing countdown, Ep stepper, Auto-Next persistence, Local Novel typography | **CLEAN-ROOM REIMPLEMENTATION PERMITTED** | Functional UX ideas, layout concepts, and standard media-reader features are **not copyrightable**, provided every Rust module, shader, icon, stylesheet, and UI tree is written independently from scratch. |

---

## 3. Clean-Room Implementation Guarantee in Zenkai Desktop

1. **Zero Copied Source or Assets**: Not a single line of Kotlin, C#, HTML, CSS, JavaScript, image asset, SVG, or shader was copied from `Nyyrox/Zenkai`.
2. **Independent Native Rust Implementation**: All UI styling (`rust/crates/zenkai-ui/src/theme.rs`), application state (`rust/crates/zenkai-core/src/storage.rs`), API queries (`rust/crates/zenkai-api/src/lib.rs`), and Iced views (`rust/crates/zenkai-ui/src/main.rs`) are authored natively in Rust using Apache-2.0 / MIT workspace crates (`iced`, `wgpu`, `rusqlite`, `reqwest`, `serde`, `tokio`).
3. **Preserved Original Attribution**:
   - Anime4K `CNNx2M` shaders and parameter weights continue to belong strictly to the MIT-licensed `bloc97/Anime4K` / `anime4k-webgpu` provenance already verified in `docs/gpu/`.
   - Electron `v1.1.1` baseline on `main` (`ce68f2ace6d0d96e4a729b9bffd66bc459225dc1`) remains untouched (`git diff main -- src tests` = 0 lines).

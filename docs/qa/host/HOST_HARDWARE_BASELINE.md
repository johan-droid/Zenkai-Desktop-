# Host Hardware & Infrastructure Baseline (Wave A — Re-verified)

- **Campaign Evidence Root**: `artifacts/host-qa/20261218-055352Z/`
- **Fresh Capture Window (UTC)**: `2026-12-18T06:05:22Z` – `2026-12-18T06:06:00Z` (evidence files refreshed in place; `date -u` headers in each file)
- **Candidate Source Identity** (`candidate/candidate-source.txt`, captured `2026-12-18T06:03:55Z`):
  - Branch `integration/web-upstream-202612` @ `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c`
  - Worktree dirty entries `72`; `worktree_diff_sha256=0ac4ff6bdac11fdcfe11a9d51fbeda4d72d7aac8cc9ff29eee1a8a07ec44c0e8`; `untracked_sha256=a3e5bd181428116ecf37b3539223a367e413c2712b8d0d1d685bb67de79ab6c0`
  - Live read-only `git status --short` during re-verification confirmed `72` dirty entries at the same HEAD.
- **Installed Production AppImage** (read-only check): `/home/ashutoshsahoo/Applications/Zenkai/Zenkai-Desktop.AppImage`
  - Size: `155,106,781` bytes (`-rwxr-xr-x ashutoshsahoo:ashutoshsahoo`, mtime `2026-12-17 23:26:36 +0530`)
  - SHA-256: `c832bacac4a4195b625472a50f8ee10c04cdfe5347c310ec3c3fbf2721574152` (matches `candidate-source.txt` `production_appimage_sha256`)
  - Note: The only AppImage present under `/home/ashutoshsahoo/Applications/Zenkai/` is `Zenkai-Desktop.AppImage`; no `Zenkai-Desktop-1.0.0-x86_64.AppImage` was found. Production app was not modified or executed.

---

## 1. Host System, OS, Toolchain & Runtime Versions

All values below were observed fresh at `2026-12-18T06:05:22Z` – `06:05:58Z`.

| Component                 | Observed Value                                                                                                                                                                                                                   |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Laptop / Board / BIOS** | HP Laptop `15s-eq2xxx`; Board `HP 887A`; BIOS `F.38`                                                                                                                                                                             |
| **Hostname**              | `pop-os`                                                                                                                                                                                                                         |
| **OS**                    | `Pop!_OS 24.04 LTS` (`noble`, `ID=pop`, `ID_LIKE="ubuntu debian"`)                                                                                                                                                               |
| **Kernel**                | `Linux 7.2.15-76070215-generic #202611011338~1794956660~24.04~3bf1542 SMP PREEMPT_DYNAMIC` (`x86_64`)                                                                                                                            |
| **Display Session**       | `XDG_SESSION_TYPE=wayland`, `XDG_CURRENT_DESKTOP=COSMIC`, `WAYLAND_DISPLAY=wayland-1`, `DISPLAY=:1` (XWayland)                                                                                                                   |
| **CPU**                   | `AMD Ryzen 5 5500U with Radeon Graphics` (Family 23, Model 104, Stepping 1; 6 cores / 12 threads; min `413.6370 MHz`, max `4056.8191 MHz`; boost enabled)                                                                        |
| **CPU Frequency Control** | Driver `amd-pstate-epp`; governor `powersave` (`performance` and `powersave` available); policy limits `1,113,637` – `4,056,819 kHz`                                                                                             |
| **CPU Caches**            | L1d `192 KiB` (6x), L1i `192 KiB` (6x), L2 `3 MiB` (6x), L3 `8 MiB` (2x)                                                                                                                                                         |
| **System RAM**            | `15,670,428 kB` (~14.94 GiB; `14Gi` in `free -h`)                                                                                                                                                                                |
| **Swap**                  | `15,670,268 kB` (~14.9 GiB `zram0`, compressed RAM swap); `5,224,816 kB` used / `10,445,452 kB` free at capture (`swapon`: `14.9G`, `5G` used)                                                                                   |
| **Root Storage (`/`)**    | `/dev/nvme0n1p7` (`ext4`, `149G` partition / `146G` filesystem) — **`2,880,468 KiB` (`2,949,599,232` bytes; `2.75 GiB`; `2.8G` in `df -h`) available, `99%` used**                                                               |
| **Root Inodes**           | `1,646,510 / 9,764,864` used (`17%`)                                                                                                                                                                                             |
| **glibc (`ldd`)**         | `Ubuntu GLIBC 2.39-0ubuntu8.13` (`2.39`)                                                                                                                                                                                         |
| **Node.js / pnpm / npm**  | `node v24.22.1` / `pnpm 12.29.0` / `npm 12.2.3`                                                                                                                                                                                  |
| **Rust / Cargo**          | `rustc 1.98.1 (48a229cea 2026-09-01)` / `cargo 1.98.1 (797e8a9bc 2026-08-05)`                                                                                                                                                    |
| **Mesa Stack**            | `26.1.6-1pop0~1787580452~24.04~a5619ea` (`libegl-mesa0`, `libgl1-mesa-dri`, `libglx-mesa0`, `mesa-libgallium`, `mesa-va-drivers`, `mesa-vdpau-drivers`, `mesa-vulkan-drivers`)                                                   |
| **libdrm-amdgpu1**        | `2.4.134-3pop0~1787326260~24.04~3e90b25`                                                                                                                                                                                         |
| **libmpv / mpv Runtime**  | `libmpv2`, `libmpv-dev`, `mpv` `0.37.0-1ubuntu4`; `pkg-config --modversion mpv` = `2.2.0`; `/lib/x86_64-linux-gnu/libmpv.so.2 -> libmpv.so.2.2.0` (`3,009,104` bytes)                                                            |
| **WebKitGTK**             | `libwebkit2gtk-4.1-0` & `libwebkit2gtk-4.1-dev` `2.52.6-0ubuntu0.24.04.2`; `pkg-config` `webkit2gtk-4.1` & `javascriptcoregtk-4.1` = `2.52.6`                                                                                    |
| **Vulkan**                | `libvulkan1` & `libvulkan-dev` `1.3.280.0-1pop1~1722439676~24.04~a41a7d6`; `vulkan-tools` `1.3.275.0+dfsg1-1`; ICD manifests at `/usr/share/vulkan/icd.d/` include `radeon_icd.json` and `lvp_icd.json` (`api_version: 1.4.354`) |
| **VA-API**                | Packages `libva2` & `libva-dev` `2.20.0-2ubuntu0.2`; `vainfo` reports VA-API `1.20` (`libva 2.12.0` string from `vainfo` binary) and driver `radeonsi_drv_video.so`                                                              |
| **FFmpeg / ffprobe**      | `7.0.2-static` (`/home/ashutoshsahoo/.local/bin/ffmpeg`, `/home/ashutoshsahoo/.local/bin/ffprobe`; includes `libdav1d`, `libvpx`, `libx264`, `libx265`, `libaom`, `libass`, `libzimg`, etc.)                                     |
| **Xvfb / Browser**        | `/usr/bin/xvfb-run` and `/usr/bin/Xvfb` present; `google-chrome` (`/usr/bin/google-chrome`) `159.0.8154.107`                                                                                                                     |

### Missing / Absent Items & Runtime Caveats Observed

- `webkit2gtk-4.0` (`pkg-config`) and `libwebkit2gtk-4.0-1` / `libwebkit2gtk-4.0-dev` are **not installed**; only WebKitGTK 4.1 (`2.52.6`) is present. `rust/crates/zenkai-ui/Cargo.toml` declares `webkit2gtk = "3.1"` (WebKitGTK 4.1/soup3 line).
- `libmpv1` is not installed; `libmpv2` is installed. `mpv` CLI is `/usr/bin/mpv`.
- `mesa` is not a binary (expected; Mesa is a driver/library stack verified via `glxinfo`, `vulkaninfo`, `vainfo`, and `dpkg -l`).
- `ffmpeg` and `ffprobe` resolve from `~/.local/bin`, not `/usr/bin`; if a test process runs with a restricted `PATH` excluding `~/.local/bin`, FFmpeg will be missing.
- All diagnostic utilities used (`vulkaninfo`, `glxinfo`, `vainfo`, `sensors`, `ffmpeg`, `ffprobe`, `xvfb-run`, `Xvfb`, `pkg-config`, `getfacl`, `node`, `pnpm`, `rustc`, `cargo`, `google-chrome`) were already present; **nothing was installed or configured** during this capture.

---

## 2. AMDGPU, Render-Node Access, Graphics APIs & WebGPU Status

### Kernel Driver & Device Binding

- **PCI Device**: `03:00.0 VGA compatible controller [0300]: Advanced Micro Devices, Inc. [AMD/ATI] Lucienne [1002:164c] (rev c2)` (Subsystem `HP [103c:887a]`, Onboard IGD).
- **Driver**: `amdgpu`, bound at `/sys/bus/pci/devices/0000:03:00.0/driver -> /sys/bus/pci/drivers/amdgpu`.
- **Firmware / VBIOS**: `vbios_version: 113-LUCIENNE-019`; `vcn_fw_version: 0x0811800d`; `smc_fw_version: 0x00375d00`; `dmcub_fw_version: 0x0101002b`.
- **DPM / Clocks** (dynamic; snapshot `06:05:58Z`): `power_dpm_state=performance`, `power_dpm_force_performance_level=auto`; SCLK steps `200* / 700 / 1800 MHz` (idle at 200 MHz during capture); MCLK & FCLK steps `400 / 800* / 1200 / 1333 MHz` (capture hit 800 MHz; earlier quick sample hit 1200 MHz); `gpu_busy_percent=30` at snapshot (dynamic with host workload).
- **Power profile modes exposed**: `3D_FULL_SCREEN`, `VIDEO`, `VR`, `COMPUTE`, `CUSTOM`.

### Render-Node & DRM Access

- `/dev/dri/renderD128`: `crw-rw----+`, `mode=660`, owner `root:render`; POSIX ACL `user:ashutoshsahoo:rw-`; current user read/write check `OK`.
- `/dev/dri/card1`: `crw-rw----+`, `mode=660`, owner `root:video`; POSIX ACL `user:ashutoshsahoo:rw-`; current user read/write check `OK`.
- **Membership nuance**: User `ashutoshsahoo` (`uid=1000`) is in groups `adm, sudo, lpadmin, docker` and is **not** a static member of `render` or `video`. Access works in the active `systemd-logind` desktop session via `uaccess` POSIX ACLs. Detached/non-logind service contexts or strict containers without `render`/`video` group mapping or device passthrough would be denied `/dev/dri/renderD128`.
- Display connectors present under `/sys/class/drm/`: `card1-eDP-1`, `card1-HDMI-A-1`.

### Shared System RAM vs Dedicated VRAM Carveout

This APU uses Unified Memory Architecture (UMA) with a fixed 512 MiB carveout plus a GTT aperture backed by system RAM. Values at `06:05:58Z`:

- **Dedicated VRAM carveout** (`mem_info_vram_total` / `mem_info_vis_vram_total`): `536,870,912` bytes (**512 MiB**), all host-visible.
  - Used at snapshot: `517,144,576` bytes (~**493.2 MiB**), leaving ~**18.8 MiB** free (`glxinfo` reported `Currently available dedicated video memory: 23 MB` at the same capture window).
  - Earlier quick sample during re-verify (`06:04:51Z`) showed `514,654,208` bytes used (~488.8 MiB); occupancy is driven by host desktop/compositor and fluctuates.
- **GTT shared system-memory pool** (`mem_info_gtt_total`): `8,023,257,088` bytes (~**7.47 GiB** / `7651.6 MiB`).
  - Used at snapshot: `799,387,648` bytes (~**762.4 MiB**), leaving ~**6.73 GiB** free (`glxinfo` reported `6943 MB` / aux `6962 MB` across samples; `/proc/meminfo` `GPUActive: 697,428 kB`, `GPUReclaim: 415,948 kB`).
- **Operational implication**: With only ~19–26 MiB of dedicated VRAM free at idle, any GPU allocation beyond that (video decode surfaces, WebGPU compute buffers, shader scratch) spills into GTT shared system RAM. Total memory pressure (`RAM + GTT + zram`) must be watched when `MemAvailable` is ~6.1–6.2 GiB.

### Vulkan (RADV) Device Selection

- `vulkaninfo --summary` (instance version `1.3.280`):
  - `GPU0`: **`AMD Radeon Graphics (RADV RENOIR)`** (`PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU`, `vendorID=0x1002`, `deviceID=0x164c`, driver `radv`, Mesa `26.1.6`, Vulkan API `1.4.354`, conformance `1.4.0.0`).
  - `GPU1`: `llvmpipe (LLVM 20.1.2, 256 bits)` (`PHYSICAL_DEVICE_TYPE_CPU`, Vulkan API `1.4.354`, Mesa `26.1.6`).
- Layers present include `VK_LAYER_MESA_device_select` (`1.4.303`), `VK_LAYER_MESA_overlay`, `VK_LAYER_MESA_screenshot`, `VK_LAYER_MESA_anti_lag`, `VK_LAYER_INTEL_nullhw`.

### OpenGL Renderer (`glxinfo -B` on `DISPLAY=:1`)

- **Direct rendering**: `Yes`; `Accelerated: yes`
- **Renderer**: `AMD Radeon Graphics (radeonsi, renoir, ACO, DRM 3.64, 7.2.15-76070215-generic)`
- **Versions**: OpenGL Core `4.6` / Compatibility `4.6` / OpenGL ES `3.2` (Mesa `26.1.6`), GLSL `4.60` / ES `3.20`; Unified memory `yes`; advertised Video memory `512MB`.

### VA-API Hardware Decode & Encode (`vainfo`)

- **Driver**: `radeonsi_drv_video.so` (Mesa Gallium `26.1.6`, `va_openDriver() returns 0`), VA-API `1.20`.
- **Hardware Decode (`VAEntrypointVLD`)**:
  - `MPEG2` (`Simple`, `Main`)
  - `VC1` (`Simple`, `Main`, `Advanced`)
  - `H.264` (`ConstrainedBaseline`, `Main`, `High`)
  - `HEVC` (`Main`, `Main10`)
  - `JPEG` (`Baseline`)
  - `VP9` (`Profile0`, `Profile2`)
- **Hardware Encode (`VAEntrypointEncSlice`)**:
  - `H.264` (`ConstrainedBaseline`, `Main`, `High`)
  - `HEVC` (`Main`, `Main10`)
- **Video Processing (`VAEntrypointVideoProc`)**: `VAProfileNone`.
- **Codec gap**: **AV1 hardware decode is not supported** on Lucienne VCN; AV1 streams will decode in software (CPU via `libdav1d` / FFmpeg).

### WebGPU Status Note (Observed Capability Only)

- **Host capability observed**: Vulkan `1.4.354` on RADV (`AMD Radeon Graphics (RADV RENOIR)`) is enumerable, `/dev/dri/renderD128` has current-user read/write access, and Vulkan loader/ICD packages are installed. These are prerequisites for Chromium/Electron Dawn or `wgpu` adapters.
- **Runtime verification status**: **Not runtime-tested in this read-only baseline.** No `navigator.gpu.requestAdapter()` or WebGPU pipeline was executed; do not treat host Vulkan enumeration as proof of WebGPU runtime success.
- Caveats for later waves:
  1. For Electron/Chromium, adapter acquisition and selection of `GPU0` RADV RENOIR (not `llvmpipe`) under Wayland/XWayland must be verified end-to-end.
  2. WebKitGTK `2.52.6` has different WebGPU behavior than Chromium Dawn and must be tested separately if used.
  3. Because dedicated VRAM free is only ~19–26 MiB at idle, WebGPU pipelines must operate cleanly against GTT-backed UMA allocations without tripping VRAM-budget heuristics, and must preserve fail-safe fallback to standard software rendering.

---

## 3. Baseline Idle Telemetry & Constraints

Measured read-only at `2026-12-18T06:05:22Z` – `06:05:24Z` while desktop compositor and parallel QA/workspace agents were active:

| Metric                                      | Measured Baseline                                                                                                                                                                                                  |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Load Average (`1m / 5m / 15m`)**          | `1.73 / 2.27 / 1.72` (uptime `1 day, 10:40`)                                                                                                                                                                       |
| **CPU Busy / Idle (1s `/proc/stat` delta)** | `19.69%` busy / `80.31%` idle+iowait (busy due to concurrent background agents)                                                                                                                                    |
| **CPU Core Frequencies**                    | `1,113,637` – `4,045,446 kHz` (`powersave` governor, `amd-pstate-epp`)                                                                                                                                             |
| **CPU Package Temp (`k10temp Tctl`)**       | `+61.2°C` (`61,250 m°C`)                                                                                                                                                                                           |
| **ACPI Thermal Zone (`acpitz temp1`)**      | `+58.0°C` (`58,000 m°C`)                                                                                                                                                                                           |
| **GPU Temp / Power (`amdgpu`)**             | `+53.0°C`–`54.0°C` edge (`sensors` 54.0°C, hwmon 53,000 m°C), `PPT 8.00 W`, `gpu_busy_percent` 30% at GPU capture, `vddgfx 1.14 V`, `vddnb 793 mV`                                                                 |
| **NVMe Temps**                              | Composite `+24.9°C`, Sensor 2 `+32.9°C` (warning `+83.8°C`, critical `+84.8°C`)                                                                                                                                    |
| **Fans (`hp-isa-0000`)**                    | `fan1: 0 RPM`, `fan2: 0 RPM` (EC sensor reads 0 / not exposed)                                                                                                                                                     |
| **Battery (`BAT0`)**                        | `in0: 12.84 V`, `power1: N/A`                                                                                                                                                                                      |
| **RAM (`free -h` / `/proc/meminfo`)**       | Total `14Gi` (`15,670,428 kB`), Used `8.7Gi`, Free `1.6Gi`, Buff/Cache `5.8Gi`, **Available `6.2Gi` (`6,525,536 kB` free -k; `/proc/meminfo` `MemAvailable: 6,493,144 kB`; observed ~6.1–6.2 GiB across capture)** |
| **Swap (`zram0`)**                          | Total `14Gi` (`15,670,268 kB`), Used `5.0Gi` (`5,224,816 kB`), Free `9.9Gi` (`10,445,452 kB`)                                                                                                                      |
| **Root Disk Free (`/`)**                    | **`2,880,468 KiB` free (`2,949,599,232` bytes; `2.75 GiB` / `2.8G` in `df -h`; `99%` used)**                                                                                                                       |

> [!WARNING]
> **CRITICAL Disk Space Constraint (~2.75 GiB free on `/`, 99% used)**: The root filesystem has fallen from ~5.9 GiB free in the earlier baseline to **`2,880,468 KiB` free** at `2026-12-18T06:05:22Z` (and fluctuated around that level: `2,876,320 KiB` at `06:06:31Z`; `2,852,576 KiB` in `candidate-source.txt` at `06:03:55Z`). Subsequent QA waves must avoid large temporary video caches, uncompressed core dumps, duplicate AppImage extractions, Rust/Node build trees, or media downloads on `/`. Keep artifacts minimal and re-check `df -k /` before any media/package test. A full disk can break Electron/AppImage temp extraction and browser profile writes.

---

## 4. Pre-Test Performance Target Budgets (Targets, NOT Measurements)

> **Important**: The right-hand column defines **pre-test engineering target budgets** for upcoming physical QA waves on this Ryzen 5 5500U / Lucienne host — these are **targets to validate**, NOT measured application results.

| Dimension                                  | Measured Host Baseline (fresh)                                                 | Target Budget for QA Waves                                                          | Notes / Hardware Constraint                                                                                                             |
| ------------------------------------------ | ------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| **App Cold Start (UI Ready)**              | Not measured in this baseline                                                  | `<= 3.0 s`                                                                          | From launch to interactive shell with `MemAvailable >= 6.0 GiB`                                                                         |
| **Idle App CPU (Shell Open)**              | Host sample `19.69%` busy under concurrent agents                              | `<= 3.0%` delta over host idle                                                      | Measure paired idle delta; do not attribute host background busy to app                                                                 |
| **App RSS + GPU Footprint (Idle)**         | Host `MemAvailable ~6.1–6.2 GiB`, VRAM free `~19–26 MiB`, GTT free `~6.73 GiB` | App RSS `<= 600 MiB`; GTT growth `<= 400 MiB`                                       | Dedicated 512 MiB VRAM is ~95–96% occupied by desktop; expect GTT allocation                                                            |
| **1080p60 H.264/HEVC Playback (VA-API)**   | `amdgpu` edge `~53–54°C`, PPT `8 W` idle-ish, `Tctl 61.2°C`                    | Dropped frames `< 0.1%`, CPU `< 20%`, `VLD` active, `Tctl <= 82°C`                  | Hardware `VAEntrypointVLD` verified in `vainfo` for H.264/HEVC/VP9                                                                      |
| **1080p WebGPU Upscaling (Zenkai Vision)** | RADV `RENOIR` Vulkan `1.4.354` enumerable; runtime **untested**                | Frame pacing `<= 16.6 ms` (60 fps) or `<= 33.3 ms` (30 fps), zero fallback crash    | Must gracefully fall back to standard render if WebGPU fails (`AGENTS.md` #4); watch GTT bandwidth & thermal throttling (`Tctl < 90°C`) |
| **AV1 1080p Software Playback**            | `libdav1d` in FFmpeg `7.0.2` / `libmpv 0.37.0`                                 | CPU `<= 45%` across 12 threads, `< 0.5%` dropped frames                             | Lucienne VCN lacks AV1 hardware decode                                                                                                  |
| **Temp Artifact Disk Overhead**            | `2.75 GiB` free on `/` (`99%` used)                                            | Total QA artifacts + temp media `<= 0.5 GiB`; preserve `>= 2.0 GiB` headroom on `/` | Disk is critically constrained; no large media caches or duplicate extractions                                                          |

---

## 5. Evidence Files Written Under `artifacts/host-qa/20261218-055352Z/`

All files below were refreshed read-only during this re-verification (`2026-12-18T06:05:22Z` – `06:05:58Z`) and include `date -u` headers:

1. `artifacts/host-qa/20261218-055352Z/system/host-identity.txt` — UTC timestamp, hostname, DMI laptop/board/BIOS, `/etc/os-release`, `uname -a`, `lscpu`, `free -h`/`free -k`, `lsblk`, `df -h`/`df -k`/`df -B1`, git `HEAD`/branch/dirty count, production AppImage stat/SHA-256, and `candidate-source.txt`.
2. `artifacts/host-qa/20261218-055352Z/system/packages-runtime.txt` — Node/pnpm/npm, Rust/Cargo, glibc, `libmpv2`/`mpv`, WebKitGTK `4.1` vs missing `4.0`, Mesa/RADV/Vulkan/libdrm/libva packages, FFmpeg/ffprobe, `xvfb-run`/`Xvfb`, Chrome, display env, and missing-dependency checks.
3. `artifacts/host-qa/20261218-055352Z/system/baseline-thermals.txt` — UTC timestamp, uptime/loadavg, 1-second `/proc/stat` CPU snapshot, per-core frequencies/governor, `sensors`, `/sys/class/thermal`, `/sys/class/hwmon`, full `/proc/meminfo`, root disk headroom (KB/bytes/inodes), and zram swap.
4. `artifacts/host-qa/20261218-055352Z/gpu/amdgpu-details.txt` — UTC timestamp, full `lspci -nnk`, `/dev/dri` listing, user `id`/groups, POSIX ACLs and current-user access check, sysfs DRM/AMDGPU VRAM/GTT/DPM/clocks/firmware attributes, PCI driver binding, Vulkan ICD manifests, `vulkaninfo --summary`, `glxinfo -B`, `vainfo`, package versions, and WebGPU runtime caveats.
5. `artifacts/host-qa/20261218-055352Z/checksums/Zenkai-Desktop.AppImage.sha256` — SHA-256 checksum of the production AppImage (unchanged; re-verified live to match `c832bacac4a4195b625472a50f8ee10c04cdfe5347c310ec3c3fbf2721574152`).

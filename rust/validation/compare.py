#!/usr/bin/env python3
"""Compare Rust Anime4K outputs against the original anime4k-webgpu reference.

Metrics per (input, preset, reference-format) pair:
  MAE, max abs diff (0-255 scale), PSNR (dB), SSIM (8x8 blocks), % channels differing,
  output dimension equality. Writes amplified diff PNGs and a combined report.

Usage:
  compare.py --reference-dir reference/rgba8 --reference-label ref_rgba8 \
             --rust-dir rust_out --out-dir report/rgba8
Exit code 0 = all pairs compared; 1 = missing pairs.
"""

import argparse
import json
import math
import sys
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent


def load_rgba(path: Path, w: int, h: int) -> np.ndarray:
    data = np.frombuffer(path.read_bytes(), dtype=np.uint8)
    expected = w * h * 4
    if data.size != expected:
        raise ValueError(f"{path.name}: {data.size} bytes != {expected} ({w}x{h})")
    return data.reshape(h, w, 4)


def psnr(a: np.ndarray, b: np.ndarray) -> float:
    mse = float(np.mean((a.astype(np.float64) - b.astype(np.float64)) ** 2))
    if mse == 0:
        return math.inf
    return 10.0 * math.log10(255.0**2 / mse)


def ssim8(a: np.ndarray, b: np.ndarray) -> float:
    """Mean SSIM over non-overlapping 8x8 blocks (grayscale, population stats)."""
    ga = 0.299 * a[:, :, 0] + 0.587 * a[:, :, 1] + 0.114 * a[:, :, 2]
    gb = 0.299 * b[:, :, 0] + 0.587 * b[:, :, 1] + 0.114 * b[:, :, 2]
    ga = ga.astype(np.float64)
    gb = gb.astype(np.float64)
    h, w = ga.shape
    bs = 8
    h8, w8 = (h // bs) * bs, (w // bs) * bs
    ga = (
        ga[:h8, :w8]
        .reshape(h8 // bs, bs, w8 // bs, bs)
        .transpose(0, 2, 1, 3)
        .reshape(-1, bs * bs)
    )
    gb = (
        gb[:h8, :w8]
        .reshape(h8 // bs, bs, w8 // bs, bs)
        .transpose(0, 2, 1, 3)
        .reshape(-1, bs * bs)
    )
    mu_a = ga.mean(axis=1)
    mu_b = gb.mean(axis=1)
    var_a = ga.var(axis=1)
    var_b = gb.var(axis=1)
    cov = ((ga - mu_a[:, None]) * (gb - mu_b[:, None])).mean(axis=1)
    c1 = (0.01 * 255) ** 2
    c2 = (0.03 * 255) ** 2
    s = ((2 * mu_a * mu_b + c1) * (2 * cov + c2)) / (
        (mu_a**2 + mu_b**2 + c1) * (var_a + var_b + c2)
    )
    return float(s.mean())


def diff_png(a: np.ndarray, b: np.ndarray, out: Path, gain: int = 16) -> None:
    d = np.abs(a.astype(np.int16) - b.astype(np.int16)).astype(np.float64)
    vis = np.clip(d[:, :, :3] * gain, 0, 255).astype(np.uint8)
    # red = channel-absolute difference (amplified), black = identical
    Image.fromarray(vis, "RGB").save(out)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", type=Path, default=HERE / "inputs" / "manifest.json")
    ap.add_argument("--reference-dir", type=Path, required=True)
    ap.add_argument("--reference-label", default="reference")
    ap.add_argument("--rust-dir", type=Path, required=True)
    ap.add_argument("--out-dir", type=Path, required=True)
    args = ap.parse_args()

    manifest = json.loads(args.manifest.read_text())
    args.out_dir.mkdir(parents=True, exist_ok=True)
    (args.out_dir / "diffs").mkdir(exist_ok=True)

    presets = ["fast", "denoise", "modeA", "modeB", "modeC", "modeAA"]
    rows = []
    missing = 0
    for entry in manifest["inputs"]:
        w2, h2 = entry["width"] * 2, entry["height"] * 2
        for preset in presets:
            ref_path = args.reference_dir / f"{entry['name']}__{preset}.rgba"
            rust_path = args.rust_dir / f"{entry['name']}__{preset}.rgba"
            if not ref_path.exists() or not rust_path.exists():
                missing += 1
                rows.append(
                    {
                        "input": entry["name"],
                        "preset": preset,
                        "status": "MISSING",
                        "ref": str(ref_path),
                        "rust": str(rust_path),
                    }
                )
                continue
            ref = load_rgba(ref_path, w2, h2)
            rust = load_rgba(rust_path, w2, h2)
            diff = np.abs(ref.astype(np.int16) - rust.astype(np.int16))
            mae = float(diff.mean())
            mx = int(diff.max())
            differing = float((diff[:, :, :3] > 0).mean() * 100)
            psnr_v = psnr(ref, rust)
            ssim_v = ssim8(ref, rust)
            status = (
                "IDENTICAL" if mx == 0 else ("WITHIN_1LSB" if mx <= 1 else "DIFFERS")
            )
            row = {
                "input": entry["name"],
                "preset": preset,
                "label": entry.get("label"),
                "dims_equal": True,
                "mae": round(mae, 6),
                "max_abs_diff": mx,
                "psnr_db": round(psnr_v, 2) if math.isfinite(psnr_v) else "inf",
                "ssim": round(ssim_v, 6),
                "pct_channels_differing": round(differing, 4),
                "status": status,
            }
            rows.append(row)
            if mx > 0:
                diff_png(
                    ref, rust, args.out_dir / "diffs" / f"{entry['name']}__{preset}.png"
                )
            print(
                f"  {entry['name']:36s} {preset:7s} {status:11s} "
                f"MAE={mae:.6f} MAX={mx} PSNR={row['psnr_db']} SSIM={ssim_v:.6f} "
                f"diff%={differing:.4f}"
            )

    report = {
        "reference": args.reference_label,
        "reference_dir": str(args.reference_dir),
        "rust_dir": str(args.rust_dir),
        "pairs": len(rows),
        "missing": missing,
        "identical": sum(1 for r in rows if r.get("status") == "IDENTICAL"),
        "within_1lsb": sum(1 for r in rows if r.get("status") == "WITHIN_1LSB"),
        "differs": sum(1 for r in rows if r.get("status") == "DIFFERS"),
        "rows": rows,
    }
    out_json = args.out_dir / "metrics.json"
    out_json.write_text(json.dumps(report, indent=2))

    # markdown table
    md = [
        f"# Anime4K reference comparison — {args.reference_label}\n",
        f"Reference: `{args.reference_dir}` · Rust: `{args.rust_dir}`\n",
        "| Input | Preset | Status | MAE | MAX | PSNR dB | SSIM | % ch diff |",
        "|---|---|---|---:|---:|---:|---:|---:|",
    ]
    for r in rows:
        if r.get("status") == "MISSING":
            md.append(f"| {r['input']} | {r['preset']} | MISSING | | | | | |")
        else:
            md.append(
                f"| {r['input']} | {r['preset']} | {r['status']} | "
                f"{r['mae']} | {r['max_abs_diff']} | {r['psnr_db']} | "
                f"{r['ssim']} | {r['pct_channels_differing']} |"
            )
    (args.out_dir / "report.md").write_text("\n".join(md) + "\n")
    print(
        f"\n{report['identical']} identical, {report['within_1lsb']} within 1 LSB, "
        f"{report['differs']} differ, {missing} missing -> {out_json}"
    )
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())

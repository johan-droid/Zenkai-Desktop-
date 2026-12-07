#!/usr/bin/env python3
"""Extract validation inputs for Anime4K reference comparison.

Produces raw RGBA frames (identical bytes for both implementations):
  - scene frames from tests/e2e/fixtures/test-720p.mp4  (multiple points in time)
  - scene frames from tests/e2e/fixtures/test-1080p.mp4 (different source resolution)
  - a synthetic fine-text + line-art frame (PIL)

Labels (dark / bright / motion / detail) are computed from the pixels, not assumed.
"""

import json
import subprocess
import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[2]  # repo root
FIXTURES = ROOT / "tests" / "e2e" / "fixtures"
OUT = Path(__file__).resolve().parent / "inputs"
PREVIEWS = Path(__file__).resolve().parent / "previews"

CANDIDATE_TIMESTAMPS = [
    0.5,
    2.0,
    4.0,
    6.0,
    8.0,
    10.0,
    12.0,
    14.0,
    16.0,
    18.0,
    20.0,
    24.0,
]


def probe_duration(path: Path) -> float:
    out = subprocess.run(
        [
            "ffprobe",
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
            str(path),
        ],
        capture_output=True,
        text=True,
        check=True,
    )
    return float(out.stdout.strip())


def extract_rgba(path: Path, t: float, w: int, h: int) -> np.ndarray:
    raw = subprocess.run(
        [
            "ffmpeg",
            "-v",
            "error",
            "-ss",
            str(t),
            "-i",
            str(path),
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-",
        ],
        capture_output=True,
        check=True,
    ).stdout
    expected = w * h * 4
    if len(raw) != expected:
        raise RuntimeError(
            f"{path.name}@{t}s: got {len(raw)} bytes, expected {expected}"
        )
    return np.frombuffer(raw, dtype=np.uint8).reshape(h, w, 4).copy()


def save(name: str, frame: np.ndarray, meta: dict) -> dict:
    h, w, _ = frame.shape
    rgba_path = OUT / f"{name}.rgba"
    rgba_path.write_bytes(frame.tobytes())
    # preview PNG (RGB)
    from PIL import Image

    Image.fromarray(frame[:, :, :3], "RGB").save(PREVIEWS / f"{name}.png")
    luma = 0.299 * frame[:, :, 0] + 0.587 * frame[:, :, 1] + 0.114 * frame[:, :, 2]
    entry = {
        "name": name,
        "width": w,
        "height": h,
        "mean_luma": round(float(luma.mean()), 2),
        "p05_luma": round(float(np.percentile(luma, 5)), 2),
        "p95_luma": round(float(np.percentile(luma, 95)), 2),
        "std_luma": round(float(luma.std()), 2),
        **meta,
    }
    print(f"  {name}: {w}x{h} mean_luma={entry['mean_luma']} std={entry['std_luma']}")
    return entry


def synthetic_text_lineart(w: int = 1280, h: int = 720) -> np.ndarray:
    """Fine text + high-contrast line art on a mid gradient (PIL only)."""
    from PIL import Image, ImageDraw, ImageFont

    img = Image.new("RGB", (w, h))
    px = img.load()
    for y in range(h):  # vertical gradient background
        v = 40 + int(120 * y / h)
        for x in range(w):
            px[x, y] = (v, v + 10, v + 20)
    d = ImageDraw.Draw(img)
    try:
        font_small = ImageFont.truetype(
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 13
        )
        font_big = ImageFont.truetype(
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 34
        )
    except OSError:
        font_small = font_big = ImageFont.load_default()
    # fine text rows (13px, high contrast)
    lines = [
        "The quick brown fox jumps over the lazy dog — 0123456789",
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz",
        "Anime4K CNNx2M reference frame: fine subtitles & thin strokes",
    ]
    for i, s in enumerate(lines):
        d.text((24, 24 + i * 22), s, font=font_small, fill=(245, 245, 245))
        d.text((24, 110 + i * 22), s, font=font_small, fill=(10, 10, 10))
    d.text((24, 200), "ZENKAI 4K UPSCALE TEST", font=font_big, fill=(255, 255, 255))
    # line art: circles, grid, diagonal hatch
    for r in range(40, 320, 40):
        d.ellipse(
            [640 - r, 260 - r, 640 + r, 260 + r], outline=(255, 255, 255), width=2
        )
    for x in range(40, 600, 30):
        d.line([(x, 340), (x + 260, 640)], fill=(0, 0, 0), width=1)
    for y in range(420, 660, 16):
        d.line([(40, y), (600, y)], fill=(250, 250, 250), width=1)
    d.rectangle([40, 40, w - 40, h - 40], outline=(255, 255, 0), width=3)
    arr = np.asarray(img, dtype=np.uint8)
    rgba = np.dstack([arr, np.full(arr.shape[:2], 255, np.uint8)])
    return rgba


def main() -> int:
    OUT.mkdir(parents=True, exist_ok=True)
    PREVIEWS.mkdir(parents=True, exist_ok=True)
    manifest = {"inputs": []}

    jobs = [
        ("test-720p.mp4", 1280, 720, "scene720"),
        ("test-1080p.mp4", 1920, 1080, "scene1080"),
    ]
    for fname, w, h, prefix in jobs:
        path = FIXTURES / fname
        if not path.exists():
            print(f"MISSING FIXTURE: {path}", file=sys.stderr)
            return 1
        dur = probe_duration(path)
        candidates = []
        for t in CANDIDATE_TIMESTAMPS:
            if t >= dur - 0.2:
                continue
            frame = extract_rgba(path, t, w, h)
            luma = (
                0.299 * frame[:, :, 0] + 0.587 * frame[:, :, 1] + 0.114 * frame[:, :, 2]
            )
            prev = extract_rgba(path, max(0.0, t - 0.5), w, h)
            motion = float(
                np.abs(
                    frame[:, :, :3].astype(np.int16) - prev[:, :, :3].astype(np.int16)
                ).mean()
            )
            candidates.append((t, frame, float(luma.mean()), motion))
        if not candidates:
            print(f"no candidates for {fname}", file=sys.stderr)
            return 1

        by_luma = sorted(candidates, key=lambda c: c[2])
        picks = {}  # label -> candidate
        picks["dark"] = by_luma[0]
        picks["bright"] = by_luma[-1]
        by_motion = sorted(candidates, key=lambda c: c[3], reverse=True)
        picks["motion"] = by_motion[0]
        # highest local contrast (detail) among the rest
        rest = [c for c in candidates if all(c[0] != p[0] for p in picks.values())]
        if rest:
            picks["detail"] = max(rest, key=lambda c: float(c[1][:, :, :3].std()))
        # always include the first frame for cross-resolution pairing
        picks["anchor"] = candidates[0]

        seen = set()
        for label, (t, frame, mean_luma, motion) in picks.items():
            if t in seen:
                continue
            seen.add(t)
            name = f"{prefix}_{label}_t{t:g}"
            manifest["inputs"].append(
                save(
                    name,
                    frame,
                    {
                        "source": fname,
                        "timestamp_s": t,
                        "label": label,
                        "mean_motion": round(motion, 3),
                    },
                )
            )

    # synthetic text/line-art frame
    synth = synthetic_text_lineart()
    manifest["inputs"].append(
        save(
            "synthetic_text_lineart",
            synth,
            {"source": "PIL-synthetic", "timestamp_s": None, "label": "text_lineart"},
        )
    )

    (OUT / "manifest.json").write_text(json.dumps(manifest, indent=2))
    print(f"\n{len(manifest['inputs'])} inputs written to {OUT}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

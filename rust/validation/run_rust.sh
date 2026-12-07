#!/usr/bin/env bash
# Run the Rust Anime4K preset pipeline over every input × preset.
# Usage: run_rust.sh <binary> <out-dir>
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
BIN="${1:?binary path}"
OUT="${2:?out dir}"
mkdir -p "$OUT"

python3 - "$HERE" "$OUT" "$BIN" <<'PY'
import json, subprocess, sys
from pathlib import Path
here, out, binp = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
manifest = json.loads((here / "inputs" / "manifest.json").read_text())
presets = ["fast", "denoise", "modeA", "modeB", "modeC", "modeAA"]
n = 0
for entry in manifest["inputs"]:
    for preset in presets:
        dst = out / f"{entry['name']}__{preset}.rgba"
        r = subprocess.run(
            [binp, "--validate-preset", preset,
             str(entry["width"]), str(entry["height"]),
             str(here / "inputs" / f"{entry['name']}.rgba"), str(dst)],
            capture_output=True, text=True,
        )
        if r.returncode != 0:
            print(f"FAIL {entry['name']}/{preset}: {r.stderr.strip()[-400:]}", file=sys.stderr)
            sys.exit(1)
        print(f"  {entry['name']} / {preset}: {r.stdout.strip()}")
        n += 1
print(f"rust: {n} runs OK")
PY

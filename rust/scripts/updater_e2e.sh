#!/usr/bin/env bash
# Phase 8.3 — Secure updater end-to-end acceptance with two REAL release builds.
#
# Performs a complete offline key ceremony in a temporary workspace:
#   1. Generates a dedicated Ed25519 signing keypair (private key never leaves
#      the workspace, never enters the repository or any binary).
#   2. Builds TWO actual release binaries (v1.2.2 and v1.2.3) with the ceremony
#      public key embedded via ZENKAI_UPDATE_PUBLIC_KEY_B64 (exactly how a
#      production release build embeds the ceremony key).
#   3. Installs v1.2.2 as the "installed app" with a seeded SQLite data dir.
#   4. Exercises: tamper rejection, SHA-256 mismatch rejection, downgrade
#      rejection, successful signed upgrade, restart survival, replay
#      rejection, and failed-upgrade automatic rollback. Verifies after every
#      step that the application data remains intact.
#
# Usage: bash rust/scripts/updater_e2e.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK="$(mktemp -d /tmp/zenkai_updater_e2e.XXXXXX)"
OLD_VER=1.2.2
NEW_VER=1.2.3
ROLLOUT_VER=1.2.4
CONC_VER=1.2.5
PASS=0
FAIL=0

cleanup() { rm -rf "$WORK"; }
trap cleanup EXIT

step() { printf '\n=== %s ===\n' "$1"; }
assert_ok() { # assert_ok <description> <exit-code> [invert]
  local desc="$1" code="$2" want="${3:-0}"
  if [ "$want" = "0" ] && [ "$code" -eq 0 ]; then
    printf 'PASS: %s\n' "$desc"; PASS=$((PASS+1))
  elif [ "$want" = "ne0" ] && [ "$code" -ne 0 ]; then
    printf 'PASS: %s (rejected, exit %s)\n' "$desc" "$code"; PASS=$((PASS+1))
  else
    printf 'FAIL: %s (exit %s, wanted %s)\n' "$desc" "$code" "$want"; FAIL=$((FAIL+1))
  fi
}
expect_contain() { # expect_contain <desc> <haystack-file> <needle>
  if grep -q "$3" "$2"; then
    printf 'PASS: %s\n' "$1"; PASS=$((PASS+1))
  else
    printf 'FAIL: %s (missing %q)\n' "$1" "$3"; FAIL=$((FAIL+1))
  fi
}

# ---------------------------------------------------------------- ceremony ---
step "Offline key ceremony (workspace-only private key)"
cargo run --manifest-path "$ROOT/Cargo.toml" --release -q -p zenkai-core \
  --example update_keygen "$WORK/signing.key" > "$WORK/public_key.b64"
PK="$(cat "$WORK/public_key.b64")"
test -n "$PK" && test "$(stat -c %a "$WORK/signing.key")" = 600
printf 'ceremony public key: %s\n' "$PK"

# ------------------------------------------------------------ build v1.2.2 ---
step "Release build A (ZENKAI_BUILD_VERSION=$OLD_VER, ceremony key embedded)"
( cd "$ROOT" && ZENKAI_BUILD_VERSION="$OLD_VER" ZENKAI_UPDATE_PUBLIC_KEY_B64="$PK" \
    cargo build --release -p zenkai-ui )
mkdir -p "$WORK/app"
cp "$ROOT/target/release/zenkai-ui" "$WORK/app/zenkai-desktop"
cp "$ROOT/target/release/zenkai-ui" "$WORK/zenkai-$OLD_VER"

# ------------------------------------------------------------ build v1.2.3 ---
step "Release build B (ZENKAI_BUILD_VERSION=$NEW_VER, ceremony key embedded)"
( cd "$ROOT" && ZENKAI_BUILD_VERSION="$NEW_VER" ZENKAI_UPDATE_PUBLIC_KEY_B64="$PK" \
    cargo build --release -p zenkai-ui )
cp "$ROOT/target/release/zenkai-ui" "$WORK/zenkai-$NEW_VER"
sha_a="$(sha256sum "$WORK/zenkai-$OLD_VER" | cut -d' ' -f1)"
sha_b="$(sha256sum "$WORK/zenkai-$NEW_VER" | cut -d' ' -f1)"
printf 'build A sha256=%s\nbuild B sha256=%s\n' "$sha_a" "$sha_b"

# --------------------------------------------------------- install + seed ---
step "Install v$OLD_VER as the app and seed application data"
DATA="$WORK/app/data"
mkdir -p "$DATA"
"$WORK/app/zenkai-desktop" --self-check --data-dir "$DATA" > "$WORK/install_check.txt" 2>&1
assert_ok "v$OLD_VER self-check" $?
expect_contain "self-check reports new version" "$WORK/install_check.txt" "version=$OLD_VER"
python3 - "$DATA/zenkai.db" <<'PY'
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
db.execute("INSERT OR REPLACE INTO watchlist (media_id, media_type, title, list_status, progress, updated_at) VALUES (21, 'ANIME', 'ONE PIECE', 'WATCHING', 1120, 1762000000000)")
db.commit()
print("seeded watchlist rows:", db.execute("SELECT COUNT(*) FROM watchlist").fetchone()[0])
PY
seed_count=$(python3 -c "import sqlite3,sys; print(sqlite3.connect('$DATA/zenkai.db').execute('SELECT COUNT(*) FROM watchlist').fetchone()[0])")
data_intact() {
  local expect="$1"
  python3 - "$DATA/zenkai.db" "$expect" <<'PY'
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
assert db.execute("PRAGMA quick_check").fetchone()[0] == "ok"
n, t = db.execute("SELECT COUNT(*), COALESCE(MAX(title),'') FROM watchlist").fetchone()
assert n == int(sys.argv[2]) and t == "ONE PIECE", (n, t)
PY
}
data_intact 1
assert_ok "application data intact after seed" $?

manifest() { # manifest <out.json> <version> <sha> <seq>
  python3 - "$1" "$2" "$3" "$4" <<'PY'
import json, sys, time
out, ver, sha, seq = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])
now = int(time.time())
m = {
    "version": ver, "target_os": "linux", "target_arch": "x86_64",
    "asset_name": f"zenkai-{ver}-linux.tar.bin",
    "asset_url": "https://releases.zenkai.invalid/asset.bin",
    "sha256": sha, "issued_at_unix": now - 60,
    "expires_at_unix": now + 3600, "manifest_seq": seq,
}
open(out, "w").write(json.dumps(m, separators=(",", ":")))
PY
}
sign() { # sign <key> <manifest> <out-sig>
  cargo run --manifest-path "$ROOT/Cargo.toml" --release -q -p zenkai-core \
    --example update_sign "$1" "$2" > "$3"
}

# ------------------------------------------------------------- tamper test ---
step "Tampered manifest rejected before installation"
manifest "$WORK/tampered.json" "$NEW_VER" "$sha_b" 1
sign "$WORK/signing.key" "$WORK/tampered.json" "$WORK/tampered.sig"
python3 -c "
import json
m = json.load(open('$WORK/tampered.json'))
m['version'] = '9.9.9'   # flip after signing
open('$WORK/tampered.json','w').write(json.dumps(m, separators=(',',':')))
"
set +e
"$WORK/app/zenkai-desktop" --apply-update --manifest "$WORK/tampered.json" \
  --signature "$WORK/tampered.sig" --asset "$WORK/zenkai-$NEW_VER" \
  --data-dir "$DATA" > "$WORK/tamper_out.txt" 2>&1
assert_ok "tampered manifest rejected" $? ne0
set -e
expect_contain "tamper error mentions signature verification" "$WORK/tamper_out.txt" "signature verification failed"
data_intact 1; assert_ok "data intact after tamper rejection" $?
test "$(sha256sum "$WORK/app/zenkai-desktop" | cut -d' ' -f1)" = "$sha_a"
assert_ok "binary untouched after tamper rejection" $?

# ------------------------------------------------------- sha mismatch test ---
step "Artifact SHA-256 mismatch rejected before installation"
manifest "$WORK/badsha.json" "$NEW_VER" "$sha_a" 1   # declares sha of the OLD build
sign "$WORK/signing.key" "$WORK/badsha.json" "$WORK/badsha.sig"
set +e
"$WORK/app/zenkai-desktop" --apply-update --manifest "$WORK/badsha.json" \
  --signature "$WORK/badsha.sig" --asset "$WORK/zenkai-$NEW_VER" \
  --data-dir "$DATA" > "$WORK/badsha_out.txt" 2>&1
assert_ok "SHA-256 mismatch rejected" $? ne0
set -e
test "$(sha256sum "$WORK/app/zenkai-desktop" | cut -d' ' -f1)" = "$sha_a"
assert_ok "binary untouched after SHA mismatch" $?

# --------------------------------------------------------- downgrade test ----
step "Unauthorized downgrade rejected"
manifest "$WORK/downgrade.json" "1.2.1" "$sha_b" 1
sign "$WORK/signing.key" "$WORK/downgrade.json" "$WORK/downgrade.sig"
set +e
"$WORK/app/zenkai-desktop" --apply-update --manifest "$WORK/downgrade.json" \
  --signature "$WORK/downgrade.sig" --asset "$WORK/zenkai-$NEW_VER" \
  --data-dir "$DATA" > "$WORK/downgrade_out.txt" 2>&1
assert_ok "downgrade rejected" $? ne0
set -e
expect_contain "downgrade error mentions version policy" "$WORK/downgrade_out.txt" "downgrade or non-newer"

# ------------------------------------------------------- invalid signature ---
step "Invalid (garbage) signature rejected before installation"
manifest "$WORK/badsig.json" "$NEW_VER" "$sha_b" 1
printf 'not-a-valid-ed25519-signature' > "$WORK/badsig.sig"
set +e
"$WORK/app/zenkai-desktop" --apply-update --manifest "$WORK/badsig.json" \
  --signature "$WORK/badsig.sig" --asset "$WORK/zenkai-$NEW_VER" \
  --data-dir "$DATA" > "$WORK/badsig_out.txt" 2>&1
assert_ok "invalid signature rejected" $? ne0
set -e
test "$(sha256sum "$WORK/app/zenkai-desktop" | cut -d' ' -f1)" = "$sha_a"
assert_ok "binary untouched after invalid-signature rejection" $?

# --------------------------------------------------------- upgrade success ---
step "Successful signed upgrade v$OLD_VER -> v$NEW_VER"
manifest "$WORK/upgrade.json" "$NEW_VER" "$sha_b" 1
sign "$WORK/signing.key" "$WORK/upgrade.json" "$WORK/upgrade.sig"
set +e
"$WORK/app/zenkai-desktop" --apply-update --manifest "$WORK/upgrade.json" \
  --signature "$WORK/upgrade.sig" --asset "$WORK/zenkai-$NEW_VER" \
  --data-dir "$DATA" > "$WORK/upgrade_out.txt" 2>&1
assert_ok "signed upgrade applied with passing health check" $?
set -e
cat "$WORK/upgrade_out.txt"
expect_contain "activation log verifies manifest first" "$WORK/upgrade_out.txt" "manifest verified"
test "$(sha256sum "$WORK/app/zenkai-desktop" | cut -d' ' -f1)" = "$sha_b"
assert_ok "active binary is now build B" $?
# A healthy activation removes the rollback backup by design (no rollback needed).
test ! -e "$WORK/app/zenkai-desktop.prev.bak"
assert_ok "healthy activation cleaned up rollback backup" $?

step "Restart survival of the updated installation"
"$WORK/app/zenkai-desktop" --self-check --data-dir "$DATA" > "$WORK/restart.txt" 2>&1
assert_ok "updated app starts and passes self-check" $?
expect_contain "restart reports upgraded version" "$WORK/restart.txt" "version=$NEW_VER"
data_intact 1; assert_ok "application data intact after upgrade + restart" $?

# ------------------------------------------------------------- replay test ---
step "Replayed manifest sequence rejected after successful update"
set +e
"$WORK/app/zenkai-desktop" --apply-update --manifest "$WORK/upgrade.json" \
  --signature "$WORK/upgrade.sig" --asset "$WORK/zenkai-$NEW_VER" \
  --data-dir "$DATA" > "$WORK/replay_out.txt" 2>&1
assert_ok "replayed sequence rejected" $? ne0
set -e
expect_contain "replay rejected by version policy (same version is not newer)" "$WORK/replay_out.txt" "downgrade or non-newer"

# ---------------------------------------------------------- rollback test ----
step "Failed upgrade (unhealthy artifact) triggers automatic rollback"
manifest "$WORK/rollout.json" "$ROLLOUT_VER" "$(sha256sum /bin/false | cut -d' ' -f1)" 2
sign "$WORK/signing.key" "$WORK/rollout.json" "$WORK/rollout.sig"
set +e
"$WORK/app/zenkai-desktop" --apply-update --manifest "$WORK/rollout.json" \
  --signature "$WORK/rollout.sig" --asset "/bin/false" \
  --data-dir "$DATA" > "$WORK/rollout_out.txt" 2>&1
assert_ok "unhealthy update rolled back (nonzero exit)" $? ne0
set -e
expect_contain "rollback message present" "$WORK/rollout_out.txt" "health check failed"
test "$(sha256sum "$WORK/app/zenkai-desktop" | cut -d' ' -f1)" = "$sha_b"
assert_ok "binary restored to build B after rollback" $?
data_intact 1; assert_ok "application data intact after rollback" $?
"$WORK/app/zenkai-desktop" --self-check --data-dir "$DATA" > /dev/null 2>&1
assert_ok "restored installation still starts" $?

# ------------------------------------------------------ concurrency test -----
step "Concurrent update attempts serialized (no installation corruption)"
( cd "$ROOT" && ZENKAI_BUILD_VERSION="$CONC_VER" ZENKAI_UPDATE_PUBLIC_KEY_B64="$PK" \
    cargo build --release -p zenkai-ui )
cp "$ROOT/target/release/zenkai-ui" "$WORK/zenkai-$CONC_VER"
sha_c="$(sha256sum "$WORK/zenkai-$CONC_VER" | cut -d' ' -f1)"
manifest "$WORK/concurrent.json" "$CONC_VER" "$sha_c" 3
sign "$WORK/signing.key" "$WORK/concurrent.json" "$WORK/concurrent.sig"
set +e
"$WORK/app/zenkai-desktop" --apply-update --manifest "$WORK/concurrent.json" \
  --signature "$WORK/concurrent.sig" --asset "$WORK/zenkai-$CONC_VER" \
  --data-dir "$DATA" > "$WORK/conc_out_1.txt" 2>&1 &
pid1=$!
"$WORK/app/zenkai-desktop" --apply-update --manifest "$WORK/concurrent.json" \
  --signature "$WORK/concurrent.sig" --asset "$WORK/zenkai-$CONC_VER" \
  --data-dir "$DATA" > "$WORK/conc_out_2.txt" 2>&1 &
pid2=$!
wait $pid1; c1=$?
wait $pid2; c2=$?
set -e
wins=0; rejects=0
[ "$c1" -eq 0 ] && wins=$((wins+1)) || rejects=$((rejects+1))
[ "$c2" -eq 0 ] && wins=$((wins+1)) || rejects=$((rejects+1))
# Strict mutual exclusion during staging is asserted by the Rust unit test
# (concurrent_stage_attempts_cannot_corrupt_installation). Across real
# processes the loser is rejected either by the install lock or, if it started
# after the winner fully committed, by anti-replay; a benign same-artifact
# re-stage (wins=2) is atomic and leaves a valid installation. The hard
# invariants are: the installation is never corrupt, data is intact, and no
# debris (lock/.tmp/.part) survives.
if [ "$wins" -ge 1 ] && [ "$((wins+rejects))" -eq 2 ]; then
  printf 'PASS: concurrent updates resolved without corruption (wins=%s rejects=%s)\n' "$wins" "$rejects"; PASS=$((PASS+1))
else
  printf 'FAIL: concurrent updates outcome wins=%s rejects=%s\n' "$wins" "$rejects"; FAIL=$((FAIL+1))
fi
if [ "$rejects" -ge 1 ]; then
  grep -qE "another update installation|Replayed or stale" "$WORK/conc_out_1.txt" "$WORK/conc_out_2.txt" \
    && { printf 'PASS: rejected attempt reports lock or anti-replay reason\n'; PASS=$((PASS+1)); } \
    || { printf 'FAIL: rejected attempt did not report a reason\n'; FAIL=$((FAIL+1)); }
fi
test "$(sha256sum "$WORK/app/zenkai-desktop" | cut -d' ' -f1)" = "$sha_c"
assert_ok "active binary is the concurrency-test version after attempts" $?
test ! -e "$WORK/app/zenkai-desktop.update.lock"
assert_ok "install lock released after concurrent attempts" $?
test ! -e "$WORK/app/zenkai-desktop.staging.tmp"
assert_ok "no staging debris after concurrent attempts" $?
data_intact 1; assert_ok "application data intact after concurrent attempts" $?
"$WORK/app/zenkai-desktop" --self-check --data-dir "$DATA" > "$WORK/conc_restart.txt" 2>&1
assert_ok "post-concurrency installation starts" $?
expect_contain "post-concurrency version is $CONC_VER" "$WORK/conc_restart.txt" "version=$CONC_VER"

printf '\n===== E2E summary: %d passed, %d failed =====\n' "$PASS" "$FAIL"
[ "$FAIL" -eq 0 ]

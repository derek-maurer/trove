#!/usr/bin/env bash
# End-to-end remote sync smoke: Hub remote pairing (invite -> request -> approve),
# encrypted Noise/WSS sync, Hub pulling a file from one CLI device, and a second
# CLI device pulling it from the Hub.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

cargo build -q -p trove-hub -p trove-cli

WORK="$(mktemp -d)"
DATA="$WORK/hub-data"
PORT="$(python3 - <<'PY'
import socket
s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()
PY
)"
BASE="http://127.0.0.1:${PORT}"
PASSWORD="trove-sync-smoke-password"
JAR="$WORK/admin-cookies.txt"
HUB_PID=""
PAIR_PID=""

cleanup() {
  [ -n "$PAIR_PID" ] && kill "$PAIR_PID" 2>/dev/null || true
  [ -n "$HUB_PID" ] && kill "$HUB_PID" 2>/dev/null || true
  wait 2>/dev/null || true
  rm -rf "$WORK"
}
trap cleanup EXIT

start_hub() {
  TROVE_HUB_PASSWORD="$PASSWORD" \
  TROVE_DATA_DIR="$DATA" \
  TROVE_BIND=127.0.0.1 \
  TROVE_PORT="$PORT" \
  TROVE_PUBLIC_URL="$BASE" \
  target/debug/trove-hub >"$WORK/hub.log" 2>&1 &
  HUB_PID=$!
  for _ in $(seq 1 100); do
    if curl -fsS "$BASE/api/health" >/dev/null 2>&1; then return 0; fi
    if ! kill -0 "$HUB_PID" 2>/dev/null; then
      echo "hub exited early" >&2; cat "$WORK/hub.log" >&2; exit 1
    fi
    sleep 0.1
  done
  echo "hub did not become healthy" >&2; cat "$WORK/hub.log" >&2; exit 1
}

login_admin() {
  rm -f "$JAR"
  local code
  code="$(curl -sS -o /dev/null -w '%{http_code}' -c "$JAR" \
    --data-urlencode "password=$PASSWORD" "$BASE/login")"
  [ "$code" = "303" ] || { echo "admin login failed: $code" >&2; exit 1; }
}

# Creates an invite and echoes "<nonce> <code_file>".
create_invite() {
  local out="$WORK/invite.json"
  curl -fsS -b "$JAR" -X POST "$BASE/api/v1/admin/invites" > "$out"
  python3 - "$out" "$WORK/code.txt" <<'PY'
import json, sys
data = json.load(open(sys.argv[1]))
assert data["code"].startswith("trove-pair:v3:"), data
open(sys.argv[2], "w").write(data["code"])
print(data["nonce"])
PY
}

# pair_device <dir> <name> <code_file>
pair_device() {
  local dir="$1" name="$2" code_file="$3"
  local log="$WORK/pair-$(basename "$dir").log"
  target/debug/trove-cli pair --dir "$dir" --code-file "$code_file" --name "$name" --platform cli --timeout-secs 60 >"$log" 2>&1 &
  PAIR_PID=$!
  for _ in $(seq 1 80); do
    if curl -fsS -b "$JAR" "$BASE/devices" 2>/dev/null | grep -q "$name"; then break; fi
    if ! kill -0 "$PAIR_PID" 2>/dev/null; then
      echo "pair process exited before request appeared:" >&2; cat "$log" >&2; exit 1
    fi
    sleep 0.1
  done
  local nonce="$4"
  local code
  code="$(curl -sS -o "$WORK/approve.json" -w '%{http_code}' -b "$JAR" -X POST "$BASE/api/v1/admin/pair/$nonce/approve")"
  [ "$code" = "200" ] || { echo "approve failed: HTTP $code" >&2; cat "$WORK/approve.json" >&2; exit 1; }
  if ! wait "$PAIR_PID"; then
    echo "pairing failed:" >&2; cat "$log" >&2; exit 1
  fi
  PAIR_PID=""
  grep -q '^PAIRED ' "$log" || { echo "missing PAIRED output" >&2; cat "$log" >&2; exit 1; }
  echo "paired $name"
}

start_hub
login_admin

# A tiny real PNG file, named so the classifier auto-files it as a Screenshot.
PNG="$WORK/Screenshot 2026-12-30 at 10.42.18.png"
python3 - "$PNG" <<'PY'
import struct, sys, zlib
def chunk(t, d):
    return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
w = h = 16
rows = b"".join(b"\x00" + bytes([229, 138, 43, 255]) * w for _ in range(h))
data = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(data)
PY
EXPECTED_HASH="$(shasum -a 256 "$PNG" | awk '{print $1}')"

# 1) Pair device B (phone) and sync once so it learns the Hub's ledger.
NONCE_B="$(create_invite | awk '{print $1}')"
pair_device "$WORK/phone" "CLI Phone" "$WORK/code.txt" "$NONCE_B"
SYNC_B1="$(target/debug/trove-cli sync --dir "$WORK/phone")"
echo "$SYNC_B1"
echo "$SYNC_B1" | grep -q '^SYNC_OK ' || { echo "phone initial sync failed" >&2; exit 1; }

# 2) Device A (laptop) pairs over the Hub, imports a screenshot, then syncs it up.
NONCE_A="$(create_invite | awk '{print $1}')"
pair_device "$WORK/laptop" "CLI Laptop" "$WORK/code.txt" "$NONCE_A"
IMPORT="$(target/debug/trove-cli import --dir "$WORK/laptop" --file "$PNG")"
echo "$IMPORT"
echo "$IMPORT" | grep -q "hash=$EXPECTED_HASH" || { echo "unexpected content hash" >&2; exit 1; }
echo "$IMPORT" | grep -q 'category=Screenshots' || { echo "screenshot was not classified" >&2; exit 1; }

SYNC_A="$(target/debug/trove-cli sync --dir "$WORK/laptop")"
echo "$SYNC_A"
echo "$SYNC_A" | grep -q '^SYNC_OK ' || { echo "laptop sync failed" >&2; exit 1; }
echo "$SYNC_A" | grep -q 'blobs_to_hub=1' || { echo "Hub did not pull the screenshot from the laptop" >&2; exit 1; }

# 3) The Hub web UI now has the file, auto-filed, downloadable byte-identically.
curl -fsS -b "$JAR" "$BASE/" > "$WORK/home.html"
grep -q 'Screenshot 2026-12-30 at 10.42.18.png' "$WORK/home.html" || { echo "Hub library does not show the synced file" >&2; exit 1; }
grep -q 'cat-screenshots' "$WORK/home.html" || { echo "synced file not filed under Screenshots" >&2; exit 1; }
curl -fsS -b "$JAR" "$BASE/files/$EXPECTED_HASH/download" -o "$WORK/from-hub.png"
cmp -s "$PNG" "$WORK/from-hub.png" || { echo "Hub download is not byte-identical" >&2; exit 1; }
curl -fsS -b "$JAR" "$BASE/devices" > "$WORK/devices.html"
grep -q 'CLI Phone' "$WORK/devices.html" || { echo "phone missing from Hub devices" >&2; exit 1; }
grep -q 'CLI Laptop' "$WORK/devices.html" || { echo "laptop missing from Hub devices" >&2; exit 1; }

# 4) Phone syncs again and pulls the screenshot from the Hub.
SYNC_B2="$(target/debug/trove-cli sync --dir "$WORK/phone")"
echo "$SYNC_B2"
echo "$SYNC_B2" | grep -q '^SYNC_OK ' || { echo "phone pull sync failed" >&2; exit 1; }
echo "$SYNC_B2" | grep -q 'blobs_from_hub=1' || { echo "phone did not pull the screenshot from the Hub" >&2; exit 1; }
target/debug/trove-cli list --dir "$WORK/phone" > "$WORK/phone.json"
python3 - "$WORK/phone.json" "$EXPECTED_HASH" <<'PY'
import json, sys
files = json.load(open(sys.argv[1]))
match = [f for f in files if f["content_hash"] == sys.argv[2]]
assert len(match) == 1, files
f = match[0]
assert f["category"] == "screenshots", f
assert f["local_available"] is True, f
assert f["tags"] == ["screenshot"], f
print("phone has byte-identical screenshot locally, auto-filed and tagged")
PY

# 5) An unpaired vault cannot sync to the Hub.
target/debug/trove-cli init --dir "$WORK/rogue" --device-name "Unpaired" --platform cli >/dev/null
if target/debug/trove-cli sync --dir "$WORK/rogue" --hub "$BASE" > "$WORK/rogue.log" 2>&1; then
  echo "unpaired vault unexpectedly synced" >&2; exit 1
fi

echo "HUB_SYNC_OK"

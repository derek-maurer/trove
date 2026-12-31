#!/usr/bin/env bash
# Live HTTP smoke for Trove Hub: auth, upload, auto-organization, byte-identical
# download, persistence across restart.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

cargo build -q -p trove-hub --bin trove-hub

WORK="$(mktemp -d)"
DATA="$WORK/data"
PORT="$(python3 - <<'PY'
import socket
s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()
PY
)"
BASE="http://127.0.0.1:${PORT}"
PASSWORD="trove-smoke-password"
JAR="$WORK/cookies.txt"
SERVER_PID=""

start_server() {
  TROVE_HUB_PASSWORD="$PASSWORD" \
  TROVE_DATA_DIR="$DATA" \
  TROVE_BIND=127.0.0.1 \
  TROVE_PORT="$PORT" \
  target/debug/trove-hub >"$WORK/hub.log" 2>&1 &
  SERVER_PID=$!
  for _ in $(seq 1 80); do
    if curl -fsS "$BASE/api/health" >/dev/null 2>&1; then return 0; fi
    if ! kill -0 "$SERVER_PID" 2>/dev/null; then
      echo "hub exited early:" >&2; cat "$WORK/hub.log" >&2; exit 1
    fi
    sleep 0.1
  done
  echo "hub did not become healthy" >&2; cat "$WORK/hub.log" >&2; exit 1
}

stop_server() {
  if [ -n "$SERVER_PID" ] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  SERVER_PID=""
}
trap 'stop_server; rm -rf "$WORK"' EXIT

login() {
  rm -f "$JAR"
  local code
  code="$(curl -sS -o "$WORK/login.out" -w '%{http_code}' -c "$JAR" \
    --data-urlencode "password=$PASSWORD" "$BASE/login")"
  if [ "$code" != "303" ]; then
    echo "login failed: HTTP $code" >&2; cat "$WORK/login.out" >&2; exit 1
  fi
}

start_server

curl -fsS "$BASE/api/health" | grep -q '"status":"ok"' || { echo "health payload missing" >&2; exit 1; }

# Unauthenticated library redirects to /login.
code="$(curl -sS -o /dev/null -w '%{http_code}' "$BASE/")"
[ "$code" = "303" ] || { echo "expected 303 for anonymous /, got $code" >&2; exit 1; }

# Build a tiny valid PNG so the web preview is real.
PNG="$WORK/sample.png"
python3 - "$PNG" <<'PY'
import base64, sys
# 2x2 warm-amber PNG generated with Python's zlib (no third-party deps).
import struct, zlib
def chunk(t, d):
    return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
w = h = 8
rows = b"".join(b"\x00" + bytes([229, 138, 43, 255]) * w for _ in range(h))
data = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(data)
PY

login
code="$(curl -sS -o "$WORK/upload.out" -w '%{http_code}' -b "$JAR" \
  -F "files=@$PNG;filename=Screenshot 2026-12-30 at 10.42.18.png;type=image/png" \
  "$BASE/upload")"
[ "$code" = "303" ] || { echo "upload failed: HTTP $code" >&2; cat "$WORK/upload.out" >&2; exit 1; }

curl -fsS -b "$JAR" "$BASE/" > "$WORK/home.html"
grep -q 'Screenshot 2026-12-30 at 10.42.18.png' "$WORK/home.html" || { echo "uploaded file missing from library" >&2; exit 1; }
grep -q 'cat-screenshots' "$WORK/home.html" || { echo "screenshot was not auto-filed" >&2; exit 1; }
grep -q 'screenshot' "$WORK/home.html" || { echo "screenshot auto tag missing" >&2; exit 1; }
HASH="$(python3 - "$WORK/home.html" <<'PY'
import re, sys
m = re.search(r'/files/([0-9a-f]{64})', open(sys.argv[1]).read())
print(m.group(1) if m else "")
PY
)"
[ -n "$HASH" ] || { echo "could not find file hash in library HTML" >&2; exit 1; }

curl -fsS -b "$JAR" "$BASE/files/$HASH/download" -o "$WORK/downloaded.png"
cmp -s "$PNG" "$WORK/downloaded.png" || { echo "download is not byte-identical" >&2; exit 1; }

# Organize via the web UI.
code="$(curl -sS -o /dev/null -w '%{http_code}' -b "$JAR" \
  --data-urlencode "name=Renamed shot.png" "$BASE/files/$HASH/rename")"
[ "$code" = "303" ] || { echo "rename failed: $code" >&2; exit 1; }
code="$(curl -sS -o /dev/null -w '%{http_code}' -b "$JAR" \
  --data "tag=Design&present=true" "$BASE/files/$HASH/tag")"
[ "$code" = "303" ] || { echo "tag failed: $code" >&2; exit 1; }
curl -fsS -b "$JAR" "$BASE/files/$HASH" > "$WORK/detail.html"
grep -q 'Renamed shot.png' "$WORK/detail.html" || { echo "rename did not persist" >&2; exit 1; }
grep -qi 'design' "$WORK/detail.html" || { echo "tag did not persist" >&2; exit 1; }

# Restart the Hub on the same data dir; data and ledger must survive.
stop_server
start_server
login
curl -fsS -b "$JAR" "$BASE/" > "$WORK/home2.html"
grep -q 'Renamed shot.png' "$WORK/home2.html" || { echo "file missing after Hub restart" >&2; exit 1; }
grep -qi 'design' "$WORK/home2.html" || { echo "tag missing after Hub restart" >&2; exit 1; }
curl -fsS -b "$JAR" "$BASE/files/$HASH/download" -o "$WORK/downloaded2.png"
cmp -s "$PNG" "$WORK/downloaded2.png" || { echo "download after restart is not byte-identical" >&2; exit 1; }

echo "HUB_SMOKE_OK"

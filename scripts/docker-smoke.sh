#!/usr/bin/env bash
# Build the Hub image, run it with a data volume, and verify Docker health.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

IMAGE="trove-hub:smoke"
NAME="trove-hub-smoke-$$"
PORT="$(python3 - <<'PY'
import socket
s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()
PY
)"
WORK="$(mktemp -d)"
VOLUME="${NAME}-data"
BASE="http://127.0.0.1:${PORT}"

cleanup() {
  docker rm -f "$NAME" >/dev/null 2>&1 || true
  docker volume rm "$VOLUME" >/dev/null 2>&1 || true
  rm -rf "$WORK"
}
trap cleanup EXIT

echo "Building $IMAGE ..."
docker build -q -t "$IMAGE" .

# Named volume: Docker seeds it from the image's /data ownership (the non-root
# trove user), unlike a root-owned bind mount in this test.
docker run -d --name "$NAME" \
  -p "127.0.0.1:${PORT}:8080" \
  -e TROVE_HUB_PASSWORD=smoke-password-123 \
  -v "$VOLUME:/data" \
  "$IMAGE" >/dev/null

healthy=""
for _ in $(seq 1 60); do
  status="$(docker inspect --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}' "$NAME" 2>/dev/null || echo missing)"
  if [ "$status" = "healthy" ]; then healthy="yes"; break; fi
  if [ "$status" = "unhealthy" ]; then
    echo "container became unhealthy" >&2
    docker logs "$NAME" >&2 || true
    exit 1
  fi
  sleep 1
done
if [ -z "$healthy" ]; then
  echo "container did not become healthy in time" >&2
  docker logs "$NAME" >&2 || true
  exit 1
fi

curl -fsS "$BASE/api/health" | grep -q '"status":"ok"' || { echo "health payload missing" >&2; exit 1; }

# Authenticated page renders inside the container.
curl -sS -o /dev/null -c "$WORK/jar" --data "password=smoke-password-123" "$BASE/login"
curl -fsS -b "$WORK/jar" "$BASE/" | grep -q 'Trove Hub' || { echo "library page did not render" >&2; exit 1; }
curl -fsS -b "$WORK/jar" "$BASE/devices" | grep -q 'Vault ID' || { echo "devices page did not render" >&2; exit 1; }

if docker inspect "$NAME" | grep -q 'unhealthy'; then
  echo "container health is unhealthy" >&2; exit 1
fi

echo "DOCKER_OK"

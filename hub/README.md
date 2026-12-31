# Trove Hub

The Hub is Trove's optional, self-hosted server: a single Rust binary in a Docker container that is both **a trusted vault member** and **a browser client**. It is not required for LAN sync; it adds an always-on storage peer and a web UI.

Current slice: password login, library/search/filters, upload, previews, download, rename/tag/category/star/trash, one-time remote pairing codes with admin approval, persistent ledger + blob store, encrypted `/ws/sync` (Noise XX + ledger + blob push/pull), Docker image. The CLI is the reference device client; native app pair/sync UIs are next.

## Quick start with Docker Compose

```sh
cp .env.example .env
# edit .env: set a long unique TROVE_HUB_PASSWORD
docker compose up -d --build
# open http://127.0.0.1:8080
```

Data lives in the `trove_data` Docker volume (`/data` inside the container): `vault.json`, `identity.json`, `ops.bin`, `blobs/`, `prefs.json`, `policy.json`. Back that volume up if the Hub holds the only copy of anything.

The Hub port is bound to `127.0.0.1` by default. Do **not** expose it directly to the internet.

## HTTPS / remote access

Remote devices need a reachable HTTPS endpoint. Two supported patterns:

1. **Built-in Caddy profile** (public domain + ports 80/443 + DNS pointing at the host):
   ```sh
   # .env: TROVE_DOMAIN=hub.example.com, TROVE_COOKIE_SECURE=true
   docker compose --profile tls up -d --build
   ```
2. **Your own reverse proxy or private overlay network** (Caddy, nginx, Traefik, WireGuard, Tailscale). Terminate TLS in front of the Hub, preserve the `Host` header, and set `TROVE_COOKIE_SECURE=true`.

See [`deploy/HOME_SERVER.md`](../deploy/HOME_SERVER.md) for a home-server deployment checklist (Caddy profile, existing proxy/tunnel, backup command, pairing smoke test, security gaps).

The Hub's login is Argon2id-hashed; sessions are random 256-bit tokens in HttpOnly, SameSite=Strict cookies (in-memory, so a restart logs browsers out). Mutating routes reject cross-origin `Origin` headers, uploads are served with `X-Content-Type-Options: nosniff`, and raw previews carry `Content-Security-Policy: sandbox`.

## Environment

| Variable | Default | Notes |
| --- | --- | --- |
| `TROVE_HUB_PASSWORD` | required | Web login password. No default; startup fails if empty. |
| `TROVE_DATA_DIR` | `./data` (`/data` in Docker) | Vault + blob store + upload inbox. |
| `TROVE_BIND` | `0.0.0.0` | Use `127.0.0.1` outside Docker if no proxy. |
| `TROVE_PORT` | `8080` | Container listen port. |
| `TROVE_COOKIE_SECURE` | `false` | Set `true` behind HTTPS. |
| `TROVE_PUBLIC_URL` | derived from request `Host` / `X-Forwarded-Proto` | Explicit public base URL used in pairing codes; useful behind a tunnel or proxy. |

## Local development

```sh
TROVE_HUB_PASSWORD=dev-password TROVE_DATA_DIR=/tmp/trove-hub TROVE_BIND=127.0.0.1 cargo run -p trove-hub
```

## Tests

```sh
cargo test -p trove-hub       # auth, routes, upload/organize/download/persist, CSRF
bash scripts/hub-smoke.sh     # live HTTP smoke against the compiled binary
bash scripts/docker-smoke.sh  # build image, run container, wait for Docker health
```

## Security notes

- **Trusted Hub for v1.** The Hub is a paired vault member and can read stored files. It relies on HTTPS in transit, encrypted disk / host security at rest, and the web password. Zero-knowledge / envelope encryption is a later option.
- No public share links in v1. Every file route requires a session cookie; `/api/health` and static assets are the only anonymous routes.
- Uploads stream to a random temp file in `inbox/` and are imported with the original display name, so file contents are never held in memory as one buffer.
- The Hub runs as an unprivileged user (`trove`, uid 10001) in the container.

## Remote pairing and sync (implemented)

1. Sign in, open **Devices**, click **Create pairing code**. The signed code is `trove-pair:v3:<base64url cbor>` (~780 chars; legacy `v2:<hex>` is still parsed) and expires in 10 minutes. The page renders it as an inline SVG QR for the phone camera plus the text code for copy/paste.
2. On the device, scan the QR (Android app → **Scan QR code**) or call `POST /api/v1/pair/request` (CLI: `trove-cli pair --dir <dir> --code-file <file> --name ...`) with the code and the new device's public keys. Nothing is trusted yet.
3. The request appears under **Waiting for approval**. Click **Approve** (or `POST /api/v1/admin/pair/{nonce}/approve` with an admin session). The Hub appends a signed `device.paired` op and stores a signed trust bundle.
4. The device polls `GET /api/v1/pair/status/{nonce}`, receives the trust bundle once approved, and verifies it was issued by the Hub key pinned in the invite.
5. Devices connect to `/ws/sync` (WebSocket; `ws://` locally, `wss://` behind Caddy/TLS), run Noise XX using pinned static keys, and speak the sequential framed protocol in `core/trove-core/src/sync.rs`:
   - Hello exchange (vault, device id, vector clock)
   - device → Hub ops, Hub → device ops (HLC-ordered)
   - Hub pulls blobs from the device, then device pulls blobs from the Hub according to its `SyncPolicy` (pinned/auto/on-demand)
   - manifests + 4 MiB chunks + whole-file verification, resumable partials
   - Hub sends `sync_complete`, connection closes.
6. Unknown, unpaired, or revoked device Noise keys are rejected after the handshake with an opaque error before any ledger data is sent. The Hub serialises sync sessions with a lock.

Try it: `bash scripts/hub-sync-smoke.sh` starts a Hub, pairs two CLI devices through the admin API, syncs a screenshot up, and has the second device pull it down byte-identically.

## Next for the Hub

- Native app pair/sync UI (QR scanning, background/foreground lifecycle) using the CLI flow as reference.
- Pairing an existing standalone vault into a Hub vault (vault adoption/merge), and Hub-side device revocation UI.
- Streaming thumbnails/previews, quota/GC reporting, multi-arch image publishing.
- Public share links only as an explicit, opt-in later feature; zero-knowledge/envelope encryption evaluation.

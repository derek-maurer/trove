# Running Trove Hub on a home server (testing / staging)

The current Hub is ready for **internal testing against real apps**: it builds as a Docker image, persists to a volume, serves the web client, and supports one-time remote pairing plus encrypted WSS device sync (proven by `scripts/hub-sync-smoke.sh` with the CLI). It is **not yet production-hardened** — see the checklist at the end.

## What you need

- A home server with Docker Engine + Compose v2 (`docker compose version`).
- Outbound internet during the first build (Rust toolchain base image + crates, Caddy image).
- A persistent Docker volume (Compose creates `trove_data`).
- **A reachable HTTPS address for remote devices.** Pick one:
  1. **Public domain + ports 80/443 forwarded** — the included `caddy` profile gets a Let's Encrypt certificate automatically.
  2. **An existing reverse proxy** (Caddy/nginx/Traefik already on the server) — run only the `hub` service and proxy `https://hub.example.com` → `127.0.0.1:8080`.
  3. **Private overlay / tunnel** (WireGuard, Tailscale, Cloudflare Tunnel, etc.) — run only `hub`, expose it through the tunnel; set `TROVE_PUBLIC_URL` to the HTTPS URL devices will use.
- If the server only needs to be reachable on your LAN for now, run the hub service alone and use `TROVE_PUBLIC_URL=http://<lan-ip>:8080`. Remote/cellular testing will not work until there is a public HTTPS endpoint, and iOS App Transport Security may block plain HTTP in native apps, so HTTPS is strongly preferred.

## Option A — built-in Caddy profile (public domain)

1. Point a DNS record (A/AAAA) for e.g. `hub.example.com` at your home IP and forward TCP 80 + 443 to the server.
2. On the server:
   ```sh
   git clone <your-trove-repo> trove && cd trove
   cp .env.example .env
   ```
3. Edit `.env`:
   ```dotenv
   TROVE_HUB_PASSWORD=<long unique password; 24+ chars>
   TROVE_COOKIE_SECURE=true
   TROVE_DOMAIN=hub.example.com
   TROVE_PUBLIC_URL=https://hub.example.com
   TROVE_HUB_PORT=8080
   ```
4. Start:
   ```sh
   docker compose --profile tls up -d --build
   docker compose ps
   curl -fsS https://hub.example.com/api/health
   ```
5. Open `https://hub.example.com`, sign in, and confirm **Devices** loads.

If another web server already owns ports 80/443, use Option B instead.

## Option B — existing reverse proxy or tunnel

1. Run only the Hub (bound to localhost):
   ```sh
   docker compose up -d --build hub
   ```
2. Reverse-proxy your HTTPS hostname to `http://127.0.0.1:8080`. Preserve the `Host` header and send `X-Forwarded-Proto: https` (Caddy does this by default; nginx example: `proxy_set_header Host $host; proxy_set_header X-Forwarded-Proto $scheme;`).
3. Set in `.env`:
   ```dotenv
   TROVE_COOKIE_SECURE=true
   TROVE_PUBLIC_URL=https://hub.example.com
   ```
   and `docker compose up -d hub` to apply.
4. If using `cloudflared`/`tailscale serve`, point the tunnel at `http://127.0.0.1:8080` and use the public tunnel URL as `TROVE_PUBLIC_URL`.

## Verify device pairing and sync before an app exists

1. Save the pairing code shown at **Devices → Create pairing code** into `pairing-code.txt` on a test machine.
2. Pair the CLI reference client (it polls until you approve):
   ```sh
   cargo run -p trove-cli -- pair --dir ~/trove-test-device \
     --code-file pairing-code.txt --name "Deploy smoke" --platform cli
   ```
3. The request appears under **Waiting for approval** — click **Approve**.
4. Sync:
   ```sh
   cargo run -p trove-cli -- sync --dir ~/trove-test-device
   ```
   Expect `SYNC_OK` and `noise handshake complete with Hub …`.
5. Upload a file in the web UI and run `sync` again; the CLI should pull it (policy allowing). Upload a file via `trove-cli import` then `sync`; the web UI should show it.

For a self-signed/corporate cert, the CLI’s rustls stack will reject it unless the CA is trusted by the OS/webpki store. Use a publicly trusted cert (Caddy/Let’s Encrypt) for the test Hub.

## Backups

The vault lives in the `trove_data` volume at `/data` inside the container (`vault.json`, `identity.json`, `ops.bin`, `blobs/`, `policy.json`, `prefs.json`).

Manual backup from the repo directory (adjust the volume name if your project directory is not `trove`):

```sh
docker run --rm \
  -v trove_trove_data:/data:ro \
  -v "$PWD/backups:/backup" \
  alpine sh -c 'tar czf /backup/trove-hub-$(date +%Y%m%d-%H%M%S).tgz -C /data .'
```

Schedule that with cron/systemd if the Hub holds anything you care about. Losing the volume loses the Hub identity and its copy of the vault.

## Security checklist before exposing it

- Strong, unique `TROVE_HUB_PASSWORD`; the Hub currently has **no login rate-limiting or 2FA**. If exposed to the public internet, put it behind Cloudflare Access / an auth proxy / WireGuard / Tailscale, or restrict source IPs at the firewall, until those are added.
- HTTPS only for anything beyond localhost; keep `TROVE_COOKIE_SECURE=true` and `TROVE_PUBLIC_URL=https://…`.
- Do not publish port 8080 directly; the Compose file binds it to `127.0.0.1` intentionally.
- The Hub is a **trusted vault member** in v1 and can read stored files. Use an encrypted disk/volume on the server and don’t put sensitive data on it until encryption-at-rest policy is settled.
- Sessions live in memory: restarting the Hub logs browsers out; devices re-pairing is not needed, but re-login is.
- Keep the image and host patched. This is a testing/staging setup.

## Not yet built (don’t expect these from the Hub today)

- Native Apple/Android apps (next slice) — the CLI is the reference client right now.
- Login rate limiting, 2FA/passkeys, Hub-side device revocation UI, last-seen presence.
- Pairing an already-existing standalone vault into the Hub vault.
- Multi-arch published images; Docker will build for the server’s architecture, which is fine on x86_64 and should work on 64-bit ARM given enough RAM/time.
- Zero-knowledge storage.

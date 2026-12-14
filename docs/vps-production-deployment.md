# VPS production deployment shape

Status: **Phase 1 infrastructure**. This document defines the production ingress
and network shape for the synthetic VPS portfolio deployment. It is not the
complete release runbook by itself; identity validation, hardened release
images, backup/monitoring, and final exposure validation are later phases of
`docs/vps-release-hardening-plan.md`.

## Deployment decision

Phase 1 supports two ingress modes because the target VPS cohosts other
applications.

### Mode A — self-contained direct Caddy ingress

Use this when MPEx may own VPS TCP 80/443:

```text
Internet
  -> VPS TCP 80/443
      -> mpex caddy
          -> web:3000
          -> dex:5556 only at /dex/*

Private Docker network only:
  web -> api:8080 -> postgres:5432
```

The bundled Caddy service is behind the `self-contained` compose profile so it
does not collide with an existing reverse proxy by default.

### Mode B — existing shared VPS reverse proxy

Use this when another application/proxy already owns 80/443. MPEx starts no
host-published ingress. The existing proxy terminates TLS, routes the MPEx
hostname to `mpex-web:3000`, and routes `/dex/*` to `mpex-dex:5556` over a
shared external Docker network:

```text
Internet
  -> existing VPS proxy
      -> mpex-web:3000
      -> mpex-dex:5556 only at /dex/*

Private Docker network only:
  web -> api:8080 -> postgres:5432
```

`docker-compose.prod.shared-edge.yml` attaches only `web` and `dex` to that
shared edge network. Postgres and the API remain internal to the MPEx project.
The external proxy must provide the same security behavior documented for the
bundled Caddy ingress: HTTPS, HTTP redirect, HSTS, correct Host/scheme
forwarding, and anti-spoofed `X-Forwarded-*` headers.

Postgres, the API, the web server, and Dex are never published on host ports by
the production compose files. Docker `expose` entries are container-network
metadata only; they do not bind ports on the VPS. Seq and Jaeger are omitted
from this always-on production shape rather than exposed or half-configured.

Cloudflare Tunnel/proxying remains a possible future ingress decision, but it is
not the implemented Phase 1 path.

## Files

| File | Purpose |
|---|---|
| `docker-compose.prod.yml` | Standalone production compose project; does not inherit the dev port bindings from `docker-compose.yml`. |
| `docker-compose.prod.shared-edge.yml` | Optional override that exposes `web`/`dex` only to an operator-managed external Docker edge network. |
| `deploy/Caddyfile` | Optional self-contained ingress: HTTPS termination, HTTP->HTTPS redirect, HSTS, reverse-proxy routes, forwarding-header posture. |
| `dex/config.prod.template.yaml` | Production Dex template with persistent SQLite storage and no development users/clients. |
| `deploy/render-dex-config.sh` | One-shot renderer that turns operator env values into private Dex config. |
| `.env.prod.example` | Copyable operator env template. Real values belong in `.env.prod.local`, which is gitignored. |

## VPS firewall expectations

At the VPS or cloud firewall layer:

- allow inbound TCP 80 and 443 for the chosen HTTPS ingress/ACME path;
- allow inbound SSH only from operator-approved sources;
- deny all other unsolicited inbound traffic;
- allow outbound DNS, NTP, HTTP/HTTPS for package/image fetches, ACME, and the
  optional rate-index import.

Docker can bypass some host-local firewall conventions when publishing ports,
so the application-level posture is stronger: this compose project publishes
only Caddy. Still verify the actual VPS externally after deployment; do not
treat the compose file as a substitute for a port-exposure scan.

## Operator setup

On the VPS checkout:

```bash
cp .env.prod.example .env.prod.local
```

Edit `.env.prod.local`:

1. Set `MPEX_DOMAIN` to the public hostname, without scheme or trailing slash.
2. Set `MPEX_TLS_EMAIL` for the ACME account.
3. Generate independent hex secrets:

   ```bash
   openssl rand -hex 32   # POSTGRES_PASSWORD
   openssl rand -hex 32   # SESSION_SECRET
   openssl rand -hex 32   # DEX_MPEX_SVC_SECRET
   ```

4. Choose unique admin/viewer email addresses and strong unique passwords.
   Do not use `admin@mpex.dev`, `viewer@mpex.dev`, or the development
   username+`123` password pattern.
5. Generate each bcrypt password hash:

   ```bash
   docker run --rm -it caddy:2.10.2-alpine caddy hash-password
   ```

   Then base64-encode the printed hash before putting it in the env file:

   ```bash
   printf '%s' '<bcrypt-hash>' | base64 -w0
   ```

   Base64 encoding is required because bcrypt hashes contain `$`, which Docker
   Compose interpolates in env files. Store the encoded value in
   `DEX_ADMIN_PASSWORD_HASH_B64` or `DEX_VIEWER_PASSWORD_HASH_B64`.

Build the service images once:

```bash
docker compose -f docker-compose.prod.yml --env-file .env.prod.local build
```

Start in the ingress mode that matches the VPS.

**Mode A — MPEx-owned direct Caddy ingress:**

```bash
docker compose -f docker-compose.prod.yml \
  --env-file .env.prod.local \
  --profile self-contained up -d
```

Caddy must be reachable from the public internet on ports 80 and 443 for normal
HTTP/TLS-ALPN certificate issuance. DNS for `MPEX_DOMAIN` must point at the VPS
before the first public startup.

**Mode B — existing shared VPS reverse proxy:**

```bash
docker network create vps_edge 2>/dev/null || true
# Attach the existing proxy container/network according to its own runbook.
# If that proxy already uses a different shared network name, set
# VPS_EDGE_NETWORK=<name> in .env.prod.local instead of creating vps_edge.
docker compose \
  -f docker-compose.prod.yml \
  -f docker-compose.prod.shared-edge.yml \
  --env-file .env.prod.local up -d
```

Then configure the existing proxy to route:

- `https://<MPEX_DOMAIN>/` → `http://mpex-web:3000`
- `https://<MPEX_DOMAIN>/dex/*` → `http://mpex-dex:5556` while preserving the
  original `/dex/...` request path (do not strip the prefix)

When the existing shared proxy is also Caddy, the equivalent site shape is:

```caddyfile
<MPEX_DOMAIN> {
	encode zstd gzip

	@dex path /dex /dex/*
	handle @dex {
		reverse_proxy mpex-dex:5556
	}

	handle {
		reverse_proxy mpex-web:3000
	}

	header {
		Strict-Transport-Security "max-age=31536000; includeSubDomains"
		X-Content-Type-Options "nosniff"
		X-Frame-Options "DENY"
		Referrer-Policy "no-referrer"
		Permissions-Policy "camera=(), microphone=(), geolocation=(), payment=()"
		-Server
	}
}
```

Do not configure Caddy `trusted_proxies` for untrusted client traffic: the same
anti-spoofed forwarding-header requirement described below applies to the
shared proxy. Other proxy implementations can be used when they provide the
same routing, TLS, HSTS, and header behavior.

Inspect either mode with the same compose file combination used at startup,
for example:

```bash
docker compose -f docker-compose.prod.yml --env-file .env.prod.local ps
```

## Startup and seeding behavior

`db-seed` is a deliberate one-shot service using the API image. It:

1. applies sqlx migrations;
2. loads the source-controlled synthetic/demo catalog seed;
3. skips `seed/002_dev_principals.sql` through `SEED_EXCLUDE_FILES`;
4. inserts only the operator-supplied bootstrap grants from
   `SEED_BOOTSTRAP_GRANTS`;
5. exits successfully.

The long-lived `api` service starts only after `db-seed` completes and runs
without `RUN_SEED`. Recreating containers therefore does not continuously
refresh development identities. There is no `mpex-ci` client or admin grant in
the production Dex configuration.

Bootstrap grants are convergence-only inserts, not a complete account lifecycle.
They do not remove old grants when an email changes; revoke stale grants through
the admin UI/API as part of the Phase 2 identity work.

To intentionally re-run catalog seed convergence while the stack is already up:

```bash
docker compose -f docker-compose.prod.yml --env-file .env.prod.local run --rm db-seed
```

Seed convergence updates draft source only. Published artifact history remains
immutable; publish/promote deliberately through the normal rules workflow. A
fresh database therefore intentionally starts with draft demo content and no
publication. After the first deployment, sign in as the private admin, review
the working set, and create the initial publication before treating viewer
evaluation behavior as activated demo content.

## Dex configuration rendering

The `dex-config` one-shot service renders `dex/config.prod.template.yaml` into
the private `dex_config` Docker volume, owned by the Dex container user. Dex
uses persistent SQLite storage in the private `dexdata` volume. Rendering fails
closed if admin/viewer emails or hashes are identical, or if development
`@mpex.dev` identities are reused.

If the domain or bootstrap identity values change, re-render explicitly:

```bash
docker compose -f docker-compose.prod.yml --env-file .env.prod.local up -d --force-recreate dex-config
docker compose -f docker-compose.prod.yml --env-file .env.prod.local up -d dex
```

Rendering does not rotate passwords by itself. Password rotation and account
revocation are Phase 2 scope.

## HTTPS, headers, and forwarded identity

- The chosen ingress terminates TLS and redirects HTTP to HTTPS.
- HSTS is emitted only at the TLS terminator:
  `Strict-Transport-Security: max-age=31536000; includeSubDomains`.
- Web sessions use `SESSION_SECURE=1`.
- `CORS_ORIGIN`, `OIDC_ISSUER`, and `OIDC_REDIRECT_URI` are HTTPS URLs derived
  from `MPEX_DOMAIN`.
- Browser traffic enters the web BFF; the browser does not need a direct API
  endpoint.
- Authentication redirects use the canonical origin derived from the configured
  HTTPS `OIDC_REDIRECT_URI`, not the container-facing request origin. This keeps
  login/logout redirects on the public hostname when the app runs behind a
  reverse proxy.
- The bundled Caddy ignores client-supplied `X-Forwarded-*` headers unless
  trusted proxies are configured and then sets forwarding headers itself.
  Self-contained compose therefore defaults `RATE_LIMIT_TRUST_XFF` to `1`. The
  shared-edge override fails closed with `0` because the external proxy's header
  behavior is unknown; after verifying that the shared proxy provides the same
  anti-spoofing guarantee, the operator may intentionally set
  `RATE_LIMIT_TRUST_XFF=1` in `.env.prod.local`. With `0`, the API keys buckets
  by the direct proxy peer rather than attacker-controllable headers.

## Operational limits in this phase

The compose file applies small-VPS container memory/CPU limits, restart
policies, healthchecks, and bounded Docker JSON logs (`10m` x `3` files per
service). These limits protect cohosted applications from ordinary accidents;
they are not a substitute for host-level monitoring or the abuse validation
planned for Phase 5.

## Validation checklist

Before exposing the VPS to users:

```bash
# Compose interpolation/schema validation
docker compose -f docker-compose.prod.yml --env-file .env.prod.local config --quiet

# Service state; only caddy should show host-port bindings
docker compose -f docker-compose.prod.yml --env-file .env.prod.local ps

# HTTPS/HSTS and HTTP redirect
curl -Ik "https://${MPEX_DOMAIN}/"
curl -I "http://${MPEX_DOMAIN}/"

# Dex discovery through the ingress path
curl -fsS "https://${MPEX_DOMAIN}/dex/.well-known/openid-configuration"

# Login initiation should redirect to the same public HTTPS issuer
curl -Ik "https://${MPEX_DOMAIN}/auth/login"
```

From a host outside the VPS, confirm connection attempts to PostgreSQL, API,
Dex, Seq, and Jaeger ports fail or are filtered, especially 5432, 8080, 5556,
5341, 16686, 4317, and 4318. A successful HTTPS response from 443 must not
imply those internal ports are open.

## Known Phase 1 boundary

This phase creates the deployable network and boot shape. It does not claim the
whole release is finished: image non-root hardening, immutable release tags,
backup/restore, monitoring, external scans, authorization smoke evidence, and
portfolio closeout remain explicitly planned in the parent megaplan.

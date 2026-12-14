# Secure VPS portfolio release hardening plan

Status: in progress — Phase 1 implementation started 2026-12-14
Date: 2026-12-09
Parent ticket: MPE-433

## Objective

Deploy MPEx on a VPS alongside other applications as a public proof-of-concept and resume/portfolio project, while securing and operating it as though it were a live internet-facing product.

The deployment is a **single-tenant synthetic demonstration**, not a production mortgage decisioning system and not a source of real pricing, credit, or lending advice.

## Confirmed release scope

In scope:

- Publicly reachable portfolio/demo deployment.
- Internet-facing authentication, authorization, audit, rate limiting, TLS, secure cookies, and network segmentation.
- Synthetic rules/catalog/pricing content only.
- A viewer-oriented demo path, with pricer/admin access kept private.
- Reproducible release images and a simple rollback path.
- Backup/restore, monitoring, and an operator runbook appropriate for one VPS.
- Abuse controls for CPU-intensive evaluation endpoints.

Out of scope for this release:

- Agency-certified or compliance-approved credit policy.
- Real investor guidelines, rate sheets, or production mortgage pricing.
- Multi-tenant SaaS isolation or tenant governance.
- LOS/DU/LPA/GUS production integrations.
- High availability, multi-region failover, or formal enterprise compliance certification.
- Public exposure of Postgres, Seq, Jaeger, or internal service ports.

## Current risk posture

MPEx already has strong application-layer controls: OIDC authentication, role-based authorization, PII rejection on evaluation payloads, hash-chained audit events, rate limits, request-size limits, security headers, immutable artifact history, dependency scanning, secret scanning, SonarQube, CI, and E2E coverage.

The current deployment shape is still development-shaped:

- `docker-compose.yml` publishes Postgres, the API, and Dex directly on host ports.
- `dex/config.dev.yaml` uses memory storage, localhost issuer/callbacks, static weak development users, and development credential patterns.
- `RUN_SEED=1` seeds development principals as well as demo content.
- Runtime images do not specify non-root users.
- The web Dockerfile has an `npm ci || npm install` fallback that can hide lockfile drift.
- There is no production ingress topology, release-image pipeline, backup drill, rollback procedure, or VPS operations runbook.
- Viewer-visible evaluation is useful for the demo but can consume significant CPU if abused.

## Target deployment shape

```text
Internet
  -> Cloudflare proxy/tunnel or VPS reverse proxy
      -> web:3000
      -> dex:5556/dex or auth.<domain>   # only if Dex remains the IdP

Private container network only:
  web -> api:8080 -> postgres:5432

Private/admin-only observability:
  Seq and Jaeger through SSH tunnel, Cloudflare Access, or no exposure
```

Only inbound TCP 80/443 should be publicly reachable when a traditional reverse proxy is used. With Cloudflare Tunnel, even those may not need direct exposure. SSH should already be hardened at the VPS level and is outside this repository's application scope.

## Threat and abuse model

The release should defend against the realistic abuse cases for a public portfolio deployment:

1. Internet scanning and credential attacks against default/dev accounts.
2. Unauthorized artifact mutation or admin access.
3. Public exposure of Postgres, API internals, Dex, Seq, or Jaeger.
4. CPU/memory exhaustion through repeated evaluation requests.
5. Excess response sizes or request bodies affecting the VPS and cohosted applications.
6. Accidental submission of PII despite a synthetic-data demo boundary.
7. Secret leakage through config, logs, images, or committed files.
8. Dependency/image supply-chain compromise.
9. Disk exhaustion from logs, backups, Docker layers, or observability data.
10. Loss or corruption of demo content without a tested restore/reset path.

## Cross-cutting requirements

- No real borrower PII anywhere in the deployment or demo scripts.
- Keep local development workflows working; production hardening must not make dev compose unusable.
- Preserve existing CI gates and add release-specific gates rather than weakening checks.
- Demo content must be visibly labeled synthetic/representative.
- Production runtime should not continuously reseed development identities.
- Every phase must leave the system deployable and rollback-capable.
- Document any accepted security risk with owner, rationale, and review trigger.

## Phase 1 — Production ingress, network segmentation, and compose hardening

### Scope

- Add a production deployment compose overlay or equivalent deployment configuration.
- Put Caddy, Traefik, nginx, or Cloudflare Tunnel in front of the web app.
- Expose only the reverse proxy publicly; keep Postgres, API, Seq, Jaeger, and internal Docker service ports private or localhost-only.
- Proxy Dex only when Dex remains the chosen IdP.
- Configure HTTPS, HSTS at the proxy, secure cookies, correct public hostnames, and correct forwarded-header behavior.
- Set `SESSION_SECURE=1` and production HTTPS `CORS_ORIGIN`, `OIDC_ISSUER`, `OIDC_REDIRECT_URI`, and related URLs.
- Configure application/proxy rate limits intentionally; use `RATE_LIMIT_TRUST_XFF=1` only when the proxy overwrites client-supplied XFF.
- Add container restart policies, healthchecks, memory/CPU constraints where supported, and log-size limits.
- Split one-time demo-content seeding from steady-state boot; steady-state production should not run development principal seeding.
- Document VPS firewall expectations without weakening the application-level network posture.

### Acceptance criteria

- From outside the VPS, only the intended ingress endpoint is reachable.
- Postgres, API, Dex internals, Seq, and Jaeger are not publicly reachable.
- HTTPS works end-to-end; secure cookies and HSTS are present.
- The web app can authenticate and use the private API path.
- Docker service recreation does not lose Postgres data.
- Steady-state boot does not create or refresh weak development identities.
- Local dev compose still works.

## Phase 2 — Production identity and demo access

### Scope

- Decide whether to use hardened self-hosted Dex or an external/real IdP.
- If Dex remains, create production config with HTTPS issuer, persistent storage, correct redirect URIs, strong secrets, and no development credential pattern.
- Remove or replace all default dev users and role grants in the public deployment.
- Create the minimum necessary identities:
  - private admin identity;
  - optional private pricer identity;
  - optional public/shareable viewer demo identity.
- Remove the long-lived `mpex-ci` admin client from the public deployment unless deployment automation truly requires it; if required, scope it tightly and protect the secret.
- Consider Cloudflare Access, IP restrictions, or an additional private login path for admin access.
- Document account provisioning, revocation, rotation, and demo-access instructions.

### Acceptance criteria

- Known dev credentials such as `admin@mpex.dev` cannot authenticate or hold grants.
- Viewer can read and evaluate approved demo scenarios but cannot mutate artifacts or view admin/audit surfaces.
- Pricer/admin mutation surfaces are private and least-privilege.
- OIDC issuer, audience, JWKS, redirect URIs, secure cookies, and logout behavior work over HTTPS.
- No service account has broader rights than its deployment purpose requires.
- Secrets are unique to the VPS and different from local development secrets.

## Phase 3 — Hardened images, release pipeline, and rollback

### Scope

- Update API and web images to run as non-root users.
- Remove the web Dockerfile's `npm install` fallback; release builds must use lockfile-faithful `npm ci`.
- Pin base-image versions/digests where practical and document the update process.
- Add image healthchecks and minimize unnecessary runtime packages/files.
- Add CI or scripted release-image builds for API and web.
- Add container vulnerability scanning with Trivy, Grype, Docker Scout, or an equivalent tool.
- Publish or otherwise preserve immutable release images/tags.
- Add a simple deploy script/runbook using tagged images rather than building mutable code on the VPS.
- Document and test rollback to the prior image/database-compatible release.
- Run smoke tests and a small release-mode performance check against the built artifacts.

### Acceptance criteria

- API and web containers run as non-root.
- Image builds fail on lockfile drift.
- Release images are immutable and traceable to a git commit.
- Image scan results are archived; critical/high findings are fixed or explicitly risk-accepted.
- Deployment can roll forward and rollback without ad hoc rebuilds on the VPS.
- Smoke tests pass against release images.
- Existing cargo/web/audit/gitleaks/SonarQube CI gates remain green.

## Phase 4 — Backup, monitoring, and operations runbook

### Scope

- Add Postgres backup automation appropriate for a small VPS.
- Copy backups off-host or document a manual off-host copy process.
- Perform and document one real restore drill.
- Bound Docker/container/application log growth.
- Configure uptime monitoring for the public web URL.
- Configure basic VPS/container CPU, memory, and disk alerting or documented checks.
- Keep Seq/Jaeger private; alternatively omit them from the always-on public deployment if they are not needed.
- Document deploy, rollback, backup, restore, secret rotation, certificate renewal, incident response, and demo reset/reseed procedures.
- Use seed/publish convergence validation where appropriate so demo content is intentional.

### Acceptance criteria

- A database backup exists on a schedule and one restore has been successfully tested.
- Logs and local artifacts cannot grow without bound.
- Public uptime failure produces a notification or documented detection path.
- The operator can deploy, rollback, rotate secrets, and restore using written steps alone.
- Demo content can be reset without rebuilding the entire VPS.
- Observability tools are not publicly exposed.

## Phase 5 — Security validation, portfolio presentation, and closeout

### Scope

- Run external port/exposure validation against the VPS.
- Run authenticated and unauthenticated smoke checks:
  - unauthenticated API access fails;
  - viewer cannot mutate;
  - admin/pricer are private and authorized;
  - rate limits trigger under repeated evaluation;
  - security headers/TLS/HSTS are correct.
- Run an OWASP ZAP baseline scan or equivalent lightweight dynamic scan.
- Review dependency and image scan exceptions before public exposure.
- Add or verify prominent synthetic/demo labeling in the UI and README.
- Polish portfolio-facing documentation: architecture, threat model, test evidence, performance evidence, screenshots, and explicit scope boundaries.
- Capture final evidence and close out the parent ticket.

### Acceptance criteria

- No unintended service is reachable from the public internet.
- Authorization smoke matrix passes.
- Abuse/rate-limit evidence is captured.
- No unresolved critical/high deployment finding remains without written risk acceptance.
- UI and documentation clearly state that content is synthetic and not real mortgage advice or pricing.
- Final release evidence is posted on the parent ticket.

## Verification matrix

| Risk | Verification |
|---|---|
| Exposed database/internal services | External port scan plus direct curl/connection attempts |
| Dev credential reuse | Attempt dev login; inspect deployed grants/users |
| Weak session/TLS posture | Browser/devtools and curl header checks; SSL scan optional |
| Viewer over-permission | Authenticated viewer mutation attempts return 403 |
| Evaluation abuse | Controlled repeated evaluation test proves throttling/resource containment |
| Image/runtime hardening | Container inspect output proves non-root; scan report archived |
| Data loss | Restore drill onto a scratch database/container |
| Release regression | CI plus release-image smoke tests |
| Demo misinterpretation | UI/README synthetic-content disclaimer review |

## Open decisions

1. Ingress: Caddy, Traefik, nginx, Cloudflare proxy, or Cloudflare Tunnel.
2. Identity: hardened self-hosted Dex or external IdP.
3. Demo access model: public viewer credentials, invite-only viewer, or no persistent public login.
4. Whether the API remains completely private behind the web BFF or receives a controlled public service endpoint.
5. Backup destination: local VPS only is insufficient; choose off-host object storage, another host, or documented manual copy.
6. Whether Seq/Jaeger remain always-on services in the small VPS deployment or are started only when debugging.

## Success definition

This release is successful when a reviewer can visit the public portfolio URL, authenticate into a safe demo path, inspect the product-search/pricing workflow, and understand the engineering controls — while the VPS exposes no unnecessary service, uses no development credentials, withstands ordinary abuse, and can be restored or rolled back using documented procedures.

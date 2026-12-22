# LBA backend (Rust + Postgres)

Design: [`.plans/backend-design-spec.md`](../.plans/backend-design-spec.md). Everything runs in Docker, so it works the same on any computer and in CI.

| Do this | Command (from `backend/`) |
|---|---|
| Start the database | `docker compose up -d db` |
| Create the tables | `docker compose run --rm dev sqlx migrate run --source migrations` |
| Load sample data | `docker compose run --rm dev psql postgres://lba_migrate:dev_only_migrate@db:5432/lba -f db/seed-dev.sql` |
| Run every test | `docker compose run --rm dev cargo test --workspace` |
| Run the API on port 8080 | see `.env.example`; `docker compose run --rm -p 127.0.0.1:8080:8080 -e DATABASE_URL=postgres://lba_app:dev_only_app@db:5432/lba -e READ_DATABASE_URL=postgres://lba_read:dev_only_read@db:5432/lba -e ALLOWED_ORIGINS=http://localhost:5173 -e PUBLIC_SITE_URL=http://localhost:5173 dev cargo run -p server --bin lba-server -- serve` |
| Two servers behind a load balancer (design §15) | `bash scripts/two-server-test.sh` |
| After changing any SQL query | `docker compose run --rm dev cargo sqlx prepare --workspace -- --all-targets` and commit `.sqlx/` |
| Stop and wipe everything | `docker compose down -v` |

## Crates

- `domain`: checked types and rules. No network, no database.
- `db`: the only code that talks to Postgres. Every query is checked against the real tables at compile time.
- `api`: routes, middleware, request and reply shapes.
- `server`: settings, the background worker, and the `lba-server` program (`serve`, `worker`, `migrate`).

## Endpoints (Phase 2)

| Method | Path | What it does |
|---|---|---|
| GET | `/healthz`, `/readyz` | Alive / can reach the database |
| GET | `/api/v1/teams` | Teams |
| GET | `/api/v1/games`, `/api/v1/games/next` | Schedule (paged) / next game |
| GET | `/api/v1/programs`, `/api/v1/programs/{id}/documents` | Open sign-ups / forms to sign |
| POST | `/api/v1/registrations` | Sign up (always replies "check your email") |
| POST | `/api/v1/registrations/confirm` | Email link clicked |
| POST | `/api/v1/guardian/view`, `/api/v1/guardian/consent` | Parent or guardian consent for under-18s |
| POST | `/api/v1/contact` | Contact form |

Every POST needs `Origin` from an allowed site, `Content-Type: application/json` and an `Idempotency-Key` UUID.

# LBA backend (Rust + Postgres)

Design: [`.plans/backend-design-spec.md`](../.plans/backend-design-spec.md). Everything runs in Docker, so it works the same on any computer and in CI.

| Do this | Command (from `backend/`) |
|---|---|
| Start the database | `docker compose up -d db` |
| Create the tables | `docker compose run --rm dev sqlx migrate run --source migrations` |
| Load sample data | `docker compose run --rm dev psql postgres://lba_migrate:dev_only_migrate@db:5432/lba -f db/seed-dev.sql` |
| Run every test | `docker compose run --rm dev cargo test --workspace` |
| Run the API on port 8080 | see `.env.example`; `docker compose run --rm -p 127.0.0.1:8080:8080 -e DATABASE_URL=postgres://lba_app:dev_only_app@db:5432/lba -e READ_DATABASE_URL=postgres://lba_read:dev_only_read@db:5432/lba -e ALLOWED_ORIGINS=http://localhost:5173 -e PUBLIC_SITE_URL=http://localhost:5173 dev cargo run -p server --bin lba-server -- serve` |
| Three servers, one database and file store (design §15, §23) | `bash scripts/two-server-test.sh` |
| After changing any SQL query | `docker compose run --rm dev cargo sqlx prepare --workspace -- --all-targets` and commit `.sqlx/` |
| Stop and wipe everything | `docker compose down -v` |

## Load test

`sh loadtest/run.sh` (10, 100 and 1,000 visitors with k6; design §20).

`sh loadtest/scale-test.sh` checks three servers behind the load balancer (design §21).

## Page cache (Redis)

Public pages are cached in Redis so a crowd watching one game doesn't repeat the same database work (design §17). Start it with `docker compose up -d redis` and give the server `REDIS_URL=redis://redis:6379` (from inside Docker). Without it everything still works, just without the cache.

## Crates

- `domain`: checked types and rules. No network, no database.
- `db`: the only code that talks to Postgres. Every query is checked against the real tables at compile time.
- `api`: routes, middleware, request and reply shapes.
- `server`: settings, the background worker, and the `lba-server` program (`serve`, `worker`, `migrate`, `grant-admin`).

## Endpoints (Phase 2)

| Method | Path | What it does |
|---|---|---|
| GET | `/healthz`, `/readyz` | Alive / can reach the database |
| GET | `/api/v1/teams` | Teams |
| GET | `/api/v1/games`, `/api/v1/games/next` | Schedule (paged) / next game |
| GET, POST | `/api/v1/me/moves` | A player's requests to leave or move teams / ask (`to_team` slug or null) |
| POST | `/api/v1/me/moves/{id}/cancel` | Player cancels an open request |
| GET, POST | `/api/v1/me/guardian-moves`, `/api/v1/me/guardian-moves/{id}` | Guardian sees / approves a child's request |
| GET, POST | `/api/v1/admin/teams/{id}/moves`, `/api/v1/admin/teams/{id}/moves/{move_id}` | Managers see / answer for their team |
| GET | `/api/v1/standings` | Standings for the current program, best first, with each team's next game |
| GET | `/api/v1/photos` | Gallery: every team's photos, newest first (up to 200) |
| GET | `/api/v1/videos[?game_id=]` | Gallery videos and game film (YouTube IDs only), newest first |
| GET | `/api/v1/calendar/league.ics` | Calendar feed: every game |
| GET | `/api/v1/calendar/teams/{slug}.ics` | Calendar feed: one team's games |
| GET | `/api/v1/calendar/me/{token}.ics` | A player's private games feed |
| POST | `/api/v1/me/calendar` | Make (or replace) the private feed link |
| POST | `/api/v1/admin/teams/{id}/players` | Coach adds a signed-up free agent (under 18: parent approves) |
| POST | `/api/v1/admin/teams/{id}/walk-ons` | Coach adds a walk-on by name (18 or older) |
| GET | `/api/v1/programs`, `/api/v1/programs/{id}/documents` | Open sign-ups / forms to sign |
| POST | `/api/v1/registrations` | Sign up (always replies "check your email") |
| POST | `/api/v1/registrations/confirm` | Email link clicked |
| POST | `/api/v1/guardian/view`, `/api/v1/guardian/consent` | Parent or guardian consent for under-18s |
| POST | `/api/v1/contact` | Contact form |

Every POST needs `Origin` from an allowed site, `Content-Type: application/json` and an `Idempotency-Key` UUID.

## Endpoints (Phase 3: accounts and the admin area)

| Method | Path | What it does |
|---|---|---|
| POST | `/api/v1/accounts` | Create an account (always replies "check your email") |
| POST | `/api/v1/accounts/verify` | Email link clicked |
| POST | `/api/v1/accounts/password-reset`, `.../confirm` | Ask for / use a reset link (ends every session) |
| POST | `/api/v1/session`, `/session/end` | Log in / log out |
| POST | `/api/v1/session/two-step` | Code from the authenticator app, or a recovery code |
| GET | `/api/v1/me` | Who is logged in, plus the form token for saves |
| POST | `/api/v1/me/two-step/setup`, `/enable`, `/recovery-codes` | Turn on two-step login; new recovery codes |
| GET | `/api/v1/teams/{slug}/photos`, `/media/{file}` | Team photos (public) |
| * | `/api/v1/admin/...` | Teams, games, ticket caps, rosters, products, programs, forms, admins, photos |

Logged-in saves also need the `x-csrf-token` header. Admin routes need an admin role **and** two-step login passed in this session; changing admins and publishing forms need a code from the last 15 minutes.

## Endpoints (Phase 4: payments)

| Method | Path | What it does |
|---|---|---|
| GET | `/api/v1/shop`, `/api/v1/tickets` | What's for sale, with prices and stock |
| POST | `/api/v1/checkout` | Start paying for a cart (login with a confirmed email required); returns the payment page link |
| GET | `/api/v1/orders`, `/orders/{id}` | Your own orders only |
| POST | `/api/v1/orders/{id}/cancel` | Give up on an unpaid order; stock goes back |
| GET | `/api/v1/me/fees` | Sign-up fees you can pay (yours, or your child's as guardian) |
| POST | `/api/v1/stripe/webhook` | Messages from Stripe; signature checked |
| POST | `/api/v1/dev/test-pay` | Test stand-in only: "pay" your own order |
| GET | `/api/v1/admin/orders` | League admins: recent orders |

Settings: `STRIPE_SECRET_KEY` (test keys only until Phase 5) and `STRIPE_WEBHOOK_SECRET` (`whsec_...`). Leave both empty to use the built-in test stand-in; production refuses that. Sample products and tickets for local testing: `psql ... -f db/sample-shop.sql`; sample tryout, camp and clinic: `db/sample-events.sql`.

## Endpoints (game day)

| Method | Path | What it does |
|---|---|---|
| GET | `/api/v1/games?team=slug` | Schedule, optionally one team's |
| GET | `/api/v1/games/{id}` | Scoreboard, quarter by quarter, box score, leaders, recap once final, game photos (guest names only) |
| POST | `/api/v1/answer` | One-tap In / Out from a reminder email (no login; works until tip-off) |
| POST | `/api/v1/unsubscribe` | "Stop these emails" link from an email (no login) |
| GET/PUT | `/api/v1/me/email-prefs` | A player's game reminder and news email switches |
| GET | `/api/v1/announcements` | League news, plus one team's with `?team=slug` |
| GET/POST | `/api/v1/admin/announcements` | Posts this admin can take down; post a new one (league or own team) |
| DELETE | `/api/v1/admin/announcements/{id}` | Take a post down |
| GET | `/api/v1/me/next-game` | A player's live or next game, with their answer and check-in |
| POST | `/api/v1/games/{id}/checkin` | "I'm here", from an hour before tip-off until the game ends |
| GET | `/api/v1/files` | Public PDF documents (league, plus one team's with `?team=slug`) |
| GET | `/api/v1/admin/uploads` | How recent uploads went: queued, ready or failed |
| POST | `/api/v1/admin/files?title=&team_id=` | Upload a PDF (queued) |
| DELETE | `/api/v1/admin/files/{id}` | Remove a document |
| GET | `/api/v1/leaders` | Top 5 per game this season: points, 3-pointers, free throws (short names) |
| GET | `/api/v1/players/{roster_id}` | An adult player's card: averages, game log, career, highlight |
| PUT/DELETE | `/api/v1/admin/roster/{id}/highlight` | Set or remove a player's highlight clip (their team's admins or the league) |
| GET | `/api/v1/games/{id}/plays` | Every basket in order with the score after it (guest names only) |
| GET | `/api/v1/teams/{slug}` | Roster with short names, season stats, games |
| GET | `/api/v1/teams/{slug}/inside` | The team's own players and managers: whole names, notes, who's in |
| PUT | `/api/v1/games/{id}/availability` | A player says in or out for themselves |
| GET | `/api/v1/me/game-day` | Your teams and the games you can keep score for |
| GET | `/api/v1/games/{id}/scorebook` | Scorekeepers and the two teams' admins |
| POST | `/api/v1/games/{id}/baskets`, `.../baskets/{id}/undo` | Add a 1, 2 or 3; undo one |
| POST | `/api/v1/games/{id}/clock` | Start, next or previous quarter, end; reopen (league admins) |
| * | `/api/v1/admin/games/{id}/scorekeepers`, `/admin/teams/{id}/notes`, `PUT /admin/roster/{id}` | Hand out scorebooks, team notes, numbers, positions, height and weight |
| GET | `/api/v1/admin/teams/{id}/free-agents?program_id=` | Free agent pool: signed up, not on a team |
| GET/POST | `/api/v1/admin/teams/{id}/offers` | A team's offers; send one (players join only by accepting) |
| POST | `/api/v1/admin/offers/{id}/withdraw` | Take back an open offer |
| GET | `/api/v1/me/offers` | Your team offers |
| POST | `/api/v1/me/offers/{id}` | `{"accept": true}` joins the team (under 18: waits for a parent or guardian); `false` declines |
| GET | `/api/v1/me/guardian-offers` | Offers to the players you're the parent or guardian for |
| POST | `/api/v1/me/guardian-offers/{id}` | `{"approve": true}` lets them join; `false` turns it down |
| GET/PUT | `/api/v1/me/body` | Your height and weight |

League schedule tools (design §13e; game changes are league-only, teams ask):

| Method | Path | What |
|---|---|---|
| GET | `/api/v1/admin/calendar?from=&to=` | Games in up to 62 days, with clashes (also the game-day desk) |
| POST | `/api/v1/admin/schedule/preview` | Round-robin schedule from teams and game nights; saves nothing |
| POST | `/api/v1/admin/schedule/check` | Clashes for games as edited |
| POST | `/api/v1/admin/schedule/games` | Save up to 300 games at once, all or nothing |
| POST | `/api/v1/admin/schedule/postpone` | Postpone every scheduled game in a night; tells everyone |
| POST | `/api/v1/admin/games/{id}/requests` | A team admin asks to move, postpone or cancel |
| GET | `/api/v1/admin/schedule/requests` | Requests (league: all; teams: their own) |
| POST | `/api/v1/admin/schedule/requests/{id}` | League approves (the change happens) or declines |
| GET | `/api/v1/admin/games/{id}/history` | Every basket, undone ones too, and every fix with its reason |
| POST | `/api/v1/admin/games/{id}/corrections` | League fixes a basket, with a reason |
| POST | `/api/v1/admin/games/{id}/fix-requests` | Coach asks the league for an exact score fix |
| GET | `/api/v1/admin/scores/fix-requests` | Score fix requests (league: all; coaches: their games) |
| POST | `/api/v1/admin/scores/fix-requests/{id}` | League approves (fix is made) or declines |
| POST | `/api/v1/admin/teams/{id}/game-proposals` | Coach proposes a new game |
| GET | `/api/v1/admin/schedule/proposals` | Game proposals, with clashes for waiting ones |
| POST | `/api/v1/admin/schedule/proposals/{id}` | League approves (game is added) or declines |
| POST | `/api/v1/admin/teams/{id}/videos` | Add a YouTube clip or game film |
| DELETE | `/api/v1/admin/videos/{id}` | Take a video off the site |

Sample games, rosters and baskets for local testing: `psql ... -f db/sample-game-day.sql` (after `seed-dev.sql`).

### Making the first admin

```sh
# 1. Create the account on the website and confirm the email.
# 2. Then, with MIGRATE_DATABASE_URL set:
lba-server grant-admin you@example.com it                      # IT admin (can't be removed from the website)
lba-server grant-admin someone@example.com league            # league admin
lba-server grant-admin coach@example.com team:macomb-bomb-dogs  # team admin
# 3. They log in and must turn on two-step login before doing admin work.
```

New settings: `MFA_ENCRYPTION_KEY` (required in production; `openssl rand -base64 32`) and `MEDIA_DIR` (where uploads are saved on one machine; the container uses `/data/media`, so mount a volume there). For several machines set `MEDIA_STORE=shared` and the `MEDIA_S3_` settings, then run `lba-server move-media` once (steps in `.plans/shared-file-storage-spec.md`).

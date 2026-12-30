# LBA backend design: Rust server + Postgres

_Draft for Ben's review, 2026-12-21 (Ben's decisions folded in, see §14). This covers what Phase 2 builds, and is designed so Phases 3–5 (logins, Stripe, going live) fit without a rewrite._

**How to read this.** Each section opens with a short **In plain words** summary. The numbered rules under it are exact instructions for whoever writes the code (people or agents). A rule marked **[CI]** is checked automatically, so code that breaks it can't be merged.

---

## 0. What matters, in order

1. **Correct.** Never lose a sign-up, never charge twice, never let someone buy negative items to get given money, never sell more than we have, and never let one person see, steal, or change someone else's data.
2. **Safe from tampering.** Nothing a visitor sends is trusted.
3. **Scales.** Thousands of users across the US, plus sudden rushes such as registration opening or game-night tickets.
4. **Simple to run** for a small group of admins.

**Sizing we design for** (written down so we can test against it):

| | Number |
|---|---|
| Accounts | up to 10,000 |
| Normal traffic | under 20 requests a second |
| Rush (registration opens) | 2,000 people in 5 minutes: about 100 saves a second and 500 page-data reads a second at the peak |

One Rust server on a small machine handles thousands of simple requests a second. **The database is the real limit**, so most of this design is about using the database safely and efficiently.

---

## 1. Where things run (scalability across the US)

**In plain words.** The pages are already copied to Cloudflare's hundreds of locations, so they load fast anywhere in the country. Public information that doesn't change minute to minute (schedule, teams, scores) is copied there too. Anything that **saves** something (a sign-up or a purchase) goes to the main servers and database, which sit in one place near Michigan. That place can run **two copies** of the server, so if one fails the other keeps going (one or two at launch is your choice, §14). As the league grows, we add more copies, then read-only copies in other parts of the country.

```
 Phone / computer, anywhere in the US
        │ secure connection (HTTPS)
 ┌──────▼──────────────────────────────────┐
 │ Cloudflare, nearest city                 │  pages, images, cached public data,
 │ attack shield, bot check, rate limits    │  blocks floods before they reach us
 └──────┬──────────────────────────────────┘
        │ only requests the cache can't answer
 ┌──────▼──────── Main region (near Michigan) ──────────────────────┐
 │  Rust server A   Rust server B   (+ more when busy, all identical) │
 │        │ "save" connections   │ "read" connections                │
 │  ┌─────▼─────────────┐   ┌───▼────────────┐                       │
 │  │ Postgres (main)   │──▶│ Postgres copy  │ (Stage 2)             │
 │  └───────────────────┘   └────────────────┘                       │
 │  Background worker: emails, reminders, releasing expired holds   │
 └───────────────────────────────────────────────────────────────────┘
 Stage 3: read-only servers + database copies in West and South regions.
 Stripe ── signed "payment done" messages ──▶ main region only
```

### Why saving servers don't go in every region on day one

A sign-up takes about 5 trips to the database.

- **Server next to the database:** the user's trip to the server (about 50 ms from California) plus 5 × 1 ms ≈ 55 ms.
- **Server in California, database near Michigan:** 5 × 50 ms ≈ 250 ms. That's slower, not faster.

Real speed for far-away users comes from two things: Cloudflare's cache for anything public, and regional **read-only** copies. Databases that accept saves in several regions at once exist, but they cost more and are much more complex. They aren't worth it below about 100,000 users.

**Rule S0:** every save happens in the main region, next to the main database.

### Growth stages

| Stage | When | What we add |
|---|---|---|
| **1. Launch** | Up to a few thousand users | Cloudflare cache, 1–2 Rust servers (§14) and 1 Postgres, all in the main region |
| **2. Busy** | Rushes make pages slow (the slowest 5% of requests take over 0.3 s) | More servers in the same region (automatic), a read-only database copy, a bigger database |
| **3. National** | Many users far away, and reads feel slow | Read-only servers plus database copies in 2–3 more US regions; saves forwarded to the main region |

Costs for each stage get priced and approved by Ben before anything is signed up for (see §14).

### Rules for the servers (S)

- **S1. Servers remember nothing between requests.** Sessions, carts, holds, login-attempt counters and the job list all live in Postgres. Any server can answer any request, and servers can be added or removed at any time.
- **S2. Every server is identical.** They're built from one Docker image, and settings come only from environment variables. No server is special.
- **S3. Health checks.** `GET /healthz` answers "I'm alive". `GET /readyz` answers "I can reach the database". The host only sends traffic to ready servers.
- **S4. Graceful shutdown.** On a stop signal, a server takes no new requests, finishes the ones in progress (up to 25 s), then closes its database connections. With one server, the host starts the new copy and waits for `/readyz` before stopping the old one, so updates have no downtime there either.
- **S5. Region aware.** Each server knows its `REGION` and the `PRIMARY_REGION`. In Stage 3, a server outside the main region forwards any save to the main region, and never saves locally.
- **S6. Host neutral.** Nothing in the code depends on one hosting company. Moving hosts means changing settings, not code.
- **S7. Table changes are never made at server start.** Migrations run as their own deploy step under an advisory lock (§15).

---

## 2. How the code is organised

**In plain words.** The code is split into rooms with locked doors between them. The rules about what counts as valid data live in a room that can't reach the internet or the database at all, so they're easy to test thoroughly. Only one room is allowed to talk to the database.

```
backend/
  Cargo.toml        workspace; shared strict lint settings
  crates/
    domain/    pure rules and types (Email, Cents, PersonName, Registration...). No network, no database.
    db/        all SQL and the database pools. The ONLY code allowed to talk to Postgres.
    api/       web routes, request/response shapes, middleware, permission checks
    payments/  Stripe calls and webhook checking (added in Phase 4)
    jobs/      background worker (starts inside server/, split out only if it grows)
    server/    main.rs: reads settings, builds pools, starts the web server or the worker
  migrations/  numbered SQL files that create and change tables
  tests/       end-to-end, attack and many-at-once tests against a real Postgres
```

**Which room may use which.** `server` → `api`, `jobs` → `db`, `payments` → `domain`. `domain` depends on nothing except small, safe helper crates (`serde`, `thiserror`, `uuid`, `time`, `unicode-normalization`). **[CI]** fails if `domain` ever pulls in `sqlx`, `axum`, `tokio` or `reqwest`.

### What happens to every request, in order

1. **Cloudflare:** secure connection, firewall, bot check, coarse rate limit.
2. **Middleware on our server**, in this order:
   1. request ID
   2. logging
   3. time limit (10 s)
   4. size limit (32 KB by default)
   5. overload protection (§3, C12)
   6. CORS (only our own site)
   7. security headers
   8. load the session
   9. cross-site check on saves (§8, U8)
   10. per-route rate limit
3. **Read the request** into an exact shape. Unknown or extra fields are rejected (§5).
4. **Turn the fields into checked types** (`Email`, `Cents`...). If any check fails, the reply is 422 with a plain list of which fields failed and why.
5. **Permission check:** who are you, and are you allowed on *this* team, season or order (§8, U4).
6. **Do the work** in a single database transaction.
7. **Build the reply** from a dedicated reply shape. Database rows are never sent out directly.
8. **Errors** go through one error type that maps to safe messages (§11).

### Tools

- **Runtime and web:** Tokio's multi-threaded runtime, which spreads work across every processor core. Axum and Tower / tower-http for the web layer.
- **Database:** SQLx (Postgres, with every query checked against the real tables while compiling). No ORM.
- **Everything else:** Serde, `tracing`, `argon2`, `uuid` (v7), `time`, `proptest`, `thiserror`.

Versions are the latest stable at the start of the build, locked in `Cargo.lock`, and checked by `cargo audit` and `cargo deny` in CI.

### Compiler and lint rules [CI]

- `#![forbid(unsafe_code)]` in every crate.
- Clippy denies these: `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, `indexing_slicing`, `await_holding_lock`, `as_conversions`.
- Money code also denies `float_arithmetic` and `arithmetic_side_effects` (all maths must be checked).
- Tests may use `unwrap`. Production code may not.
- `cargo fmt --check`, `clippy -D warnings`, `cargo deny` (known-bad crates, licences, advisories) and `cargo audit` all must pass.

---

## 3. Many people at once (multi-threading, sign-ups and purchases)

**In plain words.** Each server uses every processor core at once, and many servers run side by side. Speed is the easy part. The hard part is **fairness**: when 50 people grab the last 5 tickets in the same second, exactly 5 get them and nobody is charged twice. **The database is the referee.** Every "check, then change" happens as one single step inside the database. The code never reads a value, decides, and writes later.

- **C1. Never block a worker thread.** Slow CPU work (password hashing takes about 50 ms) runs on a separate thread pool, capped at 4 at a time per server. A flood of logins then can't freeze everything else.
- **C2. No shared changeable data in memory** between requests, except the database pools, settings and read-only caches. A lock is never held across an `.await` **[CI: clippy `await_holding_lock`]**.
- **C3. Two connection pools per server.** A **save pool** goes to the main database. A **read pool** goes to the read-only copy (or to the main database in Stage 1). Pool sizes come from settings, and the total across all servers stays under the database's connection limit, using the host's connection pooler. PgBouncer 1.21 or newer (which Neon uses) supports SQLx's prepared statements; confirm the version at setup.
- **C4. Pool wait limit: 3 s.** After that, the reply is 503 "Busy, try again", rather than hanging.
- **C5. Database time limits,** set on the **database login itself** (`ALTER ROLE lba_app SET …`) rather than per connection, because a connection pooler shares connections between users:
  - `statement_timeout = 5s`
  - `lock_timeout = 2s`
  - `idle_in_transaction_session_timeout = 10s`
- **C6. Short transactions.** Never call Stripe, email or any outside service inside a database transaction. Do the database work, commit, then call out. Anything that *must* happen after a commit is written to a job list (outbox) **inside** the same transaction (C11).
- **C7. The only allowed ways to change limited things:**
  - **a. Limited stock** (merch, tickets, roster spots), in one statement:
    `UPDATE inventory SET available = available - $qty WHERE item_id = $id AND available >= $qty RETURNING available`.
    No row back means sold out. Reading first and updating later is banned.
  - **b. One per person** (one active registration per player per season): a **partial** `UNIQUE` index that only covers active statuses (`WHERE status IN ('unconfirmed','pending_payment','confirmed')`), plus `INSERT … ON CONFLICT DO NOTHING RETURNING id`. A player whose unpaid spot expired can then sign up again. A conflict never reveals or returns the existing registration (§6).
  - **c. Several limited things at once** (a cart with 3 items): change or lock rows **in a fixed order** (ascending ID) inside one transaction. Two carts then can't deadlock each other.
  - **d. Order of steps:** create the one-per-person row **first**, and take a limited spot only if that row was actually created. A duplicate attempt then never uses up a spot.
  - _Later, only if a feature needs it:_ a `SERIALIZABLE` transaction with automatic retry on errors `40001` and `40P01`. No current feature needs one, so it isn't built in Phase 2.
- **C8. Holds.** Starting checkout takes stock as a **hold**.
  - The Stripe Checkout page expires after 30 minutes, which is Stripe's shortest expiry. The hold lasts **longer**: the page's expiry plus a 15-minute grace. The page can then never outlive the hold.
  - Paid: the hold becomes a sale.
  - Released only when Stripe's "checkout expired" message arrives, or by the cleanup job after the grace period. Stock is returned **exactly once**, guarded by `UPDATE holds SET status='released' WHERE id=$1 AND status='active'`.
  - If a payment still arrives for a released hold, see P4 (take the stock again, or refund and flag it).
  - Phase 2 charges nothing, so it releases nothing. The cleanup job is switched on in Phase 4.
- **C9. Status only moves forward.** For example: `UPDATE orders SET status='paid' WHERE id=$1 AND status='pending'`, and the code checks that exactly one row changed. A database trigger also refuses illegal moves, such as paid → pending.
- **C10. Double-click and bad-signal protection (idempotency keys).**
  - Every save request carries an `Idempotency-Key`, a random ID the page creates once per form submit and reuses on retries.
  - Table: `idempotency_keys(owner, route, key, request_hash, status, response, created_at)`, unique on (owner, route, key). The owner is the account, or the IP address before logins exist.
  - The "in progress" row is saved and committed in its own short step **before** the real work. A repeat therefore sees it straight away and gets 409 "Still working", instead of waiting.
  - When the work finishes, its reply is stored. Repeats get the stored reply.
  - The same key with a *different* body gets 422.
  - A key stuck "in progress" for over 60 seconds (for example, a server crashed mid-request) may be retried.
  - Keys expire after 24 h.
  - The key is checked **before** the bot check (I6). A "busy, try again" retry then doesn't fail on a used Turnstile token.
- **C11. Background jobs that are never doubled.**
  - Jobs live in a `jobs` table. Workers claim them with `SELECT … FOR UPDATE SKIP LOCKED LIMIT n`, so workers on many servers never grab the same job.
  - Each job has attempts, a maximum and a "try again after" time, and must be safe to run twice.
  - "Sign-up saved" and "send confirmation email" are written in the same transaction, so they can't get out of step.
- **C12. Overload protection.** Each server has a cap on requests in progress. Past it, the reply is a fast 503 with `Retry-After` instead of falling over. The page shows "Busy, trying again…" and retries **with the same idempotency key**, so the retry can't double up.

---

## 4. Database rules

**In plain words.** The database is the last line of defence. Even if the Rust code had a bug, the database refuses bad data on its own. Money is stored in whole cents. Money records are never deleted or rewritten. Every admin change leaves a record of who did what and when.

### Rules for saving (D)

- **D1. Table changes only through migration files.** These are numbered SQL files in `backend/migrations`, reviewed in a PR, and run by the deploy pipeline under a separate migration login. They only move forward. Each change must work while the old code is still running (add first, switch over, remove later), so updates never break the live site.
- **D2. Three database logins with least power:**

  | Login | Can do |
  |---|---|
  | `lba_migrate` | Owns the tables; the only login that can change their structure |
  | `lba_app` | Read, add and update listed tables. Delete only from short-lived tables (sessions, idempotency keys, holds). No structure changes, no `TRUNCATE` |
  | `lba_read` | Read only; used by the read pool |

  Audit and payment-ledger tables are **add-only** for `lba_app`: it can't update or delete them.
- **D3. Every table has the same basics:**
  - `id uuid PRIMARY KEY`, a UUIDv7 made in Rust. It's time-ordered and not a counter, but it does reveal roughly when it was made and is only partly random, so **it is never treated as a secret**: the permission check (U4) is the real protection.
  - `created_at timestamptz NOT NULL DEFAULT now()`
  - `updated_at` set by a trigger
  - every column `NOT NULL` unless a comment gives the reason
- **D4. The rules live in the tables too:**
  - `CHECK` for lengths, ranges and formats
  - money as `bigint CHECK (amount_cents >= 0)`
  - quantities as `CHECK (qty BETWEEN 1 AND 10)`
  - fixed lists as Postgres enums
  - foreign keys `ON DELETE RESTRICT`
  - `UNIQUE` for one-per rules: (season, player), Stripe event ID, idempotency key
- **D5. Money.**
  - Whole cents in `bigint`, with currency fixed to `usd` by a `CHECK`.
  - Totals are worked out in Rust with checked maths and stored line by line.
  - A nightly job confirms that every order's total equals the sum of its lines.
- **D6. Money history is permanent.**
  - Paid orders and their lines are frozen; a trigger refuses changes.
  - Refunds and corrections are new rows in `payment_ledger`, never edits.
- **D7. Times.** Always `timestamptz`, stored in UTC and shown in Michigan time (`America/Detroit`).
- **D8. Text.** Stored only after Rust has trimmed it and normalised its Unicode (NFC), with the same length limits repeated as `CHECK`s. Emails are stored as `citext`, which ignores capitals, with a `UNIQUE` rule.
- **D9. Personal data kept small.**
  - We store only what the league needs: name, email, phone, date of birth (for the adult-age rule), emergency contact and waiver acceptance.
  - Every personal column is listed in `docs/data-inventory.md` with its reason.
  - "Delete my account" blanks the personal fields but keeps money records, which the law requires us to keep.
- **D10. Audit trail.** Every admin change and every money status change writes an `audit_events` row in the **same transaction**: who, what, when, the record IDs and the **names** of the fields changed, and the request ID. It never stores personal values (old or new phone numbers and so on), so deleting an account doesn't conflict with add-only audit rows.
- **D11. Second lock for team admins (Phase 3).**
  - Tables with a `team_id` get Postgres **row-level security**. A team admin's transaction can only see and change rows for their own team, enforced by the database itself.
  - At the start of each transaction, the server runs `SELECT set_config('lba.team_id', $1, true)` and `set_config('lba.role', $2, true)` from the verified session. These calls take parameters and only last for the transaction; `SET LOCAL` can't take parameters.
  - Policies **block by default**: if no team or role is set, no rows match.
  - Public reads use the `lba_read` login, and the job worker its own login, each with its own policies.
  - So even if code forgets a "this team only" filter, the database still blocks it.

### Rules for reading (R)

- **R1. Queries are only written with `sqlx::query!` / `query_as!`.**
  - The SQL is fixed text, checked against the real tables while compiling, and values always travel **separately** from the SQL, so SQL injection is impossible by construction.
  - **[CI]** fails on `sqlx::query(` with anything but a literal string, and on `format!` used to build SQL.
  - Sorting and filtering choices come only from Rust enums mapped to fixed SQL.
- **R2. Fresh reads for anything important.** Anything that decides money, stock or "is my sign-up done?" reads from the **main** database. The read-only copy may be a second or so behind, so it's used only for public lists (schedule, teams, standings), which are also cached at Cloudflare.
- **R3. No unlimited lists.** Every list is paged: at most 100 rows, using "after this item" paging.
- **R4. No `SELECT *`.** Columns are always named, so a new private column (such as a password hash) can never leak by accident **[CI grep]**.
- **R5. Indexes.** Every query an endpoint uses has a matching index, reviewed in the PR. Queries slower than 200 ms are logged and watched.
- **R6. Reply shapes are separate from table rows.** Private fields (password hash, Stripe IDs, admin notes) don't exist in any reply shape, so they can't be sent out.

### Backups

- Use the host's point-in-time restore. Free tiers often keep only hours of history, so launch needs a plan with **at least 7 days**, priced in §14.
- Practise a restore once before going live.

---

## 5. Strict rules for incoming data (every form and API call)

**In plain words.** Nothing typed into the site is trusted. Every value is checked for shape, length and meaning, then turned into a type that can only hold good data, and only then used. Anything unexpected is **rejected, not quietly cleaned up**.

- **I1. Exact shapes only.** Each endpoint has one request shape with `#[serde(deny_unknown_fields)]`. A sneaky extra field such as `"is_admin": true` or `"price": 1` gets the whole request rejected.
- **I2. Size caps.**
  - Bodies: 32 KB by default, 16 KB for forms. Uploads come in Phase 3, with their own rules.
  - Every text field has a maximum length, and every list a maximum count (a cart has at most 20 lines).
- **I3. Checked types** (Rattle-style rule 2). Each type can only be created through its check:

  | Type | Accepts |
  |---|---|
  | `Email` | at most 254 characters, one `@`, no spaces; stored lowercase |
  | `PersonName` | 1–80 characters: letters, accents, spaces and `' - .`; no control characters |
  | `PhoneUs` | a US number, stored as `+1` plus 10 digits |
  | `Cents` | whole, not negative, with checked maths (`checked_add` / `checked_mul` return an error instead of wrapping) |
  | `Quantity` | 1 to 10 |
  | `Slug` | lowercase letters, numbers and single dashes, at most 60 characters |
  | `FreeText` | at most 2,000 characters, normalised, with no control characters except line breaks |
  | IDs | each its own type (`TeamId`, `OrderId`, `SeasonId`…), so the code can't mix one up with another |

- **I4. Reject, don't repair.** The only changes made are trimming spaces and normalising Unicode. Anything invalid gets a 422 that names the field and says what's wrong in plain words.
- **I5. No HTML.** User text is never stored or sent as HTML. The Svelte pages escape text automatically, and `{@html}` stays banned **[CI lint]**.
- **I6. Bot check.** Public forms (sign-up, contact, create account) carry a Cloudflare Turnstile token. It's free, and real people *usually* see no puzzle. The server verifies it before saving anything, right after the idempotency-key check (C10).
- **I8. The one exception: Stripe's webhook.** It has no Origin, CSRF token, idempotency key or Turnstile token, and it contains many fields we don't list. Its **signature** is its proof (P4). It gets its own route that skips I1, I6 and U8, and a 256 KB size limit. Only the fields we need are read from it.
- **I7. Random-input testing.** Every checked type is tested with thousands of random inputs (`proptest`). It must never crash, good values must round-trip, and bad values must never get through.

---

## 6. Sign-ups: exact steps

**In plain words.** A sign-up is saved exactly once, even if someone double-clicks or their phone loses signal halfway. Until logins exist, the person proves the email is theirs by clicking a link we send. Nobody can see or change someone else's sign-up by typing their email. A spot only counts as **paid** when Stripe says so.

`POST /api/v1/registrations`

1. Middleware (§2), then the idempotency key (C10), then the bot check (I6) and rate limits (§10).
2. The request shape: `season_id`, `player { name, email, phone, date_of_birth }`, `emergency_contact { name, phone }`, `signature { typed_full_name, agreed: true, document_ids[] }`.
   - Every form the season requires (waiver, code of conduct…) must be signed (§6a). A missing or out-of-date form: 422.
   - **Age is worked out on the season's start date:**
     - **18 or older:** signs their own forms. The normal flow below applies.
     - **13 to 17:** allowed only with a parent or guardian's consent and the guardian's signature (§6b). The registration waits as `awaiting_guardian`.
     - **Under 13:** can't sign up online. The page says to contact the league. This keeps us clear of the US children's online privacy law (COPPA), which needs a heavier kind of parental check for under-13s. _Ben can change this floor._
3. **No logins yet (Phase 2), so nothing typed in can change saved data.** If the email already belongs to a person, their saved details are **not** updated from this request. Changing details needs a login (Phase 3) or an admin.
4. **One transaction** on the main database:
   1. The season must be `open` and inside its sign-up dates. If not: 409 "Registration is closed".
   2. `INSERT … ON CONFLICT DO NOTHING` (C7b) with status `unconfirmed`.
   3. Only if a row was created: if the season has a cap, take a spot (C7a, C7d). If none are left, roll back with 409 "Season is full".
   4. Add a "send confirm-your-email link" job (C11, U6).
   5. Add an audit row (D10).
   6. Commit.
5. **The reply is always the same:** "Check your email to finish signing up", whether the row was new or already existed. The page can't be used to discover who's registered.
6. **The email link** (single use, 24 hours) moves the registration to `confirmed` if the fee is $0, or to `pending_payment`.
7. **If there's a fee (Phase 4):** the fee becomes an **order** linked to the registration (§7), so a paid order moves its registration to `confirmed` in the same transaction (P4).

### 6a. Signed forms

**In plain words.** Every form someone signs is saved exactly as it read when they signed it, with their typed name, the time and the device. If the waiver wording changes later, we can still prove what each person agreed to.

- **F1. Forms are stored as documents that never change.** The `documents` table holds `(id, kind, version, title, body_text, body_sha256, published_at)` and is add-only (D2). A new wording means a new version; old versions stay forever.
- **F2. A signature records everything needed as proof** under the US e-signature law (ESIGN):
  - who signed: their typed full name, which must match the registration name (case and spaces ignored), and the person ID
  - what they signed: the document ID, version and SHA-256 fingerprint
  - when and how: the time, IP address and browser
  - consent: the "I agree to sign electronically" box ticked
  - the role they signed as: `self` or `guardian`

  Signatures are add-only too.
- **F3. Which forms are needed** is set per season by the league admin (`season_required_documents`). The server checks that every required form is signed **at its current version** before the registration can move past `unconfirmed`.
- **F4.** The signer gets an email copy of what they signed (a job, C11).

### 6b. Players under 18

**In plain words.** A 13–17-year-old can start the sign-up, but nothing is confirmed until a parent or guardian gets their own email, confirms who they are, gives consent and signs the forms themselves.

1. The player's sign-up must include `guardian { name, email, phone, relationship }`. The guardian's email must differ from the player's.
2. The registration is saved as `awaiting_guardian`, and any season spot is taken as for adults (C7). A **single-use guardian link** (U6, 7 days) is emailed to the guardian.
3. Through the link, the guardian:
   1. sees the player's details
   2. gives consent
   3. signs every required form **as guardian** (F2, role `guardian`)

   All of this happens in one transaction, and only then does the registration move on (`confirmed` or `pending_payment`).
4. If the guardian doesn't finish in 7 days, the registration expires and its spot is released (C8 rules: exactly once).
5. Minors' personal data is the most protected class in `docs/data-inventory.md` (D9). Admins see a minor's contact details only for their own team (D11). The minor's own email is never used for marketing.
6. Payment (Phase 4) is made by the guardian, from the guardian's link.

---

## 7. Purchases (merch, tickets, dues, donations; built in Phase 4)

**In plain words.** The browser only ever says "I'd like 2 of item X". The server looks up the price itself, Stripe takes the card on Stripe's own page, and an order is only marked paid when **Stripe's signed message** says so. Card numbers never touch our servers.

- **P1. The browser sends only item IDs and quantities.** It never sends prices, totals, discounts or "paid" flags; I1 rejects them.
  - **Donations:** the browser sends an amount. **The league sets no upper limit.**
  - The only bounds are technical:
    - at least $1, since Stripe won't charge below $0.50
    - at most Stripe's per-payment ceiling, about $999,999.99
    - a whole number of cents (`Cents`, checked maths)
  - Donations of $1,000 or more email Ben a heads-up. They're never blocked.
- **P1a. Ticket caps are set by the admins running each game:**
  - **Who can set them:** the league admin or a team admin of either team in that game. It's an admin action, so it needs two-step login (§9).
  - **What they set:** for each game, `ticket_capacity` (total for sale) and `max_per_order`. Both are whole numbers of at least 1 (`CHECK`). If no capacity is set, tickets aren't on sale.
  - **Changing the capacity** goes through one conditional update, so it can never drop below tickets already sold or held:
    `UPDATE ticket_inventory SET capacity = $new, available = available + ($new - capacity) WHERE game_id = $id AND available + ($new - capacity) >= 0`.
    If no row is changed, the reply is "Can't go below the N tickets already sold or held".
  - **Every change is audited** (D10).
  - Buyers are checked against `max_per_order` on the server, and the stock rules (C7a) still apply.
- **P2. Server steps:**
  1. Load the items from the main database and check each is active and on sale.
  2. Work out line and order totals with checked maths.
  3. Create the order (`pending`), with each line keeping a **copy of the price at that moment**.
  4. Take holds in ascending item-ID order (C7, C8).
  5. Commit.
- **P3. Create the Stripe Checkout page** using our server's prices, with:
  - `client_reference_id = order_id`, and the order ID in metadata
  - Stripe idempotency key = `order_id:attempt_number`. The attempt number goes up each time a new page is needed, because Stripe keeps keys for 24 hours and would otherwise hand back an expired page.
  - expiry of 30 minutes (the hold lasts longer; C8)
  - success and cancel links built on the server from fixed settings, never taken from the request
- **P4. Stripe webhook** (`POST /api/v1/stripe/webhook`, using the I8 exception):
  1. Read the raw body and **verify the `Stripe-Signature`** with our webhook secret, a 5-minute tolerance and a constant-time comparison. Reject anything else.
  2. In **one transaction**:
     1. Insert the Stripe event ID into `stripe_events`, which has a `UNIQUE` rule. If it's already there, roll back and reply OK, because Stripe resends messages. The ID is saved in the same transaction as the payment, so if anything below fails, nothing is saved and Stripe's resend gets a clean second try.
     2. Check that Stripe's amount and currency **equal our stored total**. If not, mark the order "needs review", alert Ben, and don't fulfil it.
     3. Move the order pending → paid (C9), and any linked registration to `confirmed`.
     4. Turn holds into sales. **If a hold was already released**, take the stock again with the conditional update (C7a). If it's gone, mark the order "needs review", refund it automatically through Stripe, and alert Ben.
     5. Add the receipt-email job and an audit row.
  3. Reply quickly. Any error returns a 500, so Stripe tries again.
- **P5. The "thank you" page never marks anything paid.** It asks our server for the order status and shows "Confirming payment…" until Stripe's message has arrived.
- **P6. Refunds:** league admin only, done in Stripe. Stripe's message adds a ledger row (D6).
- **P7. Looking up an order** needs the owner's session or a signed, expiring receipt link. Knowing the order ID alone isn't enough.
- **P8. Nightly check:** compare the day's Stripe payments with our paid orders, and email Ben about any difference.
- **P9. Keys:** Stripe test-mode keys only until Phase 5. Live keys only in the host's secret settings, never in the repo.

---

## 8. Web addresses and links

**In plain words.** Every web address the server accepts has a fixed shape. IDs are long random codes, so nobody can get to "order 1002" by changing "order 1001". Even with a real ID, you still need permission. Links in emails expire and only work once.

- **U1. Fixed list of routes** under `/api/v1/`. Path parts are checked types (`OrderId`, `Slug`…). Anything else gets a plain 404.
- **U2. Query settings** (`?sort=…`) are read into exact shapes with unknown names rejected. Sort and filter values come from fixed lists.
- **U3. IDs are random UUIDv7**, never counting numbers.
- **U4. Permission on every object, inside the query itself:** `WHERE id = $1 AND account_id = $2`. "Not yours" and "doesn't exist" give the same 404, so nobody can probe for what exists.
- **U5. No open redirects.** A `?next=` must start with `/` (not `//`) and match a fixed list of our own pages. Otherwise the visitor goes to the home page.
- **U6. Email links** (confirm email, reset password):
  - The token is 32 random bytes, and **only its fingerprint (SHA-256) is stored**.
  - Reset links expire after 30 minutes; confirmation links after 24 hours.
  - Each works once: `UPDATE … SET used_at = now() WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now()`.
- **U7. The server never fetches a web address a user typed.** Outgoing calls go only to fixed services: Stripe, the email service and Turnstile.
- **U8. Cross-site protection for saves.**
  - CORS allows only our own site (plus `localhost` while building).
  - Every save must have a matching `Origin`, a `SameSite=Lax` session cookie and a CSRF token header.
- **U10. One site, behind Cloudflare.**
  - The pages and the API live on the **same domain**: the site at `lba…` and the API at `api.lba…`, both behind Cloudflare. Hosts' own free addresses (such as `*.pages.dev` and `*.onrender.com`) count as different sites, so login cookies wouldn't be sent, and attackers could skip Cloudflare's shield by calling the server directly.
  - The server accepts traffic **only from Cloudflare** (a Cloudflare Tunnel, or Cloudflare-only addresses plus a shared secret header).
  - It trusts the visitor-IP header (`CF-Connecting-IP`) only from Cloudflare.
  - This makes the domain **required before go-live** rather than optional (about $10–15 a year; Ben's OK needed).
- **U9. Security headers on the pages and the API:** HSTS, CSP (`default-src 'self'; frame-ancestors 'none'`, plus Stripe and Turnstile only where needed), `X-Content-Type-Options: nosniff`, `Referrer-Policy: strict-origin-when-cross-origin`, and `Permissions-Policy`. This also closes the open finding from the Phase 1 test report.

---

## 9. Logins and sessions (built in Phase 3, designed now)

- **Passwords** are hashed with Argon2id (at least 19 MiB memory, 2 passes, 1 thread: OWASP's minimum) on the separate thread pool (C1).
- **Sessions:**
  - A 32-byte random ID in the cookie `__Host-lba_session`, set `HttpOnly; Secure; SameSite=Lax; Path=/`. Only its fingerprint is stored.
  - Sessions last at most 30 days, and end after 7 idle days.
  - A new ID is issued at login and whenever someone's role changes. Logging out deletes the session.
- **Login limits:** 10 failures in 15 minutes per account and per IP address, counted **in Postgres** so every server shares the count. The message is always "Email or password is wrong", never which one.
- **Google sign-in** uses OpenID Connect with PKCE, state and nonce. Apple comes later.
- **Roles:** `player`, `team_admin(team)` and `league_admin`, checked on the server for every request, with the database's row lock (D11) as a second check.
- **Two-step login is REQUIRED for every admin** (decided by Ben, 2026-12-21):
  - **Ways to do it:**
    - a **passkey** (Face ID, fingerprint or a phone's screen lock, using `webauthn-rs`)
    - an **authenticator app** code (TOTP, RFC 6238, 6 digits, 30 s)

    SMS codes are not offered, because SIM-swap attacks make them weak.
  - **Admin powers stay switched off until it's set up.** A person given an admin role can't use any admin page until two-step login is enrolled.
  - **The session remembers it.** Each session records `mfa_verified_at`. Every admin route checks it on the server.
  - **Database second lock:** the database also gets `set_config('lba.mfa', 'true', true)`, and row-level security policies (D11) require it for admin writes.
  - **Re-check for dangerous actions:** refunds, changing roles, ticket caps, deleting anything, and exporting personal data need a fresh check within the last 15 minutes.
  - **Authenticator secrets** are encrypted in the database (AES-256-GCM, key held only in the server's secret settings). A code can't be used twice: the last used time-step is stored. Wrong codes are limited to 5 in 15 minutes.
  - **Recovery:**
    - 10 single-use recovery codes, of which only fingerprints are stored.
    - A lost device is reset by **another** league admin (audited). Ben keeps his own recovery codes somewhere safe offline.
    - _Suggestion:_ a second league admin, so Ben is never the only way back in.

---

## 10. Rate limits

| What | Limit | Counted by | Where |
|---|---|---|---|
| Whole API | Coarse flood limit | IP address | Cloudflare (stops floods before they reach us) |
| Whole API | 20 a second, bursts of 40 | IP address | Each server (memory is fine for a coarse limit) |
| Login, reset password | 10 per 15 minutes | Account **and** IP address | Postgres (shared by all servers) |
| Sign-up, contact form | 3 an hour **per email**; 60 an hour per IP address (loose, so a whole team can sign up together on gym Wi-Fi) | Email and IP address | Postgres |
| Checkout start | 10 per 10 minutes | Account / IP address | Postgres |

Going over a limit gets a 429 with `Retry-After`.

---

## 11. Errors, logs and monitoring

- **One error type.** Each error maps to a safe reply:

  | Error | Reply |
  |---|---|
  | `Validation` | 422 with field list |
  | `NotFound` / `Forbidden` | both shown as 404 |
  | `Conflict` | 409 |
  | `Unauthorized` | 401 |
  | `RateLimited` | 429 |
  | `Busy` | 503 |
  | `Internal` | 500, "Something went wrong. Reference: _request ID_" |

  Internal details go to the logs only, never to the visitor.
- **Logs** are structured, with request IDs. They **never** contain request bodies, passwords, tokens, secrets or full emails (masked as `b***@gmail.com`).
- **Watched numbers:**
  - requests, speed and errors per route
  - database pool use and job queue length
  - active holds
  - webhook failures
- **Alerts to Ben:**
  - a high error rate
  - any webhook failure
  - a nightly money mismatch
  - the site down (an uptime check on `/readyz`)

---

## 12. Testing: what "done" means for each feature

- **T1. Checked types:** unit tests plus thousands of random inputs (I7).
- **T2. Every endpoint, against a real Postgres in CI,** including attack cases:
  - extra fields, wrong types and huge bodies
  - SQL-looking text such as `'; DROP TABLE`
  - another team's or person's IDs
  - negative or zero quantities
  - a price slipped into the body
  - expired or reused email links
- **T3. Many-at-once tests:**
  - 200 buyers at the same moment for 5 items: exactly 5 orders, stock ends at 0 and never goes below.
  - 50 copies of one form submit (same key): exactly 1 row.
  - The same person registering from 2 phones at once: exactly 1 registration.
  - The same Stripe message delivered 10 times at once: paid exactly once.
- **T4. Load test before going live:** 300 mixed requests a second per server, with the slowest 5% under 0.2 s in the main region and no errors other than the designed 429/503.
- **T5. Security:**
  - `cargo audit`, `cargo deny`, the gitleaks secret scan and the SQLx offline query check in CI
  - an OWASP ZAP baseline scan of the local server before going live
- **T6. Migrations:** run from an empty database, and from the previous release.

**Additions to the CI `Backend` job:** a Postgres service container, `cargo sqlx prepare --check`, `cargo deny`, `cargo audit`, and the banned-pattern checks (dynamic SQL, `SELECT *`, the domain crate's imports).

---

## 13. What Phase 2 actually builds

**Built now (all on Ben's PC; nothing online):**

- The workspace, the rooms (§2), the middleware stack, settings, health checks and the error type.
- Checked types with random-input tests.
- Migrations: seasons, teams, rosters, games, people, registrations, events (tryouts, camps, clinics) and bookings, contact messages, idempotency keys, rate-limit counters, email-link tokens, jobs and audit events, with every database rule in §4.
- Bookings for tryouts, camps and clinics follow the same steps as sign-ups (§6).
- Public reads: teams and schedule, with cache headers for Cloudflare.
- Sign-up endpoint (§6). Payments are recorded as owed but not charged yet.
- Contact form.
- Signed forms and the under-18 guardian flow (§6a, §6b). Ticket capacity tables (P1a); the admin screens for them come in Phase 3.
- Docker setup (§16) and the two-server test (§15), both in CI.
- Job worker. Emails are printed to the console; no email service is signed up for.
- All many-at-once and attack tests (T1–T3, T6).
- The home page's "Next game" and "Teams" cards switch from placeholder to real data.

**Built differently from the text above, on purpose (Phase 2 notes):**

- Seasons, tryouts, camps and clinics share one `programs` table, so every sign-up goes through one tested path (instead of separate `seasons`, `events` and `bookings` tables).
- Emails are stored as lowercase `text` with a `CHECK`, rather than `citext`. The rule (D8) is the same, and it avoids a type the query checker can't read.
- The details someone types are kept on the registration itself. A person record is only created or updated after they click the confirm link, which proves the email is theirs (§6 step 3).
- No email service is connected yet. Emails are printed on the developer's screen, and production refuses to start without a real service (Phase 5).
- Two of sqlx's optional parts (MySQL and SQLite) carry advisories. They are never compiled; this is recorded in `backend/.cargo/audit.toml` with a review date, and CI checks it stays true.

## 13a. What Phase 3 actually builds

**Built now (all on Ben's PC; nothing online):**

- Accounts with email + password (Argon2id, at most 4 checks at once per server), email confirmation, password reset that ends every session. Creating an account and asking for a reset never reveal whether an email has an account.
- Sessions in an HttpOnly `__Host-` cookie; only a fingerprint is stored. 30 days at most, 7 days unused. Saves need the form token (`x-csrf-token`). The session ID changes when the two-step code is entered.
- Two-step login with an authenticator app (TOTP). Secrets are encrypted (AES-256-GCM, key from `MFA_ENCRYPTION_KEY`); each code works once; 10 single-use recovery codes. **Admins can't do admin work until it's on**, and changing admins or publishing forms needs a code from the last 15 minutes.
- Login limits counted in Postgres: 10 tries per account and 30 per address every 15 minutes; 6 code tries per account.
- Admin area: teams, games and scores, ticket caps (P1a), rosters (confirmed players only; contact details only for your own team), products, programs, form versions, admins, team photos.
- Row-level security (D11) on teams, games, tickets, rosters, photos, products, roles and forms. The server tells Postgres who is acting in each admin transaction; tests prove a write outside the admin's teams changes nothing even when the server's own check is skipped.
- Photos: type checked from the file's first bytes, decoded with size and memory limits, shrunk to 1600 px and saved as a new JPEG (drops GPS and other hidden data). Saved on disk for now (`MEDIA_DIR`); R2 in Phase 5.
- `lba-server grant-admin` makes the first admin from the command line.
- Website pages: register, confirm, parent/guardian consent, contact, log in, create account, confirm email, reset password, two-step setup, account, admin.

**Built differently, on purpose (Phase 3 notes):**

- Account routes don't take an Idempotency-Key: repeating them can't create duplicates (the email is unique, links work once). Admin "create" routes do take one.
- `programs` has no row-level security, because public sign-ups must update spots left; only league admins can change programs, checked by the server.
- Google sign-in waits for Phase 5 (Ben's choice). Passkeys could be added later as a second option.

## 13b. URL attack checklist (checked 2026-12-22)

Each attack, what stops it, and the test that proves it (`backend/crates/server/tests/url_attacks.rs`).

| Attack | What stops it | Test |
|---|---|---|
| IDOR (swap an ID) | Every admin route checks the team; the database's second lock checks again; "not yours" looks like "not found". Public links use random 256-bit tokens, never IDs. | `idor_other_teams_things_cant_be_touched` |
| Forced browsing | Fixed route list; everything else is 404. Admin data needs a login, two-step and a role; non-admins get 404. The site build has no source maps, `.env` or backups. | `forced_browsing_finds_nothing` |
| Path traversal | Photo names must be exactly 32 hex characters + `.jpg`, and must exist in the database. Uploaded file names are never used. | `path_traversal_is_refused` |
| Parameter tampering | Exact request shapes (unknown fields refused); fees, ages, status and roles come from the database, never the request. | `tampered_fields_are_refused` |
| Injection (SQL, XSS) | Fixed SQL text with separate values (checked at build); strict text rules; JSON-only replies with `default-src 'none'`; replies never repeat input; the site escapes all text. | `injection_is_harmless` |
| Open redirect / link poisoning | No route redirects; no page reads a "next" address. Emailed links come only from `PUBLIC_SITE_URL`, never the request's Host. Tokens sit after `#`. | `emailed_links_cant_be_pointed_elsewhere` |
| SSRF | No route takes a URL. The one outgoing call (Cloudflare bot check) is a fixed HTTPS address that never follows redirects. | `urls_are_never_fetched` |
| Lookalike emails (homograph) | Emails must be plain ASCII. | `urls_are_never_fetched` |
| Typosquatting, subdomain and `@` tricks | These fool people, not the server. Saves only accept our exact site address (`https://lba.org.evil.net` and `user@` tricks are refused). Once a domain is chosen (Phase 5): consider buying common misspellings, and set up SPF/DKIM/DMARC so nobody can send email as the league. | `emailed_links_cant_be_pointed_elsewhere` |

**Rule for later work:** any new "next" or "return to" address must be a path starting with a single `/`; never fetch a URL someone typed.

**Not in Phase 3:**

| Comes in | What |
|---|---|
| Phase 4 | Stripe |
| Phase 5 | Hosting and the load test on real servers |

---

## 13c. What Phase 4 builds (payments)

**Built now (on Ben's PC; no Stripe account yet):**

- Shop, tickets, donations, sign-up fees, one cart and one checkout. Prices always come from the database; the browser only says *what* and *how many*.
- Checked types in `domain::order`: a quantity is 1 to 50 (zero and negatives can't be made), a price is at least 1 cent, a donation at least $1, at most 10 items, no duplicates, fees and donations always quantity 1. Totals use checked maths and must fit Stripe's range (50 cents to $999,999.99).
- Nobody can buy for someone else: paying needs a login with a confirmed email, every order belongs to that account, there is no "send to" field, unknown fields are refused, and other people's orders answer 404. A sign-up fee can be paid only by the player **or the guardian on record** (Ben confirmed 2026-12-22).
- Stock is taken in one database step that fails if not enough is left, so 200 buyers for 5 hoodies make exactly 5 orders. Unpaid orders give stock back exactly once, after 45 minutes.
- The database checks again: order total = sum of lines (checked when the transaction ends), quantities and prices in range, paid orders and payment records can never change, refunds can't add up to more than was paid, a fee can be held by only one order.
- Stripe messages must carry a valid signature from the last 5 minutes; each message is used once; the amount and currency must equal our total exactly, or the order is flagged for the league to review. A payment arriving after stock was given back takes it again, or is flagged and refunded.
- Without Stripe keys the server uses a built-in test stand-in (`/checkout/test-pay`), which production refuses. Only test keys (`sk_test_`/`rk_test_`) are accepted until Phase 5.
- Receipts by email; the league is told about big gifts ($1,000+) and flagged orders.

**Waiting for Phase 5 or a Stripe test account:** nightly comparison with Stripe's own records (P8) needs real keys. The "total = sum of lines" rule (D5) is checked by the database at commit rather than by a stored column.

## 13d. Game day: schedules, games, live scoring, rosters (built 2026-12-22)

Three views of the same games and teams (Ben's choices, 2026-12-22):

| | Guests | The team's own players | Managers (team admins), league admins, scorekeepers |
|---|---|---|---|
| Schedule (`/schedule`) | Every game, filter by team, live scores | Same | Same, plus a link to the scorebook |
| Game (`/game?id=`) | Scoreboard, quarter by quarter, box score; refreshes every 5 s while live | Whole names for their own team, their row marked | "Open the scorebook" |
| Team (`/team?slug=`) | Roster: first name + last initial, number, position, small stat sheet (PTS, PPG, FT, 2PT, 3PT); games and results | Whole teammate names, "Your season", team notes, "I'm in / I'm out" for upcoming games | Who's in and out by name, post and delete notes, scorebook links |
| Scorebook (`/score?game=`) | Not available | Not available | +1 / +2 / +3 per player (or "Team"), quarters, end game, undo; league admins can reopen a final game (§13e) |

**Who keeps score:** a scorekeeper handed that game by an admin (needs a confirmed account), either team's admins, or league admins. Admins must have passed two-step login in this session; volunteer scorekeepers don't need it, because they can only touch that one game's score.

**Safety rules, checked twice (server, then database):**
- A basket is worth 1, 2 or 3 points (`domain::game::Points`); 0, negatives and 4+ can't be built.
- Points only while the game is live, only for a player on one of the two teams, only in a quarter that has started.
- Baskets are add-only. Undo marks one void, once. The game's score is always recomputed by the database as the sum of baskets that aren't void, and nobody can type a different score over a scored game.
- Each tap carries an Idempotency-Key, so a retry after a dropped connection never counts twice. The game row is locked for each basket, so "end game" and a late tap can't cross.
- Guests only ever get names from the `public_roster` view ("Jordan S."). The read login can't see the `people` table at all.
- Players answer in/out only for themselves, only for their team's upcoming games. Notes are readable only by the team and its managers.

**Tests:** `crates/server/tests/game_day.rs` covers guest privacy, who can score, bad baskets, 120 random taps and undos from two scorers checked against the database's sum, retries counting once, the database refusing edits even from the app login, and notes and answers staying inside the team. `domain::game` has random-input tests (5,000 cases each).

**Sample data (dev only):** `db/sample-game-day.sql`.

## 13e. League schedule tools: desk, calendar, builder, requests, score fixes (built 2026-12-22)

Ben's choices (2026-12-22): all four tools; **the league builds, teams request**; **only league admins fix scores after a game, with a reason**; a moved, postponed or cancelled game **emails both teams' players (and guardians of players under 18) and ticket buyers**; **cancelled games refund their tickets** through Stripe, moved or postponed games keep them.

| Admin tab | League admins | Team admins |
|---|---|---|
| Game day | One day's games: status, score, quarter, scorekeepers; start, end, postpone | Same for their games; start and end only |
| Calendar | Month or week; clashes flagged (a team twice in one day, one gym with two games under 90 minutes apart) | Their games only |
| Schedule | Add, edit, copy to a new date; moving, postponing or cancelling tells everyone | Scorekeepers and ticket caps; "Ask the league for a change" |
| Scores | Every basket (undone ones too), who and when, every fix and its reason; fix a basket's player, team, points or quarter, take one off, add a missed one | History only |
| Requests | Approve (the change happens and people are told) or decline, with an optional answer | Their requests and the league's answers |
| Season builder | Round robin from the teams, nights and game times; change any game, check clashes again, save all at once; postpone a whole night | Not shown |

**Rules, checked twice (server, then database):**
- Games: row security now lets only league admins add or change games (`games_add`, `games_change`). Clock moves and scoring still go through their own checked functions.
- A cancelled game stays cancelled (trigger `games_check_status`). Cancelling needs a two-step code from the last 15 minutes, because it moves money.
- Reopening a finished game is league-only (`lba_game_clock`, and `ClockAction::league_only`).
- Score fixes run in one database function, `lba_correct_basket`: league admin only, live or finished games only, the wrong basket is marked void and the right one added, and the reason (3–300 characters) is saved in `score_corrections`, which can never be edited or deleted. Baskets on a finished game can't change any other way, even from the app login with the "fixing" switch set by hand.
- Change requests: one waiting request per team per game; only the team's admins can ask, only for that team's upcoming games; only the answer can change, once. A "move" must change the time or the place.
- Telling people: the change and its email job (`notify_game_change`) are saved in the same transaction, so emails go out exactly when a change happens. Score and quarter changes don't email anyone.
- Refunds for a cancelled game (`refund_game_tickets`): only each order's ticket lines for that game, never more than is left unrefunded. The amount is saved in `game_refunds` before Stripe is asked, so a retry asks Stripe for the very same refund with the same key, and Stripe refunds once. The money is recorded in the ledger when Stripe confirms it (Stripe is the source of truth); the built-in test stand-in records it at once.
- Days are counted in the league's time zone, America/Detroit, the same zone ticket names use.

**Pure rules with random-input tests (`domain::schedule`):** every pair meets once a round; two rounds host every team once; no team twice a night; home and away differ by at most one; too few game times is an error, never a dropped game; copied games always clash and spread-out games never do.

**Tests:** `crates/server/tests/schedule.rs`: team admins can't change games (server and database), ask instead, one request at a time, league approves and players plus a guardian are emailed, a whole night postponed; a cancelled game refunds only its $45 of tickets, once, even when the job runs again, and stays cancelled; only the league fixes points, never without a reason, never into an unplayed quarter or onto the other team's player, and the history keeps every basket and reason; the builder pairs four teams over three nights, flags a gym clash with an existing game, refuses too few times, saves all or nothing.

## 13f. Free agents, team offers, height and weight (built 2026-12-22)

Ben's choices (2026-12-22): **the player always accepts**: admins send an offer and nobody is on a team until the player says yes (adding a player directly is gone). **The free agent pool is everyone with a confirmed sign-up for the season who isn't on a team.** **Height and weight are public for players 18 and over only.** **The player and their team's admins can both set them.**

| Who | Can do |
|---|---|
| Team admins (own team) and league admins | See the free agent pool (names, under-18 flag, height and weight, no contact details); send an offer with an optional jersey number, position and note; take back an open offer; set a rostered player's number, position, height and weight |
| The player | See their offers on their account page; accept or decline; set their own height and weight |
| Guests | See height and weight on the team page, adults only |

**Rules, checked twice (server, then database, migration `0006_free_agents.sql`):**
- Admins can't insert into `roster_entries` any more (`roster_add` policy dropped). The only way onto a roster is `lba_answer_offer`, which checks the offer is the logged-in player's own and still open.
- Offers only go to free agents (trigger `team_offers_check`); one open offer per team per player per season; offers are never deleted and only the answer changes, once. Row security limits admins to their own team's offers and lets them only withdraw.
- Accepting keeps the offered number if it's still free (otherwise no number), and withdraws the player's other open offers for that season. A player is on at most one team per season (unique `roster_entries_one_team`).
- The offer and its email job (`notify_offer`) are saved together. The email says the player isn't on the team until they say yes.
- Height 4 ft to 8 ft (48–96 inches), weight 60–450 lb, in `domain::body` (random-input tests) and in table checks. The `public_roster` view blanks both for anyone under 18.

**Players under 18 (Ben, 2026-12-23): a parent or guardian must approve.** The player says yes first; the offer then waits (`team_offers.player_ok_at`) and the guardian on record for that season's sign-up gets an email (`notify_offer_guardian`). They log in with that email and approve or decline under "Approve team offers" on their account page (`lba_guardian_answer`). Approving puts the player on the team; declining closes the offer and the player stays in the pool. The player can still decline while it waits. Nobody else can approve: not the player, not a coach, not another parent (migration `0007_guardian_offers.sql`).

**Sample data:** `db/sample-game-day.sql` adds three free agents: Riley Moss and Jamie Fox (adults) and Taylor Reed (under 18, parent on record `parent@example.com`).

**Home page:** tapping anywhere on the "Next game" card opens that game; "Get tickets" still goes to tickets.

**Tests:** `crates/server/tests/offers.rs`: two teams want the same player, the coach can't touch the other team's offers, the player can't answer someone else's offer, yes withdraws the other offer, answered or taken-back offers can't be accepted, a player on a team leaves the pool, no direct add; bad numbers, notes and positions refused; height and weight limits, an account with no sign-up can't set them, the coach corrects one without wiping the other, and guests see them for an adult but not for a 16-year-old.

## 13g. Teams page and standings (built 2026-12-23)

- **What counts:** only games marked final with both teams and both scores, in the
  current program (the latest non-draft program with games). Live, scheduled,
  postponed and cancelled games never count.
- **Order (Ben: "by number ascending", read as 1st place at the top):** best
  winning record first (a tie counts as half a win; a team that hasn't played
  counts as .500 so 0-0 sits above 0-3), then more wins, then bigger points
  difference, then team name. Teams share a place only when all of those match.
- **Rules live in `domain::standings`** with random-input tests: every team
  once, each game counted once per team, wins equal losses, points scored equal
  points let in, table always in order, leader never "games behind".
- **API:** `GET /api/v1/standings` (public, read pool, cached) returns each
  team's place, W-L, pct, games behind, points for/against, difference and next
  game. `GET /api/v1/teams/{slug}` adds `standing` (place of how many, record).
- **Pages:** `/teams` has the table (PF and PA hidden on phones) then a card
  per team that opens its page; each team page shows its record and place under
  its name with a link back to the standings. The menu's Teams list starts with
  "All teams and standings".

## 13h. Player profile (built 2026-12-23)

- **Only the player sees it** (`/profile`, after login). Built from existing
  endpoints: `/me/game-day` finds the team the login plays on, then the team page
  and `/teams/{slug}/inside` give stats, games, availability and manager notes.
- **Moved here from the account page:** team offers (now with past offers),
  "approve team offers" for parents or guardians, height and weight. The account
  page keeps login, two-step, fees, orders, teams and scorebook links.
- **Home page after login:** the front box shrinks to the logo plus a "My
  profile" button (the log-in and guest buttons are for guests only).
- Players can ask to leave or move teams from here; see §13i.

## 13i. Leaving or moving teams (built 2026-12-23)

- **Ben's rules:** the player asks on their profile to leave their team or move
  to a named team. Their current manager approves; for a move, the new team's
  manager approves too; a parent or guardian approves for a player under 18.
  When every approval is in, the player moves in one step. The player can
  cancel while it's open. Points already scored stay with the old team (they
  are stored by team, so nothing about them changes).
- **Database (`0008_team_moves.sql`):** `team_moves` keeps every request
  forever; one open request per player per season; approvals are set once;
  answered requests are frozen. The app login can't touch the table: all reads
  and writes go through `lba_*_move*` functions that check who is asking
  (`lba_is_admin_for` for managers, the guardian on record for parents).
  The move itself (`lba_finish_move`) takes the player off the old roster and
  onto the new one, keeping number and position when the number is free.
  Leaving puts them back in the free agent pool.
- **Emails (`notify_move`):** when asked, approved, turned down or cancelled, to
  the player, both teams' managers (league admins if a team has none) and the
  guardian for players under 18.
- **Screens:** profile "Leave or move teams" (ask, see who has approved, cancel,
  history) and "Approve team changes" for guardians; admin roster "Move
  requests" with Approve / Turn down.

## 13j. Gallery, events and contact (built 2026-12-24)

- **Gallery** (`/photos`): `GET /api/v1/photos` lists every team's photos, newest first, capped at 200, with team name and slug. Same public cache as other read pages. The page filters by team and opens a photo large in a pop-up with Previous/Next; Escape closes it.
- **Events** (`/events`): tryouts, camps and clinics are programs with `kind` tryout/camp/clinic. Migration 0009 adds two optional program fields: `venue` (1-120 characters) and `details` (1-1000). The database checks both lengths; the API trims them and turns blanks into "none". `GET /api/v1/programs` returns them; league admins set them on the Seasons tab. "Book a spot" opens `/signup?program=<id>` with that event picked (only if it is an open program).
- Program start dates now go out as `2027-03-13` (they were going out as number pairs, which also broke the admin edit form).
- Admin Roster and Season builder open on the newest season, not the newest event.
- **Contact**: social links and gyms live in `frontend/src/lib/links.ts`. Only `https://` links are shown; empty ones say "coming soon". Maps open as links (no embedded map, so no third-party code runs on the page).
- Dev-only sample events: `backend/db/sample-events.sql`.

## 13k. Coaches add players by hand; photo form; log out (built 2026-12-24)

Ben's choices (2026-12-24): coaches can add **signed-up free agents** and **walk-ons**; **a parent or guardian still approves for players under 18**. This changes §13f: an offer is no longer the only way onto a team.

- **Signed-up free agent** (`POST /api/v1/admin/teams/{id}/players`, `{registration_id, jersey_number?, position?}`): `lba_coach_add` checks the coach's team, a confirmed sign-up, not already on a team, and a free number. It goes through an offer (note "Added by the coach.") so there is a record and the player's other open offers close. Adults join at once and get an email (`notify_added`) that points to their profile, where they can ask to leave. Under 18: the offer waits for the guardian on record (same approval as §13f, email `notify_offer_guardian` with coach wording).
- **Walk-on** (`POST /api/v1/admin/teams/{id}/walk-ons`, `{program_id, full_name, adult: true, jersey_number?, position?}`): a name only, for someone who never signed up. The coach must confirm they are 18 or older (under-18s must sign up with a parent). Migration 0010 lets `people` rows marked `walk_on` have no email, phone, birth date or confirmed email; database checks make sure walk-ons have none of these and everyone else has all of them. Walk-ons get no emails, can't log in, and their height and weight are never public. The game-change email list skips them.
- Errors: number taken → 422 on `jersey_number`; already on a team → 409; no finished sign-up → 404; another team → 404.
- Removing works the same for everyone (Roster → Remove).
- **Photo form** (admin Photos tab): a large "Choose a photo" area (tap or drag), a preview with file name and size, then a separate step 2 "Describe the photo". Upload stays off until both are done.
- **Log out**: next to "My profile" on the home page, and at the bottom of the profile page.
- Tests: `crates/server/tests/coach_adds.rs`.

## 13l. Header profile button, footer, Socials box (built 2026-12-24)

- **Header:** a button at the top right on every page: "Profile" (gold) when logged in, "Log in" when not. Phones show just the icon. One shared logged-in state (`lib/session.svelte.ts`), set by every `/me` check and by logging out.
- **Footer:** the page is a column, so the gold band sits at the bottom of the screen even on short pages.
- **Socials box:** beside the LBA box on the home page (below it on phones). Facebook, Instagram, YouTube, TikTok and Email from `lib/links.ts`; each says "soon" until its link is filled in.
- **Team notes** (checked, no change needed): only the team's players, its admins and league admins can read them; only its admins and league admins can post. Test added: a player on the team can't post.

## 13m. Coaches propose games and ask for score fixes; videos and game film (built 2026-12-24)

Ben's choices: coaches **propose** new games (the league approves); coaches propose the **exact** score fix (the league approves and it's applied); videos are **YouTube links**; **coaches add** for their team and its games, league admins for any team.

- **Game proposals** (`game_proposals`, migration 0011). A coach picks the other team, home or away, time, gym and an optional note. Only future times; not against yourself; the same game can't wait twice. The league and the other team's coaches are emailed. Both coaches can see it; only a league admin answers. Approving adds the game in the same transaction (the database checks the game matches the proposal exactly); declining adds nothing. Both coaches are told either way. Waiting proposals show any clash with games already on the schedule. Proposals are never deleted, and only the answer can change, once.
- **Score fix requests** (`score_fix_requests`). From the Scores tab, a coach of a team in a live or finished game picks a basket and sets what it should be (player, points, quarter), asks to take it off, or reports a missed basket. Same checks as a league fix (team in the game, quarter played, player on that team). One open request per basket. The league and the other coach are emailed; both coaches can see it. Approving makes the fix through the same `lba_correct_basket` as a league fix, with the reason "Coach request: ...", and links the fix to the request. If the basket changed meanwhile, approval is refused. League admins still fix directly.
- **Videos** (`videos`). Coaches paste a YouTube link (watch, youtu.be, shorts, embed, live). The server keeps **only the 11-character video ID** (checked in `domain::video` with random-input tests, and again by a database rule), so a pasted link can never point the page somewhere else. A clip, or game film tied to one of the team's **finished** games. The same video can't be added twice per team. Removing takes it off the site (it stays on YouTube). Coaches can only add or remove their own team's videos; the database hides other teams' rows.
- **Pages.** Gallery has three parts: Photos, Videos (clips) and Game film (finished games with film, newest first). A game's page shows its film under the box score. Videos show only a thumbnail until tapped, then play from youtube-nocookie.com.
- **Emails** go through one new job, `notify_admins` (the teams' coaches, plus the league when asked).

## 13n. Calendar feeds and map links (built 2026-12-25)

Plan: `.plans/league-engagement-spec.md`, phase A.

- **Public feeds:** `league.ics` (every game) and `teams/{slug}.ics` (one team), from 30 days ago onward. Each game has a stable ID, so calendars update it instead of adding a copy. A change bumps its sequence number. Postponed and cancelled games say so in the title, and cancelled ones are marked cancelled. Only team names, times and gyms are in the feed, never players.
- **Private feed:** a logged-in player asks for "my games" and gets a secret link listing every game of every team they play on or manage. Only a fingerprint of the link is stored; asking again makes a new link and the old one stops working.
- **Safe file:** `domain::ical` escapes text and folds long lines, with random-input tests that prove no team or gym name can break the file or add its own fields.
- **Pages:** "Add to calendar" (iPhone/Mac, Google Calendar, copy link) on the schedule (all games or the picked team), team pages and the profile (private link). Gym names link to a Maps search for the gym name (teams come from several states, so no state is guessed; a full address typed into the gym field lands exactly).

## 13o. Who can do what, set in stone (built 2026-12-25)

| Level | Who | Can | Can't |
|---|---|---|---|
| IT admin | Ben (builds the site) | Everything a league admin can. Changes the code and GitHub (outside the website). | Be removed by anyone in the website, including by mistake. |
| League admin | The league owner | Everything in the website: teams, schedule, scores, shop, forms, orders, admins. Add and remove league and team admins. | Remove or change the IT admin. Touch the code or GitHub (no repo access). |
| Team admin (coach) | Each team's coaches | Their own team: roster (add, edit, remove players), offers, moves, notes, photos, videos, scorekeepers, ticket caps for their games. Ask the league for game changes, new games and score fixes (whole score or single baskets). | Anything for another team (looks like it doesn't exist), or any league-wide work (refused). |

- IT admins live in `it_admins` (migration 0013). The website's database login can only read it; only `lba-server grant-admin <email> it` (owner login) adds one, and removing one needs the owner login too.
- An IT admin always keeps their league admin role: the API refuses, and a database trigger refuses even if the API were wrong. Team roles given to the IT admin can only be dropped by the IT admin.
- Team limits are checked twice: each route checks the team, and row security in the database hides other teams' rows.
- `tests/roles.rs` proves it: 19 league-only actions refused for a coach, 17 other-team actions refused with nothing changed, the IT admin can't be removed from the website or the database login.
- GitHub side (not in the website): only Ben has write access to the repo, and `production` is protected.

## 13p. Game page: tabs, plays, leaders, recap, game photos (built 2026-12-25)

- `GET /api/v1/games/{id}/plays` (public): every basket in order, taken-away ones left out, with the quarter, side, points, short name (members' pages swap in full names) and the score after it. Cached 2 seconds while live.
- `GET /api/v1/games/{id}` adds `leaders` (top scorer per team, most 3-pointers), `recap` (only once final) and `photos` (from that game).
- The recap is written by `domain::recap` from the numbers: who won and how ("edged" for 1-3 points, "rolled past" for 20+), each team's top scorer, and the quarter the winner won by 5 or more. Tested with fixed cases and random input.
- Migration 0014: `photos.game_id`. The upload checks the game is one of that team's games (clear message), and a database trigger refuses a mismatch too.
- Page: the scoreboard stays on screen; tabs Summary, Box score, Plays, Film (only if there is game film). Plays opens first while live, Summary otherwise; the tab is in the address so it can be shared. Share button uses the phone's share sheet, or copies the link.
- Motion: the score rolls up with a gold flash when it changes, new plays slide in, the LIVE dot pulses, "Updated Xs ago". All of it stops when the device asks for less motion.
- Admin Photos: optional "From which game?" step.

## 13q. League leaders, player cards, last 5, highlight clips (built 2026-12-25)

- `GET /api/v1/leaders` (public): top 5 this season for points, 3-pointers and free throws per game. Only players in at least half of their team's finished games; ties go to the bigger total, then the name. "Played" means a finished game they scored in, because the site doesn't record minutes and the read login can't see who said they'd come. Averages are whole tenths (`domain::leaders`, random-input tests). Under-18s appear by short name, never linked.
- `GET /api/v1/players/{roster_id}` (public): adults only; anything else is "not found". Short name, number, team, position, height, weight, season averages, every finished game (newest first), career by season, highlight clip.
- Standings rows gain `last5` (newest first). Box scores and season sheets say which players have a card (`adult`).
- Migration 0015: `public_roster.adult` (walk-ons count as adults: coaches can only add adult walk-ons); `player_highlights` (one clip per player per season, YouTube ID only). `PUT/DELETE /api/v1/admin/roster/{id}/highlight`: the player's team admins or the league; row security refuses other teams too.
- Pages: Teams gets a League leaders section and last-5 dots; `/player?id=` is the card with a Share button; names in box scores, team sheets and leaders link to cards; Admin Roster gets a "Highlight clip" box for adult players.

## 13r. Game reminders, one-tap In / Out, notes, email settings (built 2026-12-25)

- Every minute the worker marks games starting in the next 24 hours as reminded (`game_reminders`) and queues one `send_game_reminder` job per game in the same step, so two servers never both send it.
- The reminder goes to each rostered player with reminders on, and the consenting parent of each under-18: game, time, gym, a Maps link, their current answer, "I'm in" / "I'm out" links, the game page, the calendar tip and "Stop game reminders".
- Links hold a random code; only its fingerprint is saved. An In / Out link (`answer_tokens`) works for one player and one game until tip-off. The `/answer` page sends the answer with JavaScript, and `POST /api/v1/answer` is the only way in, so email scanners that open links can't answer. `/unsubscribe` asks for one button press, then `POST /api/v1/unsubscribe` turns that kind of email off (pressing again changes nothing).
- `GET/PUT /api/v1/me/email-prefs`: game reminders and league/team news, both on until changed. Game changes and order emails always send.
- Answers can carry a one-line note up to 80 characters (database CHECK too). Coaches see notes next to each name; players see their own.
- Pages: note box under I'm in / I'm out on the team page and profile, a short buzz on Android phones, Emails switches on the profile.

## 13s. Announcements (built 2026-12-25)

- **Who can post.** League admins post to everyone or to one team. Coaches post to their own team only. A coach trying league-wide gets "not allowed"; another team's id gets "not found". The database checks the same rule (`lba_can_post`).
- **What a post is.** A title (up to 120 characters, one line) and a message (up to 2,000). The words can't be changed after posting, even by the database owner. A post can be taken down once, by whoever can post there; it is never deleted, so the record stays.
- **Where it shows.** League posts on the home page ("League news", newest 3). A team page shows league posts and that team's posts (newest 5). Taken-down posts disappear everywhere.
- **Email.** Ticking "Email it too" queues one job in the same step as the post. The worker emails players in current seasons (and guardians of under-18 players) who haven't turned news emails off. Each email has its own "Stop league and team news" link. If the post is taken down before the job runs, nothing is sent.
- **Endpoints.** `GET /api/v1/announcements[?team=slug]` (public), `GET/POST /api/v1/admin/announcements`, `DELETE /api/v1/admin/announcements/{id}`. Posting and taking down are written to the audit log.
- **Tests.** `tests/announcements.rs`: who can post where, opted-in emails only, the stop link, public lists, take-down, and the database refusing edits and deletes.

## 13t. Your next game, "I'm here" check-in, spots-left bar (built 2026-12-25)

- `GET /api/v1/me/next-game` (logged in; guests get 401): the player's live game, or else their next one. A game due in the last 3 hours that nobody started still counts. It returns the time, gym, teams, live score and quarter, the player's answer and note, their team's in/out counts, whether they can still answer, and whether "I'm here" is open.
- **Check-in** (`game_checkins`): opens 60 minutes before tip-off and closes when the game ends. If nobody marks it finished, it closes 3 hours after the start time. Players on either roster only. Someone on neither team gets "not found"; a player outside the window gets a plain "opens an hour before tip-off" message. A second tap keeps the first time. The database checks the same window (`lba_checkin_open`), and check-ins can't be changed or removed.
- `POST /api/v1/games/{id}/checkin`. The scorebook lists `arrived` roster entries, shown as "Arrived" next to the name.
- Pages: home shows "Your next game" first for logged-in players (In / Out with note, Maps link, add to calendar, "I'm here"; LIVE with the rolling score during a game; refreshes every 15 seconds when the game is close or live). The game page shows "I'm here" for a player in that game. Events show a fill bar of spots taken (`capacity` added to `GET /api/v1/programs`).
- Tests: `tests/checkin.rs` covers the window edges (61/59 minutes before, 179/181 minutes after, final), live games coming first, double taps, scorebook marks, other teams, and the database rules.

## 17. Shared page cache (Redis)

**In plain words.** When 1,000 people watch a live game, the database is asked about once every 2 seconds, not 1,000 times. The answer is saved in Redis and everyone gets that copy.

- **What is saved.** Only public pages (teams, games, game page, plays, standings, leaders, player cards, announcements, photos, videos, calendar feeds), and only when the response is marked `public`. Anything that depends on who is logged in is not behind the cache at all.
- **How long.** The response's own `s-maxage`: 2 seconds while a game is live, 60 seconds otherwise (5 minutes for calendar feeds).
- **Fresh after scoring.** A basket, undo, clock change, correction, approved fix or game edit deletes that game's saved pages. Starting or ending a game also drops the next-game, standings and leaders copies. Every other successful save in the admin area (announcements, photos, videos, roster, teams) makes all copies out of date at once. Changes made outside the admin area, such as a player accepting a team offer, show within 60 seconds.
- **A rush on a missing page.** One server takes a short lock and builds it; the others wait up to half a second for that copy.
- **If Redis is down.** Pages come straight from the database. Redis holds copies only, so wiping or restarting it loses nothing.
- **Settings.** `REDIS_URL` (empty = no cache), `CACHE_PREFIX`. The `x-cache` response header says `hit`, `miss` or `off`.
- **Not used for** logins, sessions, rate limits or money: those stay in Postgres (§8).
- **Going live** needs a hosted Redis. That is a Phase 5 decision.

---

## 18. Upload queue and documents

**In plain words.** Uploading a photo or PDF answers straight away. A background worker checks and converts the file while the person keeps using the site.

- **Quick checks while they wait:** permission, size (10 MB), and that the first bytes really match the type. Obvious fakes are refused at once.
- **Queue:** the raw file is saved in the `uploads` table with a job in the same step, so neither exists without the other. Any server's worker can take it. At most 20 can be waiting per team.
- **Worker:** photos are decoded, straightened, shrunk and re-saved as before. PDFs are refused if they openly contain scripts or launch programs (a basic filter, not a virus scan). The raw bytes are then deleted.
- **Running a job twice** keeps one result. Uploads stuck for an hour are marked failed; finished upload rows are removed after 2 days.
- **Status:** `GET /api/v1/admin/uploads[/{id}]`: `queued`, `ready` or `failed` with a reason. The admin pages show "Processing…" and keep working.
- **Documents:** public PDFs for the league (league admins) or one team (that team's coaches). `GET /api/v1/files[?team=]`, `GET/DELETE /api/v1/admin/files`, `POST /api/v1/admin/files?title=&team_id=`. Always offered as a download. Shown on the home page and team pages.
- **Videos** stay YouTube links: no video files are uploaded.
- **More than one server:** finished files are on disk (`MEDIA_DIR`), so servers must share that folder (§20).

---

## 19. Indexes, measured

Migration 0020 adds indexes for the queries that grow with the league's history. Times come from `sh scripts/index-bench.sh`, which fills a throwaway database with 20 seasons, about 1.2 million baskets and 200,000 photos, on the development PC.

| Query | Before | After |
|---|---|---|
| Gallery: newest 200 photos of all teams | 34 ms | 0.2 ms |
| Top 10 scorers of a season | 75 ms | 19 ms |
| One player's 50 latest baskets | 8 ms | 0.1 ms |

- `photos_newest`, `score_events_totals` and `score_events_person_recent` give those results.
- `photos_uploader` and `uploads_uploader` (who uploaded it, newest first) are in place for looking up one person's files. No page asks for that yet, so they aren't in the table.
- Most other lookups already had indexes from earlier migrations.

---

## 20. Load testing

`sh backend/loadtest/run.sh [servers]` builds the release server, starts a separate copy of the site (its own database and Redis, behind a load balancer), and runs **k6** (free, in Docker) with 10, 100 and 1,000 pretend visitors. Each looks at a public page, waits 1-3 seconds and looks at another; 60% watch a live game. It removes everything afterwards. `LOAD_REDIS_URL= sh loadtest/run.sh` runs without the cache; `LEVELS="5000"` changes the crowd.

**Results, 2026-12-28**, one development PC (12 cores) running the test, database and servers together; each server held to 1 core, the database to 2. Times are for 95 of 100 requests.

| Visitors | Requests a second | 1 server, cache | 1 server, no cache |
|---|---|---|---|
| 10 | 4 | 6 ms, 0 failed | 10 ms, 0 failed |
| 100 | 44 | 3 ms, 0 failed | 8 ms, 0 failed |
| 1,000 | 440 | 1.4 ms, 0 failed | 8 ms, 0 failed |
| 5,000 | 2,200 | 2.4 ms, 0 failed | 3.6 s, **22% failed** |

**More servers, 5,000 visitors.** With the cache, three servers did the same 2,200 requests a second as one, a little faster (1.5 ms). Without it, one server and three both answered only about 1,100 a second (one server turned the rest away; three kept them waiting 4.5 s). The database is the limit there, so the cache helps more than extra servers do.

**Where it breaks, with the cache** (arriving over 30-40 s):

| Visitors | 1 server | 3 servers |
|---|---|---|
| 10,000 | 3,900 a second, 0 failed | |
| 12,500 | **29% failed** | |
| 15,000 | **47% failed** | |
| 20,000 | | 7,200 a second, 0 failed |
| 30,000 and 40,000 | | 3% and 12% failed, but the test PC ran out first: the test tool used 11 of 12 cores while each server was at 60% |

So one 1-core server holds **10,000 visitors** and fails by 12,500. Three hold at least 20,000. Past the limit the server answers "busy" (503): when it is that short of CPU it waits too long for Redis, asks the database instead, and falls further behind. Giving the cache a short second copy inside each server would soften this; not built.

**A fault these runs found, now fixed:** the load balancer opened a new connection for almost every request, ran out of ports, and then treated the only server as down.

**What this does not show:** internet delay, a crowd saving things at once (scoring, sign-ups), or the real host's machines. Run it again against the real setup before a big night.

---

## 21. Several servers behind a load balancer

`backend/loadtest/Caddyfile` is the load balancer (Caddy, free). It finds every copy of the server by name, so copies can be added or removed while it runs, sends each request to the least busy one, and tries another if one can't be reached. `compose.load.yml` runs it: `docker compose -f compose.load.yml up -d --scale server=3 lb`.

`sh backend/loadtest/scale-test.sh` proves it with three copies: all take requests; one is stopped and restarted under 1,000 visitors with almost no failed requests (2026-12-28: none of 25,501 in one run, 2 of 25,438 in another); an upload processed by any copy is served by all; a faked visitor address is ignored.

**What several servers must share**
- **Database and Redis:** one of each.
- **Uploaded files:** one folder (`MEDIA_DIR`). Copies on one machine share a volume. On separate machines this needs shared file storage, which is **not built yet**.
- **Visitor addresses:** set `TRUST_CF_CONNECTING_IP=true` only when the load balancer sets that header itself. With Cloudflare in front of Caddy, pass Cloudflare's header through instead of replacing it.
- **Database connections:** servers × (`DB_POOL_MAX` + `READ_POOL_MAX`) must stay under the database's limit.

Each server is named after its machine unless `SERVER_NAME` is set.

---

## 22. Security review

Reviewed by an Opus 5.6 agent in phases, each finding fixed with a test.

**Phase 1, languages and versions (2026-12-28)**
| Found | Fix |
|---|---|
| Database library could hand out a connection with a transaction still open; a rare race could spin a CPU | sqlx 0.8 → 0.9 |
| A visitor leaving, or a timeout, could cut a save off half way and let a retry do it twice | Saves run to the end (`finish_saves`) |
| Server base image (Debian 12) no longer gets fixes | Debian 13 |
| Per-address limit list grew for ever; one IPv6 network had endless addresses | Swept every minute; counted by network (/64) |
| Connections sending headers slowly stayed open | Closed after 60 s |
| A dead background worker went unnoticed | The server stops, so the host restarts it |
| No checks while the code sits unchanged | Weekly audit and update checks |

**Phase 2, APIs and data coming in (2026-12-28)**. The site has no MCP server.
| Found | Fix |
|---|---|
| Login limit could be dodged with many addresses in one IPv6 network | Counted by network, like the other limits |
| Saves run to the end lost their request ID, and abandoned ones weren't counted | Both carried along |
| Files were loaded whole into memory to send | Sent a piece at a time |
| Junk bot checks could use up someone's email allowance | Bot check first |
| Logging in unconfirmed could flood an inbox | Limited like other emails |
| Contact subject could span lines | One line only |
| Made-up `?options` filled the page cache | Ignored for pages that take none |
| A job that kept crashing the server was retried for ever | Fails after its last attempt |
| PDF script names written in code slipped through | Decoded before checking |
| Private calendar link appeared in logs | Hidden |

**Ben chose (2026-12-28)**, see the table after phase 5: unpaid orders are now limited.

**Phase 3, addresses (URLs) (2026-12-28)**. No way found to reach another person's data by changing an address.
| Found | Fix |
|---|---|
| A removed photo could stay reachable for a year | Copies last one hour (also purge Cloudflare once hosted) |
| Games in a "Draft (hidden)" season showed publicly | Hidden until the season is open |
| Website pages had no security headers | Added (`static/_headers`, and the load rules in each page) |
| Building without the server address sent logins to the visitor's own computer | The build refuses (`VITE_API_URL`) |

**Phase 4, admin powers (2026-12-28)**. A league admin can't remove, demote or take over the IT admin through the website, or grant IT.
| Found | Fix |
|---|---|
| A removed coach could stay a scorekeeper | Removed with the role; admins always use two-step |
| Roles could go to an account nobody had confirmed | Confirmed accounts only |

**Phase 5, other checks (2026-12-28)**. No live keys or passwords found in the public history.
| Found | Fix |
|---|---|
| A forgotten setting ran a live server in development mode | The server image is production unless told otherwise |
| A two-step setup key was readable in a public screenshot | Blurred (the old picture is still in history) |
| Build tools on GitHub could change under us | Pinned to exact versions |

**Changes Ben chose (2026-12-28).** These change how the site behaves.
| Choice | What happens now |
|---|---|
| Password on confirm | The emailed link only confirms an account with its password |
| Lock birth dates | A sign-up with a different birth date for a known email is refused (siblings need their own emails). A real mistake is fixed in the database; there is no screen for it |
| Limit unpaid orders | 3 unfinished orders per account |
| Code for deletions | Deleting things and setting tickets needs a two-step code from the last 15 minutes |
| Score live, game time only | Coaches can start a game from an hour before its start time; league admins any time |
| Home coach | Only the home team's coach and league admins set a game's tickets |
| After 30 days | Sign-ups never finished have their personal details blanked; counts and money records stay |

**Still open:** if the server process is killed between saving and noting the save as done, a retry after 60 s can repeat it.

---

## 23. Shared storage for uploads (2026-12-29)
Plan: `.plans/shared-file-storage-spec.md`. `MEDIA_STORE` picks **folder** (default) or **shared** (any S3-style store; Cloudflare R2 when live).

| Point | How it works |
|---|---|
| Who can reach the store | Only the server. Visitors still fetch through `/media`, so removed files stop being served |
| Store unreachable | The visitor gets an error (500), not "not found". Uploads are retried by the job queue |
| Key | Read from settings, never printed. A live server refuses a store address that isn't `https://` |
| Moving old files | `lba-server move-media` copies and reads each file back; deletes nothing |
| Proof | CI runs three servers with no shared folder: a photo uploaded once is served by all three, then gone from all three after removal |

**Left for going live:** make the R2 account and bucket, repeat the test against it, and set up the weekly second copy.

---

## 14. Decisions

**Made by Ben, 2026-12-21:**

| Decision | Choice | Where it lives |
|---|---|---|
| Servers at launch | **1**, plus a ready-made plan to start a second | §15 |
| Postgres while building | **Docker**, so it runs the same anywhere | §16 |
| Admin two-step login | **Required** | §9 |
| Minimum age | **18 on their own**; 13–17 need a guardian's consent and signed forms | §6, §6a, §6b |
| Donation limit | **None** (only Stripe's technical bounds) | P1 |
| Ticket caps | **Set by each game's admins** | P1a |

**Still open:**

1. **Main region.** Recommendation: the US data centre closest to Michigan (Chicago or Ohio).
2. **Under-13 floor (§6).** Recommendation: offline only, through the league.
3. **Domain.** Needed before go-live (U10). Choose and buy at Phase 5.
4. **Hosting company and exact monthly price.** Priced at Phase 5; nothing is signed up for before you approve it.
5. **Guardian pays the fee.** Decided 2026-12-22: the guardian on record may pay their child's sign-up fee.
6. **Stripe test account.** Approved 2026-12-22 (test mode only, no real money). Live keys still wait for Phase 5.

---

## 15. Starting a second server: ready-made plan

**In plain words.** (See §21 for any number of servers, and for uploaded files, which must be shared.) We launch with one server. Everything is built so a second one can be switched on in a few minutes **with no code changes**. A test runs two servers side by side on every pull request, so this stays true as the code grows.

### Already true from day one (and checked)

| Requirement | How it's met |
|---|---|
| Servers remember nothing | S1: sessions, holds, rate-limit counts and jobs all live in Postgres |
| Background jobs never doubled | C11: `FOR UPDATE SKIP LOCKED`, so jobs can run on both servers safely |
| Saves never doubled | C7, C9, C10: the database referees every save |
| Table changes run once | **S7 (new): migrations never run when a server starts.** They're a separate deploy step, guarded by a Postgres advisory lock, so two servers can't race to change tables |
| Logins work on either server | Sessions are in Postgres; there's no sticky routing |
| Rate limits are shared | Security limits are counted in Postgres (§10) |

### Proof on every pull request [CI]

- `compose.two-servers.yml` starts Postgres, **two** API servers and a small load balancer (Caddy) that sends requests to both in turn.
- The CI job "Two-server test" runs the many-at-once tests (T3) through the load balancer. 200 buyers spread across both servers must still give exactly 5 sales, and duplicate submits sent to *different* servers must still give one row.
- If anyone adds memory-only state that breaks this, the test fails and the PR can't merge.

### When to switch it on (any one)

- At a rush, the slowest 5% of requests take over 0.3 s, or the CPU stays above 70% for 10 minutes.
- A big registration opening is coming and you want zero risk.
- You want updates with zero downtime.

### Steps (about 15 minutes)

1. **Price check and your OK:** a second server roughly doubles the server cost.
2. **Connection maths:** (per-server pool size × 2) + worker + migrations must stay under the database's connection limit. If it doesn't, lower `DB_POOL_MAX` in settings.
3. **Turn the server count up to 2** in the host (for example, Fly: `fly scale count 2`; Render: instance count, which needs its paid plan).
4. **Health check:** the host sends traffic only to servers whose `/readyz` passes (S3).
5. **Confirm:** run `scripts/smoke-test`, then check the logs show requests on both server names, with no new errors for 30 minutes.
6. **Undo if needed:** set the count back to 1. Nothing else changes, and nothing is lost.

### Third server and beyond

Repeat step 2's connection maths, and add the database read-only copy (Stage 2) once reads slow down.

---

## 16. Running anywhere: Docker

**In plain words.** The database and the server both run inside Docker containers, so they behave the same on your PC, in CI and on any host. One command starts everything; one command wipes it clean.

- **Postgres:** `compose.yml` runs the official `postgres` image.
  - It uses the **same major version** as the production host. The version is pinned in the file and updated only by PR.
  - Data is kept in a named volume.
  - A health check waits until the database is ready.
  - Port 5432 is open to this computer only (`127.0.0.1`), never the network.
- **Server:** a two-step `Dockerfile` builds the Rust program, then copies it into a tiny image with no shell. It runs as a non-root user and listens on one port.
- **Settings:** `.env.example` lists every setting with safe placeholders. The real `.env` is never committed (already blocked by `.gitignore` and the secret scan).
- **Commands:**

  | Command | What it does |
  |---|---|
  | `docker compose up -d` | Start the database |
  | `cargo run` | Start the server |
  | `docker compose down -v` | Wipe everything for a fresh start |

- **Same image everywhere:** CI uses the same Postgres version as a service container. The deploy (Phase 5) ships the same server image that CI tested.
- Docker Desktop is already installed on Ben's PC (version 29.10), so there's nothing new to install.

---

## Rattle-style rules, mapped

| Plan rule | Where it lives here |
|---|---|
| 1. Promises written down | Each data function starts with a comment saying what it needs and what it guarantees; checked types (I3) and tests (T1–T3) check them |
| 2. Bad data can't exist | I1–I4 checked types, D4 database checks |
| 3. Money in whole cents | `Cents`, D5, no decimal maths **[CI]** |
| 4. No crashing shortcuts | Lint rules in §2, one error type in §11 |
| 5. The database checks too | D2–D11 |
| 6. Tested with thousands of random inputs | I7, T1 |
| 7. Stripe is the source of truth | P4, P5, P8; built in Phase 4 (§13c) |

# Plan: LBA website (v2)

## What changed and why it matters
Saving sign-ups in Postgres with a Rust backend means the site now needs **a program that is always running (the backend) and a database**. Cloudflare Pages can still serve the Svelte pages for free, but the Rust part needs somewhere to live.

## Hosting options for the Rust backend + Postgres
| Option | How it works | Cost |
|---|---|---|
| **A. Render + Neon (recommended)** | Rust runs as a normal server on Render; database on Neon | **$0** while we build (free server naps after ~15 min idle, so the first visit takes ~1 min). **~$7/month** once real people sign up, so it never naps. Neon's database is free up to 0.5 GB, enough for many thousands of sign-ups. |
| B. Cloudflare Workers + Neon | Rust runs inside Cloudflare, next to the pages | $0, but many Rust libraries won't run there, so it's fiddlier and slower to build |
| C. Fly.io or Railway + Neon | Like A, on a different company | ~$5/month from day one |

_Prices are as I last knew them. I'll re-check before you sign up for anything._

**Recommendation: A.** Build for free, and switch on ~$7/month just before launch.

## Stack
- **Svelte (SvelteKit)** pages on **Cloudflare Pages**: free, same setup as your portfolio.
- **Rust** backend (Axum web framework, SQLx to talk to the database, Serde for data in/out), on Render.
- **Postgres** on Neon. During building it runs on your PC only, nothing online.
- **Stripe Checkout** for every payment. Stripe tells our backend when someone has paid.
- Admin logins with two levels: league admin (you) and team admin (own team only).
- **Backend design in detail:** `.plans/backend-design-spec.md` (scaling, many-at-once rules, data and security rules).

## Repo and branches (done 2026-12-21)
- Public GitHub repo. `production` = live site, protected: no direct pushes, only pull requests from `testing`, `feature` or `agent-1/2/3` that pass every check.
- Usual flow: `agent-N` or `feature` → `testing` (staging check) → `production`.
- CI on every branch: secret scan, frontend checks, backend checks. CD runs after CI on `testing` and `production` (placeholder until Phase 5).
- `plan-reviewer` agent (`.claude/agents/plan-reviewer.md`) reviews this plan before each phase.

## Phases (each is its own branch + PR, and you confirm before the next)
1. **Look and skeleton.** Svelte pages in black, gold and red, with placeholder content. Runs on your PC only.
2. **Backend and database.** Rust server with Postgres on your PC: teams, schedule and sign-up forms saved to the database.
3. **Admin area.** Logins, plus league and team admins editing schedules, rosters, photos and products.
4. **Stripe.** Dues, fees, shop, tickets and donations in Stripe test mode, with no real money.
5. **Go live.** Connect Cloudflare Pages, Render and Neon to the CD pipeline. _Every sign-up and any cost asked first._ LBA domain needed (see backend design U10).

## Cost summary
- Building: **$0**. Live: **one server (~$7/month)** plus a database plan with 7-day backups (priced at Phase 5). A second server, ready to switch on any time, roughly doubles the server part + **2.9% + 30¢ per Stripe sale** + domain (~$10–15 a year; needed for safe logins).

## Rattle-style rules for data code (Rattle itself dropped)
Any Rust code that takes in, checks, saves or sends out important data (sign-ups, payments, admin edits) follows these rules:
1. **Promises written down.** Each function starts with a comment saying what it needs going in and what it guarantees coming out. The code then checks both.
2. **Bad data can't exist.** Things like an email, a phone number or a dollar amount get their own type that can only be created once the value has passed its checks. Plain text never gets saved directly.
3. **Money in whole cents**, never decimals, so there are no rounding mistakes.
4. **No crashing shortcuts.** Every possible error is handled on purpose.
5. **The database checks too.** Required fields, unique emails and "amount must be above zero" rules sit in Postgres as well, so bad data is blocked twice.
6. **Tested against thousands of random inputs**, not just a few examples, so the promises are shown to hold.
7. **Stripe is the source of truth for payments.** A sign-up only counts as paid once Stripe confirms it, and each payment can only be recorded once.

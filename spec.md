# Liberty Basketball Association (LBA) website — Spec

_Interview with Ben: round 1 and follow-up on 2026-12-21._

## What it is
- The site covers the **whole Liberty Basketball Association (LBA)**.
- **Macomb Bomb Dogs** is the **first team**. More teams join later, and each has its own page and admin.
- Players are **mostly adults**.
- Who it's for: players (sign-ups, dues), fans (schedule, tickets, merch, donations), and team admins (keeping things up to date).

## Pages and features
| Page | What's on it |
|---|---|
| Home | League intro, next games, big "Register" and "Shop" buttons |
| Teams | One page per team (Bomb Dogs first): roster, schedule, photos |
| Schedule | League-wide games, tryouts, camps and clinics |
| Register | Player season sign-up and paying dues |
| Tryouts / Camps / Clinics | Book a spot, with a fee where there is one |
| Shop | Merch and gear with prices |
| Tickets & Donate | Buy game tickets; give a donation |
| Photos | Gallery |
| Contact | Contact form, social links, map of the gym(s) |
| Admin area | Login for admins to edit schedules, rosters, photos, products and prices, and to see sign-ups |

## Updating and admins
- **Ben** is the league-wide admin and can change anything.
- **Team admins** (one or more per team) log in and can edit only their own team's schedule, roster and photos, and see its sign-ups.
- Nobody should have to touch code to update the site.

## Data
- **All sign-ups go in a Postgres database:** registrations, tryouts, camps, clinics and contact messages.
- The database also holds the editable content: teams, rosters, schedule, products and prices.
- Payment status comes back from Stripe and is saved against each sign-up.

## Payments
- **Stripe** (Ben knows it already). Use Stripe's own checkout page so card details never touch our server.
- Covers dues, camp and tryout fees, merch, tickets and donations.
- Stripe fee is about 2.9% + 30¢ per sale.
- Adults sign up themselves, with a simple waiver/agreement checkbox. No parent flow.

## Tech stack (Ben's choice)
- **Frontend:** Svelte (SvelteKit).
- **Backend:** Rust.
- **No Rattle.** Instead, data code follows **Rattle-style principles**: written promises checked in code, types that can't hold bad data, money in cents, no crashing shortcuts, database rules as a second check, tests with random inputs, and Stripe as the source of truth for payments (see plan.md).
- **Database:** Postgres.

## Look and feel
- **Black and gold, with red as the third colour.**
  - Research: in a dataset of 165 NFL, NBA, MLB, NHL, MLS and Premier League teams, 25 use black and gold. Of those, **14 add red**, 6 add silver/grey, and only 1–4 use any other colour (blue, orange, teal, purple, green). Examples: Chiefs, Commanders, Cardinals, Flames, Senators, Atlanta United.
  - **Final colours, taken from the LBA logo:** black `#0A0A0A`, metallic gold `#DCA04E`, banner red `#C20A0B` and deep red `#5E0303`, with white and light grey as neutrals.
- Bold, sporty, high-energy. **Logo is in:** a black shield with five gold stars, a red banner and a gold basketball (`frontend/static/brand/`).

## Domain
- Based on "LBA". Start on a free address; buying a real one (about $10–15 a year) needs Ben's OK.

## Budget
- Free wherever possible. Any paid service gets explained and approved first.

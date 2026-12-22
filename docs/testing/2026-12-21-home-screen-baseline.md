# Test report: home screen, 2026-12-21

What was tested: the Phase 1 home screen, built and served on Ben's PC (`vite preview`).
Cloudflare will usually be a bit faster on first response, but page size and order of loading stay the same.

## 1. Speed from a clean start
Every run used a brand-new browser with an empty cache, like a first-time visitor. Each number is the middle (median) of 5 runs.
Phones were also slowed to 1/4 CPU speed to act like a mid-range phone.

| | Desktop, fast | Phone, 4G | Phone, slow 3G |
|---|---|---|---|
| First response from server | 11 ms | 90 ms | 406 ms |
| First thing on screen | 0.29 s | 0.99 s | 2.16 s |
| Main view ready (logo drawn) | 0.31 s | 1.13 s | 5.67 s |
| Page code loaded | 0.18 s | 1.35 s | 2.25 s |
| **Everything loaded** | **0.20 s** | **1.35 s** | **6.17 s** |
| Layout jumping while loading | none (0.000) | none | none |
| Downloaded | 308 KB, 20 files | 242 KB, 20 files | 242 KB, 20 files |

Google's "good" bar for the main view is 2.5 s, which the site passes easily on 4G and desktop.
On slow 3G the logo (66 KB) is what holds things up.
**Possible fix:** a smaller logo file for phones (~25 KB), loaded first. That should bring slow 3G to about 3–4 s.

## 2. Security

### What can be attacked today
Right now the site is plain pages only. There are **no forms, no database, no logins and no server code**, so SQL injection and other data-input attacks have nothing to reach yet.

| Check | Result |
|---|---|
| Known holes in the code packages we use (`npm audit`) | 0 found |
| Code that inserts raw HTML or runs text as code (`{@html}`, `innerHTML`, `eval`) | none |
| Forms, inputs, or reading values from the web address | none |
| Script injection in the address (`/?q=<script>…`) | not shown back on the page |
| SQL injection in the address (`' OR '1'='1`, `; DROP TABLE users--`) | ignored (no database), plain 404 |
| Reaching private files (`../../.env`, `package.json`, `.git/config`) | blocked, 404 |
| Secrets or key files in the repo | none |

### Findings to fix
1. **No security headers (medium).** The site doesn't yet tell browsers to block things like being shown inside another site's frame (clickjacking) or loading scripts from elsewhere.
   **Fix:** add a Cloudflare `_headers` file with a Content-Security-Policy, `frame-ancestors 'none'`, `nosniff`, a Referrer-Policy and HSTS. Before Phase 5 at the latest.
2. **Outside tools in our checks are pinned by version name, not exact copy (low–medium).** `gitleaks`, `rust-toolchain` and `rust-cache` could change under us if their owners were hacked.
   **Fix:** pin each to an exact commit ID; Dependabot already updates them weekly.
3. **`testing` branch isn't protected (low).** Once staging deploys are switched on, a direct push there would go straight to the staging site.
   **Fix:** require pull requests into `testing`, like `production`.

### SQL injection and data input: rules for Phase 2 onwards
This is where the real risk starts (sign-ups, logins, admin edits, payments). These follow the Rattle-style rules in plan.md:
- **Database queries never glue user text into SQL.** Every query uses SQLx with placeholders (`$1`, `$2`), and SQLx checks queries against the real database when the code is built. A CI check will fail the build if SQL is ever built from strings.
- **Every input has a strict type and limits** (email, phone, name length, money in whole cents), checked on the server. Checks in the browser are only a convenience.
- **The website's database login can only do what it needs:** no dropping tables, no admin rights.
- **Text shown back on pages is always escaped.** Svelte does this by default, and `{@html}` is banned in CI.
- **Logins:** passwords hashed with Argon2, limits on login attempts, secure cookies, and protection against forged form submissions (CSRF).
- **Team admins:** the server checks on every request that the admin belongs to that team, so changing a number in the address can't reach another team.
- **Stripe:** payment messages are only trusted if Stripe's signature checks out. Amounts always come from our database, never from the browser.
- **Tests:** known attack strings (SQL injection, script injection, very long and odd text) run against every form in CI, plus thousands of random inputs.

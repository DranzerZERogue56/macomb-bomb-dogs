# League engagement features: plan (Dec 25, 2026)

Source: `docs/research/2026-12-25-competitor-ux.md` and Ben's interview answers (below).
Rule from Ben: **skip anything that needs his own input** (paid services, sign-ups, real addresses). Build phase by phase, **one PR per phase**, each fully tested, merged into `feature` by me once every check passes, then straight on to the next phase without pausing. Never merge into `production`.

## Ben's answers

| Topic | Choice |
|---|---|
| Player card | **Every adult (18+) gets one automatically, short name ("Jordan S.")**. Under-18s never get a public card. |
| Card contents | Number, team, season averages, **game log**, **position/height/weight**, **career by season**, and **one highlight clip chosen by the team admin or a league admin**. |
| Calendar | **Both**: a public link per team (and one for the whole league), plus a private "my games" link per logged-in player that follows them across teams. |
| Reminders | **Email, about 24 hours before tip-off, to every rostered player** (and the consenting parent of under-18s), with In / Out buttons and a map link. |
| One-tap In / Out | **Works without logging in until tip-off.** One player, one game. |
| Opt-out | **Per type**: profile switches for "Game reminders" and "Announcements", plus a one-click "stop these" link in each such email. Schedule-change and order emails always send. |
| League leaders | **Per game** (points, 3s, free throws). Must have played **at least half** of their team's finished games. Top 5 each. |
| Play-by-play | **Quarter + running score** ("Q2 · 3-pointer, Jordan S. · Bomb Dogs 24–19"). Taken-off baskets hidden; fixes show only the right basket. |
| Announcements | **League + team**: league admins post league-wide (home page and every team page); coaches post to their own team. Can be emailed. |
| Home | **"Your next game" card first** for logged-in players; it turns into LIVE + running score during the game. Guests keep today's page. |
| Game page | **Pinned scoreboard + tabs: Summary / Box score / Plays / Film** (Film only when there's film). Opens on Plays while live, Summary when final. |
| Motion | **Score digit rolls with a quick gold flash, LIVE dot pulses, "Updated 3s ago", new plays slide in, short buzz on In/Out (Android).** All off with "reduce motion". |
| Map links | **Search the gym name** in Maps; admins can type a real address into the gym field later. |
| Extras | **In/Out with a note**, **last-5 W/L dots** in standings, **spots-left bar** on events, **photos tagged to a game**. |
| Check-in | **Include it**: "I'm here" on the game page; the scorekeeper sees who arrived. |
| Delivery | **One PR per phase.** |

## Skipped because they need Ben

- Text messages and phone push notifications (paid service and sign-up).
- Exact gym addresses (Ben supplies them later; the gym field already accepts an address).
- Live video streaming, full team chat (big, ongoing upkeep). Free-agent sign-ups already exist.

## Rules that apply to every phase

- Rattle-style data rules: checked types, no `as`/indexing/unwrap outside tests, database CHECKs and triggers back up the code, row-level security for admin tables, random-input tests for new parsers.
- Privacy: no under-18's full name, stats page, height or weight is public. Guests see short names ("Jordan S."); members see full names where they already do today.
- Every new email job is listed in `jobs_kind_check`; emails use plain everyday English.
- Tokens for no-login links: random 32 bytes, only a hash stored, scoped to one purpose.
- Each phase: migration (if any) → db → api → frontend → backend tests → full backend check → svelte-check → rebuild API + site → browser walk-through with throwaway accounts (test-league@, test-coach@; never Ben's logins) → screenshots in `docs/screenshots/<phase>/` → spec section in `.plans/backend-design-spec.md` + README rows → PR → all checks pass → merge → sync `agent-1`.
- Motion respects `prefers-reduced-motion`; one purposeful motion per change, no decorative loops except the LIVE dot.

---

## Phase A: calendars and map links

**Backend**
- Migration: `calendar_tokens` (account_id PK, token_hash bytea unique, created_at). Rotating replaces the row.
- `GET /api/v1/calendar/league.ics`, `GET /api/v1/calendar/teams/{slug}.ics`: public, upcoming and last 30 days of games, `text/calendar; charset=utf-8`. Each event: stable UID `game-<id>@lba`, DTSTART/DTEND (2 hours) in UTC, SUMMARY "Bomb Dogs vs Falcons", LOCATION gym, DESCRIPTION with the game page link; cancelled games `STATUS:CANCELLED`, postponed "(postponed)" in the title. SEQUENCE from `updated_at` so calendars notice changes. Lines folded at 75 octets, text escaped (`\`, `;`, `,`, newlines) by a checked domain writer with random-input tests.
- `GET /api/v1/calendar/me/{token}.ics`: the player's games across every team they've been on this season. `POST /api/v1/me/calendar` returns (creates or rotates) the private link.
- Short cache headers (5 min).

**Frontend**
- `lib/AddToCalendar.svelte`: buttons "Subscribe (iPhone / Mac)" (`webcal://`), "Google Calendar" (`https://calendar.google.com/calendar/r?cid=<webcal url>`), "Copy link". Used on `/schedule` (league or picked team), `/team`, `/profile` ("My games", private link with a "make a new link" button).
- Map link helper: `https://www.google.com/maps/search/?api=1&query=<gym>, Michigan` on every game row, game page and reminder email.

**Tests:** ICS escaping/folding (random input); feed content for cancelled/postponed; private feed needs the right token, rotating kills the old one; under-18 data not in public feeds (feeds carry team names only).

## Phase B: game page redesign, play-by-play, leaders, recap, game photos, motion

**Backend**
- `GET /api/v1/games/{id}/plays`: non-voided baskets in order: quarter, team side, points, short player name (full name for members, using the existing "inside" rules), running score after each. Public.
- Game page payload gains `leaders` (top scorer per team, plus most 3s) and `recap` (auto-written two or three sentences once final: winner, margin, top scorers, best quarter). The recap is a pure domain function with tests.
- Migration: `photos.game_id` (nullable; must be a game of that team), admin photo upload accepts an optional game. `GET /api/v1/games/{id}` includes that game's photos.

**Frontend (`/game`)**
- Sticky scoreboard (team logos, score, quarter, LIVE badge, "Updated Xs ago").
- Tabs: Summary (leaders, recap, photos), Box score, Plays, Film (only if any). Default tab: Plays while live, Summary when final. Tab in the URL hash so it can be shared.
- Share button (Web Share API, copy-link fallback).
- Motion: rolling digit with gold flash on score change; new plays slide in; LIVE dot pulse; all off with reduce motion.
- Admin Photos: optional "From which game?" select.

**Tests:** plays order and running score; voided baskets excluded; guests get short names; recap wording cases (blowout, close, tie-free); photo/game team check.

## Phase C: stats: league leaders, last 5, player cards, highlight clip

**Backend**
- Domain: per-game leaders with the "played at least half of their team's finished games" rule; ties broken by total, then name. Random-input tests (no division by zero, never shows a player under the minimum).
- `GET /api/v1/leaders?program_id=`: top 5 for points, 3s and free throws per game. Short names; under-18s shown as short names too (the leaders strip is public) but never linked to a card.
- Standings rows gain `last5` (newest first, "W"/"L").
- Migration: `player_highlights` (person_id + program_id PK, youtube_id checked, title, set_by, created_at). Team admins for their own roster players, league admins for anyone. `PUT/DELETE /api/v1/admin/roster/{id}/highlight`.
- `GET /api/v1/players/{roster_id}`: adults only (404 for under-18s): short name, number, team, position, height, weight, season averages, game log (opponent, result, PTS, 3PM, FTM), career by season, highlight clip.

**Frontend**
- `/teams`: League leaders strip above the cards; last-5 dots in the standings.
- `/player?id=`: the card (team colour edge, number large, averages as big numbers, game log table, career table, highlight via `YouTube.svelte`), share button.
- Names on box scores, rosters and leaders link to the card when the player is an adult.
- Admin Roster: "Highlight clip" field per player.

**Tests:** leaders minimum and ranking; minors 404 and unlinked; card content; highlight permissions (other team's coach refused).

## Phase D: reminders, one-tap In / Out, notes, opt-out

**Backend**
- Migration:
  - `player_availability.note` (0–80 chars, one line).
  - `game_reminders` (game_id PK, sent_at): a game is reminded once.
  - `answer_tokens` (token_hash PK, game_id, person_id, expires_at = tip-off).
  - `email_prefs` (person_id PK, reminders bool, announcements bool, updated_at); missing row = both on.
  - `unsubscribe_tokens` (token_hash PK, person_id, kind).
  - New job kinds `send_game_reminder`, `send_announcement`.
- Worker sweep: games starting in the next 24 hours, scheduled, not yet reminded → mark reminded and queue one `send_game_reminder` per game, in one transaction (so two servers never double-send).
- The job emails each rostered player with reminders on (the consenting guardian too for under-18s): game, time, gym + map link, the player's current answer, "I'm in" / "I'm out" links, calendar link, "stop game reminders" link.
- One-tap: the email links open `/answer#<token>&<in|out>`; that page shows the player's first name and the game and **sends the answer automatically with JavaScript** (email scanners that pre-open links don't run JavaScript, so they can't answer by accident), with buttons to switch. `POST /api/v1/answer` {token, status, note}. Refused after tip-off.
- `PUT /api/v1/me/email-prefs`; `POST /api/v1/unsubscribe` {token}.
- Existing In/Out endpoints accept the note.

**Frontend:** `/answer` page; `/unsubscribe` page; note box beside In/Out on `/team` and `/profile` (notes shown to teammates and coaches next to each answer); profile switches; short buzz on In/Out (`navigator.vibrate`, Android only).

**Tests:** sweep sends once even when run twice at once; opted-out players skipped; token only works for its player and game and dies at tip-off; scanner-style GET does nothing; unsubscribe token works once per kind; note length/lines.

## Phase E: announcements

**Backend**
- Migration: `announcements` (id, team_id nullable = league-wide, title 1–120, body 1–2000, email bool, posted_by, created_at, removed_at nullable). Row-level security: league admins for league-wide; `lba_is_admin_for(team)` for team posts. Removal is a soft delete by the poster's side; never hard-deleted.
- `POST /api/v1/admin/announcements`, `DELETE /api/v1/admin/announcements/{id}`, public `GET /api/v1/announcements?team=` (league-wide + that team's, newest first, 20).
- Email (if ticked): to rostered players of that team (or every team for league-wide) with announcements on, plus guardians of under-18s; "stop announcements" link.

**Frontend:** home page "News" strip (latest league-wide); team page "Announcements" (team + league, newest first); admin "Announcements" tab (league: league-wide or a team; coaches: their team).

**Tests:** permissions both ways; email goes only to opted-in people; removed posts vanish publicly.

## Phase F: home "Your next game", check-in, spots-left bar

**Backend**
- `GET /api/v1/me/next-game`: the logged-in player's next or live game with their answer, team counts, map and calendar info.
- Migration: `game_checkins` (game_id, person_id PK, checked_in_at). Allowed from 60 minutes before tip-off until the game ends, for players on either roster. `POST /api/v1/games/{id}/checkin`. The scorebook payload lists who has checked in.

**Frontend**
- Home: logged-in players see "Your next game" first (date, gym + map, In/Out with note, add to calendar, "I'm here" when in the window). During a live game it shows LIVE and the running score with the same roll motion. Guests unchanged.
- Game page and scorebook: "I'm here" button / "Arrived" marks.
- Events: "X spots left" with a fill bar.

**Tests:** check-in window edges; only rostered players; next-game picks live over upcoming; guests get 401 from next-game.

---

## Done means

Six PRs merged into `feature`, each with backend tests, the full backend check, svelte-check 0/0, a browser walk-through with throwaway accounts and screenshots. Final report to Ben: under 15 lines, what each phase added, anything skipped, servers stopped.

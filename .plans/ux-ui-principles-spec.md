# LBA website — UX and UI principles

_Interview with Ben, 2026-12-21. UX = how the site works for people. UI = how it looks._

---

## Part 1: UX principles

### 1. Two front doors on the home page
- The LBA home page leads with two clear buttons: **Player log-in** and **Continue as guest**.
- A guest can browse everything public (schedule, scores, teams, photos, contact), **buy merch and tickets**, and **donate**. Checkout only needs an email.
- Anything tied to a player (season sign-up, dues, tryouts, camps, clinics) **needs an account**.
- Never trap a guest. If they tap something that needs an account, explain why in one line and offer "Log in" or "Create account". Then bring them straight back to what they were doing.

### 2. Logging in
- Three ways: **email + password**, **Sign in with Google**, **Sign in with Apple**.
- "Forgot password" by email. Stay logged in on your own device. Admin sessions time out sooner.
- One account per person, even if they sign in different ways with the same email.

### 3. "My LBA" (a player's home after log-in)
In this order:
1. **My next game and team:** when, where, opponent, an add-to-calendar button and a map link.
2. **What I owe / what I've paid:** dues status, receipts, and a big red **Pay now** only when something is due.
3. **Team news:** announcements from the team admin.

Sign-ups and waiver status sit one tap away.

### 4. Scores: the scorekeeper chooses the detail for each game
For each game, the admin picks **one of three modes**:
- **Final only:** enter the result after the game.
- **Quarter by quarter:** update at each break.
- **Point by point:** live courtside scoring.

The game page refreshes itself and shows a red **LIVE** badge while the game is on. Standings update when a final score is saved. The mode can be switched mid-game (for example, if a live scorer has to stop, switch to quarter by quarter).

### 5. Admins work on phone *and* computer
- **Phone-first for quick jobs:** post a score, move a game, add photos, post news. Big buttons, few fields, works one-handed.
- **Computer-friendly for big jobs:** build a season schedule, edit a roster, set up products. Tables, bulk edits, copy last season.
- Team admins only ever see and edit their own team (the server checks this on every action, not just the page).

### 6. Keep people informed
- **Emails:** account created, payment receipt, sign-up confirmed, and reminders before tryouts, camps and games.
- **Add to calendar** on every game, camp, tryout and clinic.

### 7. Accessible to everyone (a firm rule, not a nice-to-have)
- Works with screen readers and the keyboard alone. Text can be made large without breaking the page.
- Colour is never the only signal. "LIVE", "Paid" and "Due" always have words or icons as well.
- Text has strong contrast against the court background (see UI §2).
- Big tap targets (at least 44 px) and clear error messages that say how to fix the problem.
- Respect the phone's "reduce motion" setting.

### 8. General rules
- Phone first. Most visitors will be on a phone at the gym.
- Each screen has one main action. Shortest path to paying, signing up or seeing the next game.
- Forms remember what was typed if something goes wrong. Never make people start over.

---

## Part 2: UI principles

### 1. Game-night scoreboard look
- **Background:** a **shadowy basketball court** (dark, moody, lit from above).
- **Headlines:** **gold**.
- **Content boxes:** dark panels with a soft **gold glow** around the edge.
- **Red** is for **action buttons** (Register, Pay now, Buy) and **LIVE badges**, and nothing else, so red always means "do this" or "happening now".

### 2. Keeping it readable on the court background
- Put a dark see-through layer between the court photo and any text. Text always sits on a dark panel, never straight on the photo.
- Keep the gold glow soft and only on box edges, never on body text, which stays white or light grey.
- Contrast meets accessibility standards: 4.5:1 for normal text, 3:1 for large text and buttons. Test the gold and red against the darkest and lightest parts of the court.
- On phones, use a simpler, darker version of the court image so the page loads fast.

### 3. Colours (taken from the LBA logo, 2026-12-21)
| Role | Colour | Use |
|---|---|---|
| Base | Shield black `#0A0A0A` and glass panels | Backgrounds, boxes |
| Gold | Metallic gold `#DCA04E` | Headlines, glow, highlights |
| Red | Banner red `#C20A0B` | Action buttons, LIVE badge only |
| Deep red | `#5E0303` | Thin shield-edge line on the main panel |
| Text | White / light grey | Body text |
| Team accent | Each team's own colour | Team pages only (see below) |

### 3b. 60-30-10 rule (added 2026-12-21)
- 60% black (page and the logo panel), 30% gold (cards, secondary buttons, footer on big screens), 10% red.
- Red still means "act": every red element is something to tap (Register, Log in, Get tickets, Join a team, Donate…).
- Spacing follows an 8px grid. See `docs/ui-checklist.md`.

### 4. Team accents
- The LBA frame (court, black, gold, red buttons) stays the same everywhere.
- On a team's pages, the **team colour and logo** appear as an accent: header stripe, roster card edges, score card trim.
- Team colours never replace red on buttons, and never go behind body text. If a team's colour is red, use it for borders only, so it can't be mistaken for a button.

### 5. Lettering: modern and clean
- One clean, modern font for everything, with headings made bolder and bigger.
- Scores and times use same-width numbers so they don't shift as digits change.

### 6. Motion: subtle
- Gentle fades in, buttons that react when tapped, and scores that briefly flip or pulse when they change.
- A slow pulse on the LIVE badge.
- Nothing that blocks or slows anyone down. Everything turns off when "reduce motion" is on.

---

## Plan changes this causes
1. **Accounts and logins** move into the core build (Phase 2–3), not just admins.
2. **Sign in with Apple needs an Apple Developer account, which costs about $99 a year.** Ben's OK is needed. Otherwise launch with email and Google, and add Apple later.
3. **Live scores:** the score page refreshes itself during games. This is light on a small server, but it rules out the free backend that naps after 15 minutes, so the live site needs the ~$7/month plan.
4. **Emails** (receipts, reminders, password resets) need an email-sending service. Free tiers exist, for example Resend at about 3,000 emails a month. Re-check before sign-up.
5. **Court background image:** use a photo of the real LBA gym, or have one made. Needs a decision.
6. **Photo storage** (from the plan review): Cloudflare R2 free tier.

## Decisions (2026-12-21)
- **Apple sign-in: later.** Launch with email + password and Google; add Apple when Ben approves the $99/year.
- **Court background: a made image** (requested), not a real gym photo. Until it arrives, the site draws a court in code.
- **Bomb Dogs colours:** Ben is sending them. Gold is the stand-in until then.

# How the LBA site compares with other league apps (Dec 25, 2026)

Ben asked: leaving the admin side out, what do apps like ours have that we don't, and how do they lay out and animate each page so it's easy to use and nice to look at?

**Apps checked (12):** TeamSnap, GameChanger, SportsEngine, LeagueApps Play, Hudl, Spond, Heja, MaxPreps, Crossbar, the NBA app, ESPN game pages, and two adult rec leagues (Volo, ZogSports).

**A caveat up front.** These companies say a lot about *what* their apps do. They say almost nothing about *how* things move. Their feature pages, help docs and app store listings don't describe animations, transitions, pull-to-refresh or phone buzzes. Where this doc talks about motion, it says whether a source backs it up or whether it's our own suggestion. Nothing here copies a specific product's look. These are general patterns.

**What we already do well** (checked in `frontend/src/routes`): live score that refreshes every 5 seconds, quarter-by-quarter scores and a box score on `/game`, standings with games behind and point difference on `/teams`, an "in / out" answer for each game with a head count and team notes on `/team` and `/profile`, a team filter on `/schedule`, game film, a shop, a donate page and registration. Few rec-league tools have all of that on a public website.

---

## 1. Top 10 things others have that we don't (best value for a small adult league first)

| # | What | Why it matters for LBA | Effort |
|---|---|---|---|
| 1 | **Add games to your phone calendar.** Players subscribe once, and schedule changes show up in Google, Apple or Outlook calendar on their own. | Almost every competitor has this. Adults live by their calendar. | Small |
| 2 | **Game reminders and "schedule changed" alerts** by email or text (phone push later). | TeamSnap, Spond, Heja, LeagueApps, ZogSports and SportsEngine all send reminders, and Spond and Heja chase people who haven't answered. Our "in / out" button only helps if people remember to tap it. | Medium |
| 3 | **Answer "in / out" straight from the reminder email.** One tap, no log-in. | TeamSnap does this. It's the easiest way to get more answers. | Small (once #2 exists) |
| 4 | **League leaders.** Top scorers, most 3s and so on, for the whole league. | GameChanger added league-wide leaderboards built from finished scorebooks. Our scorebook already collects the numbers. | Small |
| 5 | **Play-by-play feed on the game page** ("3-pointer, #12 Smith, Q2 4:31"). | GameChanger, TeamSnap Live and ESPN all show it. It's what makes a live game fun to follow from your couch. Our scorebook already logs each play. | Medium |
| 6 | **Game leaders and a short recap on finished games.** Top scorer for each team, then a few lines of summary. | ESPN puts "Game Leaders" first. GameChanger writes recap stories for basketball. | Small (leaders) / Medium (written recap) |
| 7 | **Shareable player card / season page** with stats, game log and clips, easy to send by text. | MaxPreps lets athletes claim a profile. Hudl gives every athlete a page with highlights. GameChanger has a "Player Season Story". Adults like bragging rights. | Medium |
| 8 | **Directions and check-in on game day.** Map link, arrival time, and "I'm here" at the gym. | TeamSnap shows a map on every game. LeagueApps and Volo have check-in, and Volo adds QR codes and waivers. | Small (map link) / Medium (check-in) |
| 9 | **Free-agent list.** Players without a team sign up, and captains invite them. | LeagueApps offers this only for adult programs. Volo takes sign-ups from individual players. It fills rosters for a small league. | Medium |
| 10 | **Team chat or announcements feed with photos.** | Every team app has one (TeamSnap, Spond, Heja, SportsEngine, LeagueApps, Volo). Our team notes are a start. Full chat takes a lot of ongoing upkeep, so an announcements feed is the sensible step. | Medium–Large |

Left off the list on purpose: live video streaming (GameChanger, Hudl, TeamSnap). It's big work, and our "game film" covers most of what people want.

---

## 2. Feature gap table

| Feature | Who has it | Do we? | Notes |
|---|---|---|---|
| Calendar subscribe | [TeamSnap](https://www.teamsnap.com/teams/features/calendar-syncing), [Spond](https://apps.apple.com/app/spond/id755596884), [SportsEngine](https://apps.apple.com/ca/app/sportsengine/id499597400) | No | One calendar link per team or player. |
| Reminders / change alerts | [Spond](https://apps.apple.com/app/spond/id755596884), [Heja](https://apps.apple.com/app/id1157335714), [LeagueApps](https://join.leagueapps.com/mobile-apps), [SportsEngine](https://apps.apple.com/ca/app/sportsengine/id499597400) | No | The backend sends order emails only. A [Crossbar review](https://www.capterra.com/p/265768/Crossbar/reviews/) complains about *not* being told of changes, which shows people expect it. |
| RSVP / availability | [TeamSnap](https://helpme.teamsnap.com/article/660-track-event-availability), [Spond](https://apps.apple.com/app/spond/id755596884), [GameChanger](https://gc.com/basketball) | Yes | We have in/out with counts. TeamSnap adds a note ("running late") and a [cutoff time for changes](https://www.teamsnap.com/blog/how-to/availability-tips-how-to-lock-changes-and-track-attendance). |
| RSVP from email | [TeamSnap](https://helpme.teamsnap.com/article/660-track-event-availability) | No | |
| Live score | [TeamSnap Live](https://www.teamsnap.com/teams/features/teamsnap-live), [SportsEngine](https://apps.apple.com/ca/app/sportsengine/id499597400), [MaxPreps](https://apps.apple.com/app/id980665604) | Yes | Ours refreshes every 5 seconds. |
| Play-by-play | [GameChanger](https://apps.apple.com/app/id1308415878), [ESPN](https://www.espn.com/nba/game/_/gameId/401810793), [TeamSnap Live](https://www.teamsnap.com/teams/features/teamsnap-live) | No | |
| Box score | [GameChanger](https://gc.com/basketball), [ESPN](https://www.espn.com/nba/game/_/gameId/401810793) | Yes | |
| Game leaders / recap | [ESPN](https://www.espn.com/nba/game/_/gameId/401810793), [GameChanger](https://apps.apple.com/app/id1308415878) | No | |
| League leaderboards | [GameChanger](https://gc.com/post/all-players-leaderboards) | No | Their stats refresh as each scorebook is finalized. |
| Standings | [LeagueApps](https://join.leagueapps.com/mobile-apps), [GameChanger](https://gc.com/leagues-tournaments-basketball), [Volo](https://apps.apple.com/us/app/volo-sports/id1467419938) | Yes | |
| Playoff bracket | [LeagueApps](https://apps.apple.com/app/id1534160239) | No | Worth adding once there are playoffs. |
| Player profile + highlights | [Hudl](https://www.hudl.com/athletes-and-fans), [MaxPreps](https://apps.apple.com/app/id980665604), [GameChanger](https://gc.com/basketball) | Partly | Ours is a private page. Others offer a public page you can share. |
| Follow a team or player | [MaxPreps](https://apps.apple.com/app/id980665604), [Hudl](https://www.hudl.com/athletes-and-fans), [NBA](https://apps.apple.com/us/app/-/id484672289) | No | Could simply mean "email me scores for this team." |
| Auto highlight clips | [GameChanger](https://gc.com/basketball), [Hudl](https://www.hudl.com/athletes-and-fans) | No | Needs video plus a play-by-play tie-in. Large. |
| Live streaming | [GameChanger](https://gc.com/post/streaming-is-live), [Hudl](https://www.hudl.com/athletes-and-fans) | No | Large. Skip for now. |
| Map / directions | [TeamSnap](https://www.teamsnap.com/teams/features/calendar-syncing) | Partly | We show the venue name only. |
| Check-in / waiver QR | [LeagueApps](https://join.leagueapps.com/mobile-apps), [Volo](https://apps.apple.com/us/app/volo-sports/id1467419938) | No | |
| Free agents | [LeagueApps](https://support.leagueapps.com/hc/en-us/articles/360039864473), [Volo](https://help.volosports.com/support/solutions/articles/29000049627) | No | |
| Team chat / posts / polls | [Spond](https://apps.apple.com/app/spond/id755596884), [Heja](https://apps.apple.com/app/id1157335714), [SportsEngine](https://apps.apple.com/ca/app/sportsengine/id499597400) | Partly | We have team notes. |
| Pay dues / fees online | [Spond](https://apps.apple.com/app/spond/id755596884) | Partly | Stripe is set up in test mode. Live payments come in Phase 5. |

---

## 3. Page by page

### Home
- **Others:** Team apps open on *your next thing*. Volo's dashboard is split into Today / Upcoming / Past ([listing](https://apps.apple.com/us/app/volo-sports/id1467419938)). SportsEngine makes recently viewed teams "a tap away" ([listing](https://apps.apple.com/ca/app/sportsengine/id499597400)). The NBA app builds the home screen around teams you follow ([NBA 2026-27](https://www.nba.com/news/nba-digital-experiences-2026-27?lid=fsift2lfv6zz)).
- **Motion:** None documented.
- **For us:** For a logged-in player, put a **"Your next game" card** first: date, gym, an in/out button, and "add to calendar". Guests keep the current scoreboard panel. When a game is live, swap the Next-game card for a red **LIVE** badge and the running score.

### Teams / standings
- **Others:** LeagueApps and GameChanger show standings that update after every game ([GameChanger](https://gc.com/leagues-tournaments-basketball)). ESPN puts standings near the bottom of each game page ([ESPN](https://www.espn.com/nba/game/_/gameId/401810793)).
- **For us:** Add a **League leaders** strip (points, 3s, free throws) above the team cards. Add a "last 5 games" column with W/L dots (our own idea, not from a source). Highlight the logged-in player's team row (we already do something similar for "me" in box scores).

### Team page
- **Others:** Team apps put the schedule with RSVP up front, then roster, then chat or posts ([TeamSnap](https://helpme.teamsnap.com/article/660-track-event-availability), [LeagueApps](https://join.leagueapps.com/mobile-apps)). Hudl team pages hold games, streams and highlights ([Hudl](https://www.hudl.com/athletes-and-fans)).
- **For us:** We're close already. Add a **note to the in/out answer** ("late, 10 min"), a **"Subscribe to this team's games"** calendar button, and a map link on each game.

### Schedule
- **Others:** Calendar export lives on the schedule page ([TeamSnap help](https://helpme.teamsnap.com/article/1245-subscribe-to-a-team-schedul)). Game events show a map and RSVP buttons ([TeamSnap](https://www.teamsnap.com/teams/features/calendar-syncing)).
- **For us:** Put an "Add to calendar" button next to the team filter. Mark live games with a pulsing dot. Scroll to today automatically when the page opens (our idea).

### Game page / live score
- **Others:** ESPN's order is **scoreboard with quarter line → tabs (Gamecast, Recap, Box Score, Play-by-Play, Team Stats, Videos) → Game Leaders → Team Stats → Game Info → Recap → Win probability → Shot chart → Standings** ([ESPN](https://www.espn.com/nba/game/_/gameId/401810793)). GameChanger puts "Box Score" and "Plays" tabs on top of the live video ([GameChanger, Dec 2025](https://gc.com/post/new-game-context-for-live-archived-video-viewing)). The NBA app's "Game Pulse" mixes a live court view, highlights and stats ([NBA](https://www.nba.com/news/nba-digital-experiences-2026-27?lid=fsift2lfv6zz)).
- **Motion:** No source describes how scores animate.
- **For us:**
  - Keep the scoreboard at the top and make it **sticky**.
  - Add tabs: **Summary** (leaders and recap), **Box score**, **Plays**, **Film**.
  - When the score changes, roll the number with a short gold flash. Skip the roll for people who've turned on reduced motion.
  - Show "Updated 3s ago" next to the LIVE badge.
  - Add a share button.

### Player profile
- **Others:** MaxPreps lets athletes claim a career profile with season-by-season stats and highlight videos ([MaxPreps](https://apps.apple.com/app/id980665604)). Hudl profiles centre on highlight reels, can be followed, and share by link ([Hudl](https://www.hudl.com/athletes-and-fans)). GameChanger's Season Story puts stats, recaps and clips "in one place" ([GameChanger](https://gc.com/basketball)).
- **For us:** Add a public, shareable **player card**: photo, jersey number, team colours, season averages and game log. The private settings stay on `/profile`.

### Events / registration
- **Others:** Volo shows a pricing grid and price phases (early bird and so on) at sign-up, plus drop-in spots and waivers ([Volo](https://apps.apple.com/us/app/volo-sports/id1467419938)). LeagueApps and Volo let individuals sign up as free agents ([LeagueApps](https://support.leagueapps.com/hc/en-us/articles/360039864473), [Volo](https://help.volosports.com/support/solutions/articles/29000049627)).
- **For us:** Show "X spots left" with a small fill bar (we already show the spots number). Show an early-bird price with its end date. Add a "Sign up as a free agent" path.

### Gallery (photos / videos / film)
- **Others:** GameChanger and Hudl clip highlights automatically and tie them to players ([GameChanger](https://gc.com/basketball), [Hudl](https://www.hudl.com/athletes-and-fans)). Heja and TeamSnap Live let members post photos from the sideline ([Heja](https://apps.apple.com/app/id1157335714), [TeamSnap Live](https://www.teamsnap.com/teams/features/teamsnap-live)).
- **For us:** Tag photos and videos by game and team, so a game page can show "Photos from this game" and a player card can show "clips".

### Shop / tickets / donate
- **Others:** The sports apps don't sell merch. Payment features are about dues and fees, and Spond adds payment reminders ([Spond](https://apps.apple.com/app/spond/id755596884)). Volo offered recurring donations at registration ([Volo](https://apps.apple.com/us/app/volo-sports/id1467419938)).
- **For us:** Add a "round up / add a donation" checkbox at sign-up checkout, and show what the money pays for (gym time, jerseys).

---

## 4. General patterns that make these pages enjoyable

- **Live indicators.** A red LIVE badge and a running score where you'd look anyway. The NBA app has added support for the iPhone's Dynamic Island ([NBA listing](https://apps.apple.com/us/app/-/id484672289)), and TeamSnap Live says updates come "straight to your phone" ([TeamSnap](https://www.teamsnap.com/teams/features/teamsnap-live)).
- **Play-by-play as the "story" of a game.** Used by GameChanger, TeamSnap Live and ESPN (links above).
- **Leaders and recaps.** People scan for "who was best" before anything else (ESPN puts Game Leaders first). Recaps turn numbers into a story (GameChanger).
- **Personal first.** Your next game, your team, your stats (Volo dashboard, NBA personalisation).
- **Calendar sync plus reminders, and the nudge after.** Reminders go to people who haven't answered (Spond, Heja), and you can answer from the reminder itself (TeamSnap).
- **Sharing and following.** Profile links you can send (Hudl), and following teams or players to get alerts (MaxPreps).
- **Less typing.** MaxPreps fills in a roster from a photo ([listing](https://apps.apple.com/app/id980665604)). Volo has self check-in with a QR code.
- **Motion (our suggestions, since no source documents these).** Keep moving parts few and meaningful:
  - Roll the score number when it changes.
  - Pulse the LIVE dot gently.
  - Use skeletons while loading (we have these).
  - Slide between tabs on the game page.
  - Give a small "tick" when you tap in/out (a short buzz on Android; iPhone browsers don't support buzzing).
  - Pull-to-refresh is a phone-app habit. Our 5-second auto-refresh with "Updated Xs ago" does the same job on the web.

---

## 5. Sources

- TeamSnap: [calendar syncing](https://www.teamsnap.com/teams/features/calendar-syncing), [availability help](https://helpme.teamsnap.com/article/660-track-event-availability), [subscribe to schedule](https://helpme.teamsnap.com/article/1245-subscribe-to-a-team-schedul), [availability tips](https://www.teamsnap.com/blog/how-to/availability-tips-how-to-lock-changes-and-track-attendance), [TeamSnap Live](https://www.teamsnap.com/teams/features/teamsnap-live), [Live help](https://helpme.teamsnap.com/article/211-use-teamsnap-live)
- GameChanger: [basketball](https://gc.com/basketball), [App Store](https://apps.apple.com/app/id1308415878), [game context in video, Dec 2025](https://gc.com/post/new-game-context-for-live-archived-video-viewing), [7 new sports scoring](https://gc.com/post/gamechanger-adds-scorekeeping-in-7-new-sports), [leaderboards, Jul 2025](https://gc.com/post/all-players-leaderboards), [leagues and tournaments](https://gc.com/leagues-tournaments-basketball), [streaming](https://gc.com/post/streaming-is-live)
- SportsEngine: [App Store](https://apps.apple.com/ca/app/sportsengine/id499597400), [scoring and stats guide (2019 PDF)](https://cdn1.sportngin.com/attachments/document/2d4b-3539084/SCORING___STATS_GUIDE.pdf)
- LeagueApps: [mobile apps](https://join.leagueapps.com/mobile-apps), [LeagueApps Play App Store](https://apps.apple.com/app/id1534160239), [free agents help](https://support.leagueapps.com/hc/en-us/articles/360039864473) (blocked our fetch; claim taken from the search snippet)
- Hudl: [athletes and fans](https://www.hudl.com/athletes-and-fans)
- Spond: [App Store](https://apps.apple.com/app/spond/id755596884)
- Heja: [App Store](https://apps.apple.com/app/id1157335714)
- MaxPreps: [App Store](https://apps.apple.com/app/id980665604)
- Crossbar: [App Store](https://apps.apple.com/app/id1503178320), [Capterra reviews](https://www.capterra.com/p/265768/Crossbar/reviews/) (third-party)
- NBA: [App Store](https://apps.apple.com/us/app/-/id484672289), [2026-27 digital experiences](https://www.nba.com/news/nba-digital-experiences-2026-27?lid=fsift2lfv6zz)
- ESPN: [example NBA game page](https://www.espn.com/nba/game/_/gameId/401810793)
- Volo: [App Store](https://apps.apple.com/us/app/volo-sports/id1467419938), [individual sign-up help](https://help.volosports.com/support/solutions/articles/29000049627)
- ZogSports: [App Store](https://apps.apple.com/us/app/zogsports/id1666067541) (their help page wouldn't load. The search snippet lists schedule, gym info, team messages, RSVPs and reminders.)

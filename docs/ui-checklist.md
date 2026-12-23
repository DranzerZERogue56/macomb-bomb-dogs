# UI checklist

Status as of 2026-12-21 (Phase 1, home screen). ✅ = built and tested, ⏳ = waiting for a later phase.

## Accessibility: WCAG 2.1 AA colour contrast ✅
- Every colour pair passes on solid black: gold 8.66:1, body text 16.84:1, muted text 11.70:1, white on the red button 6.28:1, and button edges and the focus ring 3:1 or more.
- I measured **every piece of text on the real page** (phone, tablet, desktop) against the actual background behind it. After the 60-30-10 change: **76/76 pass.** After the glass buttons, the lowest is 6.57:1 (white on the red Player log-in button), where the minimum is 4.5:1.
- The new menu passes too: menu text 16.48:1, highlighted item 6.53:1, hints 11.44:1.

## 60-30-10 colour rule ✅
**60% black** (page), **30% gold** (cards, secondary buttons, the footer on big screens), **10% red** (calls to action only).
I measured the whole rendered home page, pixel by pixel:

| | Black | Gold | Red |
|---|---|---|---|
| Phone | 55% | 35% | 8.5% |
| Tablet | 61% | 27% | 10.6% |
| Desktop | 64% | 27% | 7.4% |

_Updated after the buttons became red and gold glass (like the logo's banner and stars): the deeper red reads calmer and takes slightly less share._

How it gets there:
- **Gold:** Next game, Teams and the four fan boxes are metallic gold cards with black text (8.6:1). "Continue as guest" is a solid gold button. The footer is a gold band on big screens.
- **Red:** still only things you tap to act. Player log-in, Register (sticky bar on phones; a red band plus a header button on tablets and computers), and one action per card: Get tickets, Join a team, See games, Shop gear, Buy tickets, Donate.

## Spacing ✅
Based on the 8px grid (Material Design and most design systems), card padding of 16–24px, gaps of 16–24px between cards, and the rule that space inside a card is never bigger than space between cards. Tap targets follow WCAG 2.2 (24px minimum) and Apple's 44px, with at least 8px between them.

| | Phone | Tablet / desktop |
|---|---|---|
| Screen edge to content | 16px | 24px |
| Inside each card | 16px | 24px |
| Between cards | 16px | 24px |
| Between page sections | 48px | 48px |
| Logo panel padding | 32 / 24px | 48px |
| Smallest tap target | 44px | 44px |
| Closest two tap targets | 8px | 8px |

All values are measured on the rendered page and are multiples of 8, or 4 for small half-steps.

## Skeleton loading layouts ✅
"Next game" and "Teams" each have a loading version (grey shimmering blocks) that's the same size and shape as the real card, so nothing jumps when data arrives. Screen readers hear "Loading…". The shimmer stops if "reduce motion" is on.
They switch on in Phase 2, when real data comes from the server. Preview at `/preview/loading`.

## The list

| Item | What it does | Status |
|---|---|---|
| Reserved bold width | Links that turn bold on hover keep the same width, so nothing next to them shifts. | ✅ Top and footer links. Tested: neighbours move 0.00px. |
| Text-box trim | Cuts the invisible space above capitals and below letters, so text sits truly centred in buttons and boxes. | ✅ Headings and buttons. Newer browsers only; others look as before. |
| Underline offset | Moves link underlines down a little so they don't cut through g, y, p. | ✅ All links. |
| Superscript spacing | Small raised text (1st, 2nd, footnotes) doesn't push lines apart. | ✅ Site-wide rule. No superscripts on the page yet, but ready for standings ("1st"). |
| Fluid type | Text sizes grow smoothly between phone and big screen instead of jumping at set widths. Still follows the phone's own text-size setting. | ✅ Five-step size scale used across the site. |
| Curly quotes | Real ’ and “ ” instead of straight ' and ". | ✅ All page text. Quotes also hang just outside the text edge in Safari. |
| Truncate files in the middle | Long file names show the start and the end (`team-photo…final.jpg`) so you can tell them apart. | ⏳ Phase 3. There are no file lists until admins upload photos. |
| Auto hyphenation | Long words break with a hyphen on narrow phones instead of leaving big gaps. | ✅ Paragraphs, words of 7+ letters only. Not headings. |
| Line-clamp titles | Caps a text box at a set number of lines with "…", and shows the full text on hover or long-press. | ✅ Team names, game team names, guest box notes, menu items. |
| Optimistic updates | The screen changes as soon as you tap Save, then quietly fixes itself if the server says no. | ⏳ Phase 2–3. Nothing can be saved yet. Planned for posting scores and admin edits. |
| Command menu | Press Ctrl K (⌘ K on Mac) to jump to any page by typing. | ✅ Arrow keys, Enter, Esc. Tested. |
| Shortcut hints | Shows the keys (Ctrl K, ↑ ↓, Enter, Esc) next to the matching buttons. | ✅ Only for keyboard and mouse users. Hidden on phones and tablets (tested). |
| Undo toasts | A small "Deleted. Undo" message after deleting something, instead of an "Are you sure?" box. | ⏳ Phase 3. Nothing can be deleted until the admin area exists. |
| Stale-while-revalidate | Shows the last saved copy instantly, then swaps in fresh data in the background. | ⏳ Phase 2 (schedule, scores, teams) and Phase 5 (Cloudflare caching rules). No live data yet. |
| Pre-rendering | Pages are built ahead of time as ready-made files, so they arrive complete and fast. Links also start loading when you hover over them. | ✅ Every page is pre-built. |
| Blurhash placeholders | A tiny blurred preview of an image shows instantly while the real one loads. | ✅ Court background and logo. I used inlined 24px blurred images (150 and 450 bytes) instead of the Blurhash library: same effect, no extra code to download. |
| View transitions | A quick, smooth cross-fade between pages instead of a hard flash, while the header stays put. | ✅ Browsers that support it; skipped when "reduce motion" is on. |
| Side menu | The menu slides in from the right, under the Menu button. "Teams" opens a second list of every team. | ✅ Clicking or tapping anywhere outside the panel closes it, as do Esc and the close button. Tested on phone and desktop (2026-12-23). |
| Interruptible animations | If you grab something mid-animation, it follows your finger from where it is instead of jumping. | ✅ The menu and its Teams list use transitions (not one-way animations), so closing mid-slide reverses smoothly. |
| Predictive back | The phone's back gesture or button closes an open menu instead of leaving the page. | ✅ Tested: Back closes the menu and stays on the page. |
| Hit slop | Small links get a bigger invisible tap area (at least 44px tall) without looking bigger. | ✅ "Create a player account" goes from 15px to 45px tall. Other links and buttons are already 44px+. |
| Safe area insets | Keeps content clear of the notch, rounded corners and the iPhone home bar. | ✅ Header, page sides, footer and the side menu. |
| One-time code autofill | Phones offer to paste the code from a text or email in one tap. | ⏳ Phase 3, on the email-check and log-in code screens. |
| Tabular numbers | All digits are the same width, so scores and times line up and don't wobble when they change. | ✅ Scores. A `.tabular` style is ready for schedules and standings. |
| Balanced headlines | Headings split evenly across lines, with no single word left alone. Paragraphs avoid one-word last lines. | ✅ All headings and paragraphs. |
| Continuous corners | Smoother "squircle" corners like iPhone app icons, instead of plain rounded corners. | ✅ Panels, buttons and skeletons, in browsers that support it (others keep normal rounded corners). |
| Idempotency keys | Stops a double-tap or a bad connection from charging someone twice or saving a sign-up twice. | ⏳ Phase 2 (sign-ups) and Phase 4 (Stripe, which supports these keys directly). No forms or payments yet. |
| Amazon safe triangle | Lets your mouse move diagonally to a sub-menu without the menu closing on the way. | ⏳ Not needed yet: there are no hover drop-down menus. Planned if "Teams" becomes a drop-down once there are several teams. |

## Speed (clean start, median of 5)
Desktop 0.21 s, phone on 4G 1.48 s, slow 3G 6.6 s. Layout jumping 0.001, where under 0.1 counts as good.

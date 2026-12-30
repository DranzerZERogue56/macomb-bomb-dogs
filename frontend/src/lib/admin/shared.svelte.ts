// Shared bits for the admin area.
import { api, ApiError } from '#lib/http.ts';

export type Team = { id: string; slug: string; name: string; accent_hex: string | null };
export type Program = {
	id: string;
	kind: string;
	slug: string;
	name: string;
	status: string;
	starts_on: string;
	registration_opens_at: string;
	registration_closes_at: string;
	fee_cents: number;
	capacity: number | null;
	spots_left: number | null;
	venue: string | null;
	details: string | null;
	required_documents: string[];
};
export type Overview = { is_league_admin: boolean; is_it_admin: boolean; teams: Team[]; all_teams: Team[]; programs: Program[] };

/** The program to show first: the newest season, or else the newest program. */
export const firstSeason = (programs: Program[]): string => (programs.find((p) => p.kind === 'season') ?? programs[0])?.id ?? '';

/** Set when risky work needs a fresh two-step code; the page shows the prompt. */
export const fresh = $state({ needed: false });

/** Turns an error into a message, and asks for a fresh code when needed. */
export function explain(e: unknown): ApiError {
	const err = e instanceof ApiError ? e : new ApiError(0, 'error', 'Something went wrong. Please try again.');
	if (err.code === 'two_step_again') fresh.needed = true;
	return err;
}

const detroit = new Intl.DateTimeFormat('en-US', {
	weekday: 'short',
	month: 'short',
	day: 'numeric',
	hour: 'numeric',
	minute: '2-digit',
	timeZone: 'America/Detroit'
});
export const when = (iso: string) => detroit.format(new Date(iso));

/** For <input type="datetime-local">: the browser's local time, no seconds. */
export function toLocalInput(iso: string): string {
	const d = new Date(iso);
	const pad = (n: number) => String(n).padStart(2, '0');
	return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}
export const fromLocalInput = (v: string) => (v ? new Date(v).toISOString() : '');

/** Dollars typed by a person to whole cents ("45", "45.5", "$45.50"). */
export function toCents(v: string): number {
	const n = Number(v.replace(/[$,\s]/g, ''));
	return Number.isFinite(n) ? Math.round(n * 100) : NaN;
}
export const fromCents = (c: number) => (c / 100).toFixed(2);

/** One game on the calendar or the game-day desk (GET /admin/calendar). */
export type CalGame = {
	id: string;
	program_id: string;
	home_team_id: string;
	home_team: string;
	away_team_id: string | null;
	away_team: string | null;
	starts_at: string;
	/** "2027-01-05", in the league's time zone. */
	day: string;
	venue: string;
	status: 'scheduled' | 'live' | 'final' | 'postponed' | 'cancelled';
	period: number | null;
	home_score: number | null;
	away_score: number | null;
	scorekeepers: string[];
};
export type Clash = { kind: 'team_twice' | 'gym_busy'; first: string; second: string };
export type Calendar = { games: CalGame[]; clashes: Clash[]; is_league_admin: boolean };

export function loadCalendar(from: Date, to: Date): Promise<Calendar> {
	const q = new URLSearchParams({ from: from.toISOString(), to: to.toISOString() });
	return api<Calendar>('GET', `/api/v1/admin/calendar?${q}`);
}

export const clashWords: Record<Clash['kind'], string> = {
	team_twice: 'A team has two games that day',
	gym_busy: 'Two games in the same gym less than 90 minutes apart'
};

/** "Q3", "OT", "OT2". */
export const periodLabel = (p: number | null) => (p === null ? '' : p <= 4 ? `Q${p}` : p === 5 ? 'OT' : `OT${p - 4}`);

const clock = new Intl.DateTimeFormat('en-US', { hour: 'numeric', minute: '2-digit', timeZone: 'America/Detroit' });
export const timeAt = (iso: string) => clock.format(new Date(iso));

/** The body PUT /admin/games/{id} wants, from a calendar row, with changes. */
export function gameBody(g: CalGame, change: Partial<{ starts_at: string; venue: string; status: string }>) {
	return {
		away_team_id: g.away_team_id,
		starts_at: change.starts_at ?? g.starts_at,
		venue: change.venue ?? g.venue,
		status: change.status ?? g.status,
		home_score: g.home_score,
		away_score: g.away_score
	};
}

/** Midnight at the start of a "2027-01-05" day, in this browser's time. */
export const startOfDay = (ymd: string) => new Date(`${ymd}T00:00:00`);
export function ymdOf(d: Date): string {
	const pad = (n: number) => String(n).padStart(2, '0');
	return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}
export function addDays(d: Date, n: number): Date {
	const c = new Date(d);
	c.setDate(c.getDate() + n);
	return c;
}

/** Lets one tab open another on a given game (Schedule -> Scores). */
export const focus = $state({ tab: '', game: '' });

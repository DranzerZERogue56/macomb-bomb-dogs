// Shared bits for schedule, game, team and scorebook pages.
// Pages are static files, so the game or team comes from the address: /game?id=…, /team?slug=….

export type ScheduleGame = {
	id: string;
	starts_at: string;
	venue: string;
	status: 'scheduled' | 'live' | 'final' | 'postponed' | 'cancelled';
	period: number | null;
	home_slug: string;
	away_slug: string | null;
	home_team: string;
	away_team: string | null;
	home_score: number | null;
	away_score: number | null;
};

export type Side = { slug: string; name: string; score: number | null };
export type GameHead = {
	id: string;
	starts_at: string;
	venue: string;
	status: ScheduleGame['status'];
	period: number | null;
	period_label: string | null;
	home: Side;
	away: Side | null;
};

/** One player's line. Guests get "Jordan S."; teammates get whole names on top. */
export type Line = {
	roster_id: string;
	name: string;
	number: number | null;
	position: string | null;
	/** Shown only for players 18 and over, e.g. `6' 2"`. */
	height?: string | null;
	weight_lb?: number | null;
	/** 18 or over: has a public player card. */
	adult?: boolean;
	ftm: number;
	fg2: number;
	fg3: number;
	points: number;
};

export const teamHref = (slug: string) => `/team?slug=${encodeURIComponent(slug)}`;
export const playerHref = (rosterId: string) => `/player?id=${encodeURIComponent(rosterId)}`;
/** Tenths to one decimal: 125 is "12.5". */
export const tenthsText = (t: number) => `${Math.floor(t / 10)}.${t % 10}`;
export const gameHref = (id: string) => `/game?id=${encodeURIComponent(id)}`;
export const scoreHref = (id: string) => `/score?game=${encodeURIComponent(id)}`;

/** Reads ?name= from the address. Static pages do this after they load. */
export function param(name: string): string {
	return new URLSearchParams(location.search).get(name) ?? '';
}

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
export const isId = (s: string) => UUID.test(s);
export const isSlug = (s: string) => /^[a-z0-9]+(-[a-z0-9]+)*$/.test(s) && s.length <= 60;

const day = new Intl.DateTimeFormat('en-US', { weekday: 'long', month: 'long', day: 'numeric', timeZone: 'America/Detroit' });
const time = new Intl.DateTimeFormat('en-US', { hour: 'numeric', minute: '2-digit', timeZone: 'America/Detroit' });
const short = new Intl.DateTimeFormat('en-US', { weekday: 'short', month: 'short', day: 'numeric', timeZone: 'America/Detroit' });

export const dayOf = (iso: string) => day.format(new Date(iso));
export const timeOf = (iso: string) => time.format(new Date(iso));
export const shortDay = (iso: string) => short.format(new Date(iso));

export const statusWord: Record<ScheduleGame['status'], string> = {
	scheduled: '',
	live: 'Live',
	final: 'Final',
	postponed: 'Postponed',
	cancelled: 'Cancelled'
};

export const positionName: Record<string, string> = {
	PG: 'Point guard',
	SG: 'Shooting guard',
	SF: 'Small forward',
	PF: 'Power forward',
	C: 'Center'
};

/** Points per game, one decimal. */
export const perGame = (points: number, games: number) => (games > 0 ? (points / games).toFixed(1) : '–');

/** Calls `fn` every `ms` while `active()` is true and the tab is visible. Returns a stop function. */
export function poll(fn: () => Promise<void>, ms: number, active: () => boolean): () => void {
	let stopped = false;
	let timer: ReturnType<typeof setTimeout>;
	const tick = async () => {
		if (stopped) return;
		if (active() && document.visibilityState === 'visible') await fn().catch(() => undefined);
		timer = setTimeout(tick, ms);
	};
	timer = setTimeout(tick, ms);
	return () => {
		stopped = true;
		clearTimeout(timer);
	};
}

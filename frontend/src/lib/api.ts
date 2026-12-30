// Talking to the LBA backend (Phase 2).
// The address comes from VITE_API_URL at build time; while building on this PC
// it falls back to the local Rust server.
import type { Game } from './NextGame.svelte';
import type { Team } from './TeamList.svelte';
import { logoFor } from './teams.ts';
import { gameHref, teamHref } from './games.ts';

export const API_URL: string = import.meta.env.VITE_API_URL ?? 'http://localhost:8080';

type ApiGame = {
	id: string;
	starts_at: string;
	venue: string;
	status: string;
	home_team: string;
	away_team: string | null;
	home_score: number | null;
	away_score: number | null;
};
type ApiTeam = { slug: string; name: string; accent_hex: string | null };

export type HomeData = { game: Game | null; teams: Team[] };

const when = new Intl.DateTimeFormat('en-US', {
	weekday: 'long',
	month: 'long',
	day: 'numeric',
	hour: 'numeric',
	minute: '2-digit',
	timeZone: 'America/Detroit'
});

function toGame(g: ApiGame): Game {
	const at = when.format(new Date(g.starts_at)).replace(/, (\d+:\d+)/, ' at $1');
	const place = g.venue && g.venue !== 'To be announced' ? ` at ${g.venue}` : '';
	return {
		home: g.home_team,
		away: g.away_team ?? 'To be announced',
		homeScore: g.home_score ?? undefined,
		awayScore: g.away_score ?? undefined,
		when: g.status === 'live' ? 'Live now' : `${at}${place}`,
		href: gameHref(g.id)
	};
}

async function getJson<T>(path: string, signal: AbortSignal): Promise<T> {
	const res = await fetch(`${API_URL}${path}`, { signal, headers: { accept: 'application/json' } });
	if (!res.ok) throw new Error(`${path}: ${res.status}`);
	return res.json() as Promise<T>;
}

/** Next game and teams for the home page. */
export async function loadHome(signal: AbortSignal): Promise<HomeData> {
	const [g, t] = await Promise.all([
		getJson<{ game: ApiGame | null }>('/api/v1/games/next', signal),
		getJson<{ teams: ApiTeam[] }>('/api/v1/teams', signal)
	]);
	return {
		game: g.game ? toGame(g.game) : null,
		teams: t.teams.map((x) => ({
			name: x.name,
			href: teamHref(x.slug),
			colour: x.accent_hex ?? undefined,
			logo: logoFor(x.slug)
		}))
	};
}

// Stale-while-revalidate: show the last copy straight away, then refresh it.
const CACHE_KEY = 'lba:home:v3';

export function cachedHome(): HomeData | null {
	try {
		const raw = localStorage.getItem(CACHE_KEY);
		return raw ? (JSON.parse(raw) as HomeData) : null;
	} catch {
		return null;
	}
}

export function saveHome(data: HomeData): void {
	try {
		localStorage.setItem(CACHE_KEY, JSON.stringify(data));
	} catch {
		// Private browsing or storage full: just skip the cache.
	}
}

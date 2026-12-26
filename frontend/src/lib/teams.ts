import type { Team } from './TeamList.svelte';
import { teamHref } from './games.ts';

/**
 * League teams we have artwork for. The live list still comes from the backend
 * (admins add teams there); this only supplies each team's logo and is the
 * fallback list when the backend can't be reached.
 */
const known: Record<string, { name: string; colour: string }> = {
	'macomb-bomb-dogs': { name: 'Macomb Bomb Dogs', colour: '#1E6FD9' },
	'midwest-falcons': { name: 'Midwest Falcons', colour: '#1F4FD1' },
	'gary-bulldogs': { name: 'Gary Bulldogs', colour: '#D7261E' },
	'quad-city-showtime': { name: 'Quad City Showtime', colour: '#1565D8' },
	'remember-the-game': { name: 'Remember The Game', colour: '#A9ADB3' },
	'illinois-gold-bulls': { name: 'Illinois Gold Bulls', colour: '#D4A017' }
};

/** Logo path for a team, or undefined when we have no artwork for it. */
export function logoFor(slug: string): string | undefined {
	return slug in known ? `/teams/${slug}.webp` : undefined;
}

export const fallbackTeams: Team[] = Object.entries(known).map(([slug, t]) => ({
	name: t.name,
	href: teamHref(slug),
	colour: t.colour,
	logo: logoFor(slug)
}));

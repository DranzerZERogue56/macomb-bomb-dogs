// Calendar feeds and map links (design §13n).
import { API_URL } from '#lib/api.ts';

/** The full https address of a calendar feed, from its API path. */
export const feedUrl = (path: string) => new URL(path, API_URL).toString();
/** Phones and Macs open webcal:// links in their calendar app. */
export const webcalUrl = (path: string) => feedUrl(path).replace(/^https?:\/\//, 'webcal://');
/** Google Calendar's "add by address" page. */
export const googleUrl = (path: string) => `https://calendar.google.com/calendar/r?cid=${encodeURIComponent(webcalUrl(path))}`;

export const leagueFeed = '/api/v1/calendar/league.ics';
export const teamFeed = (slug: string) => `/api/v1/calendar/teams/${encodeURIComponent(slug)}.ics`;

/**
 * A Maps search for a gym. Games only have a gym name (teams come from several
 * states, so no state is guessed); if an admin types a full street address
 * into the gym field, the link lands exactly.
 */
export function mapHref(venue: string): string | null {
	const v = venue.trim();
	if (!v || v === 'To be announced') return null;
	return `https://www.google.com/maps/search/?api=1&query=${encodeURIComponent(v)}`;
}

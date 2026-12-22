// Shared bits for the admin area.
import { ApiError } from '#lib/http.ts';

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
	required_documents: string[];
};
export type Overview = { is_league_admin: boolean; teams: Team[]; all_teams: Team[]; programs: Program[] };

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

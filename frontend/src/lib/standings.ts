// The standings table and how its numbers are written.
import type { ScheduleGame } from './games.ts';

export type Standing = {
	rank: number;
	slug: string;
	name: string;
	accent_hex: string | null;
	wins: number;
	losses: number;
	ties: number;
	points_for: number;
	points_against: number;
	diff: number;
	/** Thousandths (667 is .667); null before the first game. */
	pct: number | null;
	/** Half games (3 is 1.5 games behind). */
	behind_halves: number;
	next_game: ScheduleGame | null;
	/** Last five results, newest first. */
	last5: ('W' | 'L' | 'T')[];
};

export type Standings = { program: { slug: string; name: string } | null; standings: Standing[] };

/** "2-1", or "2-1-1" when there's a tie. */
export const recordText = (s: { wins: number; losses: number; ties: number }) => `${s.wins}-${s.losses}${s.ties ? `-${s.ties}` : ''}`;

/** ".667", "1.000", or a dash before the first game. */
export const pctText = (pct: number | null) => (pct === null ? '–' : pct >= 1000 ? '1.000' : `.${String(pct).padStart(3, '0')}`);

/** Games behind the leader: "–" for none, "1.5" for three half games. */
export const behindText = (halves: number) => (halves <= 0 ? '–' : halves % 2 ? `${(halves - 1) / 2}.5` : String(halves / 2));

/** "+12", "-4", "0". */
export const diffText = (d: number) => (d > 0 ? `+${d}` : String(d));

export function ordinal(n: number): string {
	const tens = n % 100;
	if (tens >= 11 && tens <= 13) return `${n}th`;
	return `${n}${{ 1: 'st', 2: 'nd', 3: 'rd' }[n % 10] ?? 'th'}`;
}

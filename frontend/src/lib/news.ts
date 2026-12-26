// League and team announcements (design §13s).
import { API_URL } from '#lib/api.ts';

export type Post = {
	id: string;
	team_id: string | null;
	team_slug: string | null;
	team_name: string | null;
	title: string;
	body: string;
	email: boolean;
	created_at: string;
};

/** League posts, plus one team's when a slug is given. Newest first. */
export async function loadNews(team?: string): Promise<Post[]> {
	const q = team ? `?team=${encodeURIComponent(team)}` : '';
	const r = await fetch(`${API_URL}/api/v1/announcements${q}`);
	if (!r.ok) throw new Error('news');
	return ((await r.json()) as { announcements: Post[] }).announcements;
}

const day = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', timeZone: 'America/Detroit' });
export const postedOn = (iso: string) => day.format(new Date(iso));

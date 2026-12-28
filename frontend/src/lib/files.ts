// Public PDF documents (design §18).
import { API_URL } from '#lib/api.ts';

export type Doc = {
	id: string;
	team_id: string | null;
	team_name: string | null;
	title: string;
	url: string;
	bytes: number;
	created_at: string;
};

/** League documents, plus one team's when a slug is given. */
export async function loadFiles(team?: string): Promise<Doc[]> {
	const q = team ? `?team=${encodeURIComponent(team)}` : '';
	const r = await fetch(`${API_URL}/api/v1/files${q}`);
	if (!r.ok) throw new Error('files');
	return ((await r.json()) as { files: Doc[] }).files;
}

export const fileSize = (n: number) => (n >= 1024 * 1024 ? `${(n / 1024 / 1024).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`);

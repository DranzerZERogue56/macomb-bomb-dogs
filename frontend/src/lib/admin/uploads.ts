// The upload queue (design §18): the server answers "queued" straight away;
// this waits for the worker to finish.
import { api } from '#lib/http.ts';

export type Upload = {
	id: string;
	kind: 'photo' | 'pdf';
	status: 'queued' | 'ready' | 'failed';
	error: string | null;
	label: string;
};

/** Checks every 1.5 seconds, for up to 2 minutes. `null`: still processing. */
export async function waitForUpload(id: string): Promise<Upload | null> {
	for (let i = 0; i < 80; i++) {
		await new Promise((r) => setTimeout(r, 1500));
		const u = await api<Upload>('GET', `/api/v1/admin/uploads/${id}`, undefined, { noCache: true }).catch(() => null);
		if (u && u.status !== 'queued') return u;
	}
	return null;
}

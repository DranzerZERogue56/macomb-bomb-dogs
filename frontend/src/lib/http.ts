// Every call to the LBA backend goes through here (design §9, §11).
// - The login lives in an HttpOnly cookie the page can't read; `credentials: 'include'` sends it.
// - Saves carry the form token (x-csrf-token) from GET /me, and an Idempotency-Key
//   so a retry after a dropped connection can never save twice.
import { API_URL } from './api.ts';
import { setSignedIn } from './session.svelte.ts';

export type FieldError = { field: string; message: string };

export class ApiError extends Error {
	constructor(
		public status: number,
		public code: string,
		message: string,
		public fields: FieldError[] = []
	) {
		super(message);
	}
	/** The message for one field, if the server flagged it. */
	field(name: string): string | undefined {
		return this.fields.find((f) => f.field === name)?.message;
	}
}

let csrf = '';
export function setCsrf(token: string | undefined | null): void {
	if (token) csrf = token;
}

/** Ends the session on the server and forgets it here. */
export async function logOut(): Promise<void> {
	await api('POST', '/api/v1/session/end').catch(() => undefined);
	csrf = '';
	setSignedIn(false);
}

type Options = {
	/** Reuse the same key when retrying the same save. */
	idempotencyKey?: string;
	signal?: AbortSignal;
	/** Raw body (photos) instead of JSON. */
	raw?: { body: Blob; type: string };
	/** Skip the browser's copy of public data (admins must see their change at once). */
	noCache?: boolean;
};

export function newKey(): string {
	return crypto.randomUUID();
}

export async function api<T = unknown>(
	method: 'GET' | 'POST' | 'PUT' | 'DELETE',
	path: string,
	body?: unknown,
	opts: Options = {}
): Promise<T> {
	const headers: Record<string, string> = { accept: 'application/json' };
	let payload: BodyInit | undefined;
	if (method !== 'GET') {
		headers['idempotency-key'] = opts.idempotencyKey ?? newKey();
		if (csrf) headers['x-csrf-token'] = csrf;
		if (opts.raw) {
			headers['content-type'] = opts.raw.type;
			payload = opts.raw.body;
		} else {
			headers['content-type'] = 'application/json';
			payload = JSON.stringify(body ?? {});
		}
	}
	// Busy (503): wait a moment and try again with the same key, a few times.
	for (let attempt = 0; ; attempt++) {
		let res: Response;
		try {
			res = await fetch(`${API_URL}${path}`, {
				method,
				headers,
				body: payload,
				credentials: 'include',
				cache: opts.noCache ? 'no-store' : 'default',
				signal: opts.signal
			});
		} catch (e) {
			if ((e as Error).name === 'AbortError') throw e;
			throw new ApiError(0, 'offline', 'We couldn’t reach the LBA server. Check your connection and try again.');
		}
		if (res.status === 503 && attempt < 3) {
			await new Promise((r) => setTimeout(r, 800 * (attempt + 1)));
			continue;
		}
		if (res.status === 204) return undefined as T;
		const data = await res.json().catch(() => null);
		if (data && typeof data === 'object' && 'csrf_token' in data) setCsrf(String(data.csrf_token));
		if (!res.ok) {
			const err = data?.error ?? {};
			throw new ApiError(res.status, err.code ?? 'error', err.message ?? 'Something went wrong. Please try again.', err.fields ?? []);
		}
		return data as T;
	}
}

/** The bot check. Cloudflare Turnstile is switched on in Phase 5; until then the
 * server accepts any token in development. */
export function botToken(): string {
	return 'turnstile-not-set-up-yet';
}

/** Reads the one-time token from a link like /confirm#TOKEN, then removes it
 * from the address bar so it isn't left in history or shared by accident. */
export function takeHashToken(): string {
	const token = location.hash.slice(1);
	if (token) history.replaceState(null, '', location.pathname);
	return token;
}

export type Role = { id: string; role: 'league_admin' | 'team_admin'; team_id: string | null; team_slug: string | null; team_name: string | null };
export type Me = {
	email: string;
	two_step_enabled: boolean;
	two_step_needed: boolean;
	is_admin: boolean;
	roles: Role[];
	recovery_codes_left: number;
	csrf_token: string;
};

/** Who is logged in, or null. */
export async function loadMe(): Promise<Me | null> {
	try {
		const me = await api<Me>('GET', '/api/v1/me');
		setSignedIn(!me.two_step_needed);
		return me;
	} catch (e) {
		if (e instanceof ApiError && e.status === 401) {
			setSignedIn(false);
			return null;
		}
		throw e;
	}
}

export function dollars(cents: number): string {
	return (cents / 100).toLocaleString('en-US', { style: 'currency', currency: 'USD' });
}

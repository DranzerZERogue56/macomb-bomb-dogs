// The cart lives in this browser only. It holds what and how many, plus a
// name and price to show. The server ignores those display copies: it looks
// up every price itself when checkout starts (design P1).
import { goto } from '$app/navigation';
import { api, ApiError } from './http.ts';

export type CartLine =
	| { kind: 'product'; id: string; name: string; unit_cents: number; qty: number; max: number }
	| { kind: 'ticket'; id: string; name: string; unit_cents: number; qty: number; max: number };

const KEY = 'lba:cart:v1';
/** Most of one thing in one order (the server checks too). */
export const MAX_QTY = 50;

function load(): CartLine[] {
	try {
		const raw = JSON.parse(localStorage.getItem(KEY) ?? '[]');
		if (!Array.isArray(raw)) return [];
		// Only keep well-formed lines with a sensible quantity.
		return raw.filter(
			(l) =>
				(l?.kind === 'product' || l?.kind === 'ticket') &&
				typeof l.id === 'string' &&
				Number.isInteger(l.qty) &&
				l.qty >= 1 &&
				l.qty <= Math.min(l.max ?? MAX_QTY, MAX_QTY)
		);
	} catch {
		return [];
	}
}

export const cart = $state({ lines: [] as CartLine[], ready: false });

export function openCart(): void {
	if (!cart.ready) {
		cart.lines = load();
		cart.ready = true;
	}
}

function save(): void {
	localStorage.setItem(KEY, JSON.stringify(cart.lines));
}

/** Whole numbers from 1 up to the line's limit; anything else is clamped. */
export function clampQty(n: number, max: number): number {
	if (!Number.isFinite(n)) return 1;
	return Math.min(Math.max(1, Math.trunc(n)), Math.min(max, MAX_QTY));
}

export function add(line: CartLine): void {
	openCart();
	const have = cart.lines.find((l) => l.kind === line.kind && l.id === line.id);
	if (have) have.qty = clampQty(have.qty + line.qty, have.max);
	else cart.lines.push({ ...line, qty: clampQty(line.qty, line.max) });
	save();
}

export function setQty(line: CartLine, qty: number): void {
	line.qty = clampQty(qty, line.max);
	save();
}

export function remove(line: CartLine): void {
	cart.lines = cart.lines.filter((l) => l !== line);
	save();
}

export function clear(): void {
	cart.lines = [];
	save();
}

export const count = () => cart.lines.reduce((n, l) => n + l.qty, 0);
/** For display only; the server works out the real total. */
export const estimate = () => cart.lines.reduce((n, l) => n + l.unit_cents * l.qty, 0);

export type PayItem =
	| { kind: 'product'; product_id: string; qty: number }
	| { kind: 'ticket'; game_id: string; qty: number }
	| { kind: 'registration_fee'; registration_id: string }
	| { kind: 'donation'; amount_cents: number };

export const cartItems = (): PayItem[] =>
	cart.lines.map((l) =>
		l.kind === 'product' ? { kind: 'product', product_id: l.id, qty: l.qty } : { kind: 'ticket', game_id: l.id, qty: l.qty }
	);

/** Only ever leave for Stripe's own checkout page, or our own test page. */
function safeCheckoutUrl(url: string): string | null {
	try {
		const u = new URL(url);
		if (u.protocol === 'https:' && u.hostname === 'checkout.stripe.com') return u.href;
		if (u.origin === location.origin && u.pathname === '/checkout/test-pay') return u.href;
	} catch {
		/* not a web address */
	}
	return null;
}

/** Starts paying. The same key is reused if the person presses the button again. */
export async function pay(items: PayItem[], idempotencyKey: string): Promise<void> {
	try {
		const r = await api<{ order_id: string; checkout_url: string }>('POST', '/api/v1/checkout', { items }, { idempotencyKey });
		const url = safeCheckoutUrl(r.checkout_url);
		if (!url) throw new ApiError(0, 'bad_url', 'Something went wrong starting the payment. Please try again.');
		location.assign(url);
	} catch (e) {
		if (e instanceof ApiError && (e.code === 'signed_out' || e.code === 'two_step_required')) {
			await goto('/login');
			return;
		}
		throw e;
	}
}

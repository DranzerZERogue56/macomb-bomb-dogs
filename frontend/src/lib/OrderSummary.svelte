<!-- The lines and total of one order, as the server reports them. -->
<script module lang="ts">
	export type OrderLine = { line_no: number; kind: string; name: string; unit_cents: number; qty: number; line_cents: number };
	export type Order = {
		id: string;
		status: 'pending' | 'paid' | 'expired' | 'needs_review';
		total_cents: number;
		refunded_cents: number;
		created_at: string;
		paid_at: string | null;
		lines: OrderLine[];
	};
	export const statusLabel: Record<Order['status'], string> = {
		pending: 'Waiting for payment',
		paid: 'Paid',
		expired: 'Cancelled or timed out, not charged',
		needs_review: 'Being checked by the league'
	};
</script>

<script lang="ts">
	import { dollars } from './http.ts';
	let { order }: { order: Order } = $props();
</script>

<ul class="lines">
	{#each order.lines as l (l.line_no)}
		<li><span>{l.qty} × {l.name}</span><span class="tabular">{dollars(l.line_cents)}</span></li>
	{/each}
	<li class="total"><span>Total</span><span class="tabular">{dollars(order.total_cents)}</span></li>
	{#if order.refunded_cents > 0}
		<li class="refund"><span>Refunded</span><span class="tabular">{dollars(order.refunded_cents)}</span></li>
	{/if}
</ul>

<style>
	.lines {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-2);
	}
	li {
		display: flex;
		justify-content: space-between;
		gap: var(--space-3);
	}
	.total {
		border-top: 1px solid var(--line);
		padding-top: var(--space-2);
		font-weight: 800;
		color: var(--chalk);
	}
	.refund {
		color: var(--muted);
	}
</style>

<script lang="ts">
	// Orders (league admins). Read-only: refunds are made in Stripe's dashboard,
	// and Stripe's message adds them here (design P6).
	import { api, dollars, type ApiError } from '#lib/http.ts';
	import { explain, when } from './shared.svelte.ts';
	import { onMount } from 'svelte';

	type Row = {
		id: string;
		buyer_email: string;
		status: 'pending' | 'paid' | 'needs_review';
		total_cents: number;
		refunded_cents: number;
		review_reason: string | null;
		created_at: string;
	};
	const label = { pending: 'Waiting for payment', paid: 'Paid', needs_review: 'Needs a look' } as const;
	let orders = $state<Row[] | null>(null);
	let error = $state<ApiError | null>(null);

	onMount(async () => {
		try {
			orders = (await api<{ orders: Row[] }>('GET', '/api/v1/admin/orders', undefined, { noCache: true })).orders;
		} catch (e) {
			error = explain(e);
		}
	});

	const review = $derived(orders?.filter((o) => o.status === 'needs_review') ?? []);
</script>

<h2>Orders</h2>
<p class="sub">The latest 200 orders. Refunds are made in Stripe and show up here on their own.</p>
{#if error}<p class="notice bad" role="alert">{error.message}</p>{/if}
{#if review.length}
	<p class="notice bad">{review.length} {review.length === 1 ? 'order needs' : 'orders need'} a look. Any refund needed was started automatically.</p>
{/if}
{#if !orders && !error}
	<div class="skeleton" style="height: 6rem"></div>
{:else if orders}
	<ul class="rows">
		{#each orders as o (o.id)}
			<li class="row">
				<div>
					<strong>{dollars(o.total_cents)}: {label[o.status]}</strong>
					<span class="sub">{when(o.created_at)}, {o.buyer_email}{o.refunded_cents ? `, ${dollars(o.refunded_cents)} refunded` : ''}</span>
					{#if o.review_reason}<span class="sub">{o.review_reason}</span>{/if}
				</div>
			</li>
		{:else}
			<li>No orders yet.</li>
		{/each}
	</ul>
{/if}

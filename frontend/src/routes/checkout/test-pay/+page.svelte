<script lang="ts">
	// Test checkout: stands in for Stripe's page while the site is being built.
	// No card, no money. The server only allows this when Stripe isn't
	// connected, and production refuses to start that way.
	import OrderSummary, { type Order } from '#lib/OrderSummary.svelte';
	import { api, ApiError, loadMe } from '#lib/http.ts';
	import { goto } from '$app/navigation';
	import { onMount } from 'svelte';

	let id = $state('');
	let order = $state<Order | null>(null);
	let problem = $state('');
	let busy = $state(false);

	onMount(async () => {
		const q = new URLSearchParams(location.search).get('order') ?? '';
		if (!/^[0-9a-f-]{36}$/i.test(q)) {
			problem = 'No order to pay.';
			return;
		}
		id = q;
		await loadMe().catch(() => null);
		try {
			order = await api<Order>('GET', `/api/v1/orders/${id}`, undefined, { noCache: true });
		} catch (e) {
			problem = (e as ApiError).message;
		}
	});

	async function finish(outcome: 'pay' | 'expire') {
		busy = true;
		try {
			await api('POST', '/api/v1/dev/test-pay', { order_id: id, outcome });
			await goto(outcome === 'pay' ? `/checkout/done?order=${id}` : `/checkout/cancelled?order=${id}`);
		} catch (e) {
			const err = e as ApiError;
			problem = err.status === 404 ? 'Test payments are switched off on this server.' : err.message;
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>Test checkout | LBA</title>
	<meta name="robots" content="noindex, nofollow" />
</svelte:head>

<section class="form-page">
	<div class="form-panel glass">
		<p class="banner">Test mode: no real card, no real money</p>
		<h1>Test checkout</h1>
		<p>On the live site this is Stripe’s secure payment page. Here you can pretend to pay, to try the whole flow.</p>
		{#if problem}
			<p class="notice bad" role="alert">{problem}</p>
		{:else if !order}
			<div class="skeleton" style="height: 5rem"></div>
		{:else if order.status !== 'pending'}
			<p class="notice">This order is no longer waiting for payment.</p>
			<div class="form-actions"><a class="btn btn-quiet" href="/checkout/done?order={id}">See the order</a></div>
		{:else}
			<OrderSummary {order} />
			<div class="form-actions">
				<button class="btn btn-action" disabled={busy} onclick={() => finish('pay')}>Pay (test)</button>
				<button class="btn btn-quiet" disabled={busy} onclick={() => finish('expire')}>Cancel</button>
			</div>
		{/if}
	</div>
</section>

<style>
	.banner {
		justify-self: start;
		font-weight: 800;
		color: var(--ink) !important;
		background: var(--gold-surface);
		border-radius: 999px;
		padding: var(--space-1) var(--space-4);
	}
</style>

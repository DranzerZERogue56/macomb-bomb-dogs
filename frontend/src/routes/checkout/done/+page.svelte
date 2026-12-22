<script lang="ts">
	// Stripe sends people here after paying. Arriving here proves nothing: the
	// order only counts as paid once Stripe's signed message reaches our server
	// (design P5). So this page asks the server, and waits.
	import OrderSummary, { statusLabel, type Order } from '#lib/OrderSummary.svelte';
	import { clear } from '#lib/cart.svelte.ts';
	import { api, ApiError, loadMe } from '#lib/http.ts';
	import { onMount } from 'svelte';

	let order = $state<Order | null>(null);
	let problem = $state('');
	let gaveUp = $state(false);

	const isId = (s: string | null) => !!s && /^[0-9a-f-]{36}$/i.test(s);

	onMount(() => {
		const id = new URLSearchParams(location.search).get('order');
		if (!isId(id)) {
			problem = 'We couldn’t tell which order this is. Your orders are listed on your account page.';
			return;
		}
		let stopped = false;
		const started = Date.now();
		(async () => {
			await loadMe().catch(() => null);
			while (!stopped) {
				try {
					order = await api<Order>('GET', `/api/v1/orders/${id}`, undefined, { noCache: true });
				} catch (e) {
					const err = e as ApiError;
					if (err.status === 401) problem = 'Please log in to see this order.';
					else if (err.status === 404) problem = 'We couldn’t find that order on your account.';
					else problem = err.message;
					return;
				}
				if (order.status !== 'pending') {
					if (order.status === 'paid' && order.lines.some((l) => l.kind === 'product' || l.kind === 'ticket')) clear();
					return;
				}
				if (Date.now() - started > 60_000) {
					gaveUp = true;
					return;
				}
				await new Promise((r) => setTimeout(r, 2000));
			}
		})();
		return () => {
			stopped = true;
		};
	});
</script>

<svelte:head>
	<title>Your payment | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page">
	<div class="form-panel glass" aria-live="polite">
		{#if problem}
			<h1>Your payment</h1>
			<p class="notice bad" role="alert">{problem}</p>
			<div class="form-actions"><a class="btn btn-quiet" href="/account">Your account</a></div>
		{:else if !order || (order.status === 'pending' && !gaveUp)}
			<h1>Confirming your payment…</h1>
			<p>This usually takes a few seconds. Please keep this page open.</p>
			<div class="skeleton" style="height: 5rem"></div>
		{:else if order.status === 'pending'}
			<h1>Still confirming</h1>
			<p>Stripe hasn’t told us about this payment yet. If you paid, it will show as paid on your account page soon, and your receipt will be emailed. You won’t be charged twice.</p>
			<OrderSummary {order} />
			<div class="form-actions"><a class="btn btn-quiet" href="/account">Your account</a></div>
		{:else if order.status === 'paid'}
			<h1>Payment received</h1>
			<p class="notice good">Thank you! A receipt is on its way to your email.</p>
			<OrderSummary {order} />
			<div class="form-actions">
				<a class="btn btn-gold" href="/account">Your orders</a>
				<a class="btn btn-quiet" href="/">Home</a>
			</div>
		{:else}
			<h1>{statusLabel[order.status]}</h1>
			{#if order.status === 'needs_review'}
				<p>Something about this payment didn’t line up, so the league is checking it. If anything needs refunding, that happens automatically and you’ll get an email.</p>
			{:else}
				<p>This order wasn’t paid, so nothing was charged.</p>
			{/if}
			<OrderSummary {order} />
			<div class="form-actions"><a class="btn btn-quiet" href="/account">Your account</a></div>
		{/if}
	</div>
</section>

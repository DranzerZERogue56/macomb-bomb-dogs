<script lang="ts">
	// Stripe sends people here if they press "back" on its checkout page. We
	// cancel the unpaid order so its tickets or items go back on sale.
	import { api, loadMe } from '#lib/http.ts';
	import { onMount } from 'svelte';

	let done = $state(false);

	onMount(async () => {
		const id = new URLSearchParams(location.search).get('order');
		if (id && /^[0-9a-f-]{36}$/i.test(id)) {
			await loadMe().catch(() => null);
			await api('POST', `/api/v1/orders/${id}/cancel`).catch(() => undefined);
		}
		done = true;
	});
</script>

<svelte:head>
	<title>Payment cancelled | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page">
	<div class="form-panel glass" aria-live="polite">
		<h1>Payment cancelled</h1>
		{#if !done}
			<div class="skeleton" style="height: 3rem"></div>
		{:else}
			<p>Nothing was charged. Anything in your cart is still there if you want to try again.</p>
			<div class="form-actions">
				<a class="btn btn-gold" href="/cart">Back to your cart</a>
				<a class="btn btn-quiet" href="/">Home</a>
			</div>
		{/if}
	</div>
</section>

<script lang="ts">
	import CartBar from '#lib/CartBar.svelte';
	import Qty from '#lib/Qty.svelte';
	import { add, MAX_QTY } from '#lib/cart.svelte.ts';
	import { api, dollars } from '#lib/http.ts';
	import { onMount } from 'svelte';

	type Product = { id: string; slug: string; name: string; description: string; price_cents: number; sold_out: boolean };
	let products = $state<Product[] | null>(null);
	let failed = $state(false);
	let qty = $state<Record<string, number>>({});
	let added = $state('');

	onMount(async () => {
		try {
			products = (await api<{ products: Product[] }>('GET', '/api/v1/shop')).products;
			for (const p of products) qty[p.id] = 1;
		} catch {
			failed = true;
		}
	});

	function addToCart(p: Product) {
		add({ kind: 'product', id: p.id, name: p.name, unit_cents: p.price_cents, qty: qty[p.id] ?? 1, max: MAX_QTY });
		added = `${qty[p.id]} × ${p.name} added to your cart.`;
	}
</script>

<svelte:head>
	<title>Shop | LBA</title>
	<meta name="description" content="Gear from the Liberty Basketball Association." />
</svelte:head>

<section class="store">
	<h1>Shop</h1>
	<p class="lede">Pay securely by card through Stripe. You’ll need a player account to check out.</p>
	<p class="visually-hidden" role="status">{added}</p>

	{#if failed}
		<p class="notice bad" role="alert">We couldn’t load the shop. Please try again in a moment.</p>
	{:else if !products}
		<div class="grid" aria-busy="true">
			{#each [1, 2, 3] as i (i)}<div class="skeleton" style="height: 11rem"></div>{/each}
		</div>
	{:else if products.length === 0}
		<p class="notice">Nothing is for sale right now. Check back soon.</p>
	{:else}
		<ul class="grid">
			{#each products as p (p.id)}
				<li class="item glass">
					<h2>{p.name}</h2>
					{#if p.description}<p class="desc">{p.description}</p>{/if}
					<p class="price tabular">{dollars(p.price_cents)}</p>
					{#if p.sold_out}
						<p class="sold">Sold out</p>
					{:else}
						<div class="buy">
							<Qty bind:value={qty[p.id]} max={MAX_QTY} label="How many {p.name}" />
							<button class="btn btn-gold" onclick={() => addToCart(p)}>Add to cart</button>
						</div>
					{/if}
				</li>
			{/each}
		</ul>
		{#if added}<p class="notice good" aria-hidden="true">{added}</p>{/if}
	{/if}
	<CartBar />
</section>

<style>
	.store {
		margin-top: var(--space-6);
		display: grid;
		gap: var(--space-4);
	}
	h1 {
		font-size: var(--step-3);
		color: var(--gold);
	}
	.lede {
		color: var(--muted);
		max-width: 60ch;
	}
	.grid {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--card-gap);
		grid-template-columns: repeat(auto-fill, minmax(16rem, 1fr));
	}
	.item {
		border-radius: var(--radius-panel);
		padding: var(--card-pad);
		display: grid;
		gap: var(--space-3);
		align-content: start;
	}
	h2 {
		font-size: var(--step-1);
		color: var(--chalk);
	}
	.desc {
		color: var(--muted);
		font-size: var(--step--1);
	}
	.price {
		font-size: var(--step-2);
		font-weight: 800;
		color: var(--gold);
	}
	.sold {
		font-weight: 700;
		color: var(--muted);
	}
	.buy {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-3);
		align-items: center;
	}
</style>

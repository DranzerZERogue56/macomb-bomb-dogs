<script lang="ts">
	import Qty from '#lib/Qty.svelte';
	import { cart, cartItems, estimate, openCart, pay, remove, setQty } from '#lib/cart.svelte.ts';
	import { ApiError, dollars, loadMe, newKey } from '#lib/http.ts';
	import { onMount } from 'svelte';

	let signedIn = $state<boolean | null>(null);
	let busy = $state(false);
	let error = $state('');
	let key = newKey();

	onMount(async () => {
		openCart();
		signedIn = !!(await loadMe().catch(() => null));
	});

	// Any change to the cart is a different request: use a new key.
	function changed() {
		key = newKey();
		error = '';
	}

	async function checkout() {
		busy = true;
		error = '';
		try {
			await pay(cartItems(), key);
		} catch (e) {
			const err = e as ApiError;
			error = err.fields?.[0]?.message ?? err.message;
			if (err.status === 422 || err.status === 409) key = newKey();
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>Your cart | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page wide">
	<div class="form-panel glass">
		<h1>Your cart</h1>
		{#if !cart.ready}
			<div class="skeleton" style="height: 6rem"></div>
		{:else if cart.lines.length === 0}
			<p>Your cart is empty.</p>
			<div class="form-actions">
				<a class="btn btn-gold" href="/shop">Go to the shop</a>
				<a class="btn btn-quiet" href="/tickets">Buy tickets</a>
			</div>
		{:else}
			<ul class="lines">
				{#each cart.lines as line (line.kind + line.id)}
					<li class="line">
						<div class="what">
							<strong>{line.name}</strong>
							<span class="sub tabular">{dollars(line.unit_cents)} each</span>
						</div>
						<Qty
							value={line.qty}
							max={line.max}
							label="How many {line.name}"
							onchange={(n) => {
								setQty(line, n);
								changed();
							}}
						/>
						<span class="sum tabular">{dollars(line.unit_cents * line.qty)}</span>
						<button
							class="btn btn-quiet small"
							onclick={() => {
								remove(line);
								changed();
							}}>Remove<span class="visually-hidden"> {line.name}</span></button
						>
					</li>
				{/each}
			</ul>
			<p class="total">Total <span class="tabular">{dollars(estimate())}</span></p>
			<p class="small-print">Prices are checked again when you pay. You’ll pay on Stripe’s secure page; your card details never reach the LBA.</p>
			{#if error}<p class="notice bad" role="alert">{error}</p>{/if}
			{#if signedIn === false}
				<p class="notice">Please <a href="/login">log in</a> or <a href="/account/create">create an account</a> to pay. Your cart will still be here.</p>
			{/if}
			<div class="form-actions">
				<button class="btn btn-action" onclick={checkout} disabled={busy || signedIn !== true}>
					{busy ? 'Opening secure checkout…' : 'Pay with card'}
				</button>
				<a class="btn btn-quiet" href="/shop">Keep shopping</a>
			</div>
		{/if}
	</div>
</section>

<style>
	.lines {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-3);
	}
	.line {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-3);
		align-items: center;
		padding: var(--space-3);
		border: 1px solid var(--line);
		border-radius: 12px;
		background: rgb(10 10 10 / 0.4);
	}
	.what {
		display: grid;
		gap: var(--space-1);
		flex: 1 1 14rem;
	}
	.sub,
	.small-print {
		color: var(--muted);
		font-size: var(--step--1);
	}
	.sum {
		font-weight: 800;
		min-width: 5.5rem;
		margin-left: auto;
		text-align: right;
	}
	.total {
		display: flex;
		justify-content: space-between;
		font-size: var(--step-2);
		font-weight: 800;
		color: var(--chalk);
		border-top: 1px solid var(--line);
		padding-top: var(--space-3);
	}
	.total span {
		color: var(--gold);
	}
	.notice a {
		color: var(--gold);
	}
	.small {
		min-height: 44px;
	}
</style>

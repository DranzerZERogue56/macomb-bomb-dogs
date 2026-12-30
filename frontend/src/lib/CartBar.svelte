<!--
	"View cart" bar: sticks to the bottom of the screen, in thumb reach,
	once something is in the cart.
-->
<script lang="ts">
	import { cart, count, estimate, openCart } from './cart.svelte.ts';
	import { dollars } from './http.ts';
	import { onMount } from 'svelte';

	onMount(openCart);
	const n = $derived(count());
</script>

{#if cart.ready && n > 0}
	<div class="cart-bar">
		<a class="btn btn-action" href="/cart">
			View cart: {n} {n === 1 ? 'item' : 'items'}, {dollars(estimate())}
		</a>
	</div>
{/if}

<style>
	.cart-bar {
		position: sticky;
		bottom: calc(var(--space-4) + var(--safe-bottom));
		display: flex;
		justify-content: center;
		margin-top: var(--space-5);
		z-index: 5;
	}
	.cart-bar .btn {
		min-height: 52px;
		width: min(100%, 28rem);
		box-shadow: 0 10px 30px rgb(0 0 0 / 0.55);
	}
</style>

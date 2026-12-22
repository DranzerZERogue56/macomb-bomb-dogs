<!--
	How many: minus, number, plus. Never below 1 or above `max`, so a zero or
	negative amount can't even be typed in. (The server refuses them anyway.)
-->
<script lang="ts">
	import { clampQty } from './cart.svelte.ts';

	let {
		value = $bindable(1),
		max,
		label,
		onchange
	}: { value?: number; max: number; label: string; onchange?: (n: number) => void } = $props();

	function set(n: number) {
		value = clampQty(n, max);
		onchange?.(value);
	}
</script>

<div class="qty" role="group" aria-label={label}>
	<button type="button" aria-label="One fewer" disabled={value <= 1} onclick={() => set(value - 1)}>−</button>
	<input
		type="number"
		inputmode="numeric"
		min="1"
		{max}
		step="1"
		aria-label="Quantity"
		{value}
		onchange={(e) => {
			set(Number(e.currentTarget.value));
			// Show the corrected number even when it didn't change (e.g. "-3" -> 1).
			e.currentTarget.value = String(value);
		}}
	/>
	<button type="button" aria-label="One more" disabled={value >= max} onclick={() => set(value + 1)}>+</button>
</div>

<style>
	.qty {
		display: inline-flex;
		align-items: stretch;
		border: 1px solid rgb(220 160 78 / 0.4);
		border-radius: 12px;
		overflow: hidden;
		background: rgb(10 10 10 / 0.6);
	}
	button {
		font: inherit;
		font-size: var(--step-1);
		font-weight: 700;
		width: 44px;
		min-height: 44px;
		color: var(--chalk);
		background: transparent;
		border: 0;
		cursor: pointer;
	}
	button:disabled {
		opacity: 0.35;
		cursor: default;
	}
	button:focus-visible,
	input:focus-visible {
		outline: 2px solid var(--gold);
		outline-offset: -2px;
	}
	input {
		width: 3.25rem;
		font: inherit;
		font-weight: 700;
		text-align: center;
		color: var(--chalk);
		background: transparent;
		border: 0;
		border-inline: 1px solid rgb(220 160 78 / 0.25);
		appearance: textfield;
		-moz-appearance: textfield;
	}
	input::-webkit-outer-spin-button,
	input::-webkit-inner-spin-button {
		appearance: none;
		margin: 0;
	}
</style>

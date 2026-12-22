<script lang="ts">
	import { pay } from '#lib/cart.svelte.ts';
	import { ApiError, dollars, loadMe, newKey } from '#lib/http.ts';
	import { onMount } from 'svelte';

	const presets = [1000, 2500, 5000, 10000];
	let choice = $state<number | 'other'>(2500);
	let other = $state('');
	let busy = $state(false);
	let error = $state('');
	let signedIn = $state<boolean | null>(null);
	let key = newKey();

	onMount(async () => {
		signedIn = !!(await loadMe().catch(() => null));
	});

	/** "25" or "25.50" -> cents. Anything else (minus signs, letters, three
	 * decimals) is refused rather than guessed at. */
	function toCents(text: string): number | null {
		const t = text.trim().replace(/^\$/, '').replace(/,/g, '');
		if (!/^\d{1,7}(\.\d{1,2})?$/.test(t)) return null;
		const [whole, part = ''] = t.split('.');
		return Number(whole) * 100 + Number(part.padEnd(2, '0'));
	}

	const amount = $derived(choice === 'other' ? toCents(other) : choice);
	const tooSmall = $derived(amount !== null && amount < 100);

	async function give(e: SubmitEvent) {
		e.preventDefault();
		error = '';
		if (amount === null) {
			error = 'Please enter an amount in dollars, like 20 or 20.50.';
			return;
		}
		if (tooSmall) {
			error = 'Donations start at $1.';
			return;
		}
		busy = true;
		try {
			await pay([{ kind: 'donation', amount_cents: amount }], key);
		} catch (err) {
			const e = err as ApiError;
			error = e.fields?.[0]?.message ?? e.message;
			if (e.status === 422) key = newKey();
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>Donate | LBA</title>
	<meta name="description" content="Support the Liberty Basketball Association." />
</svelte:head>

<section class="form-page">
	<form class="form-panel glass" onsubmit={give} novalidate>
		<h1>Support the league</h1>
		<p>Gifts pay for gym time, referees and gear. Pay securely by card through Stripe.</p>
		<fieldset class="amounts">
			<legend>Amount</legend>
			{#each presets as p (p)}
				<label class={["amount", { on: choice === p }]}>
					<input type="radio" name="amount" value={p} bind:group={choice} />
					{dollars(p).replace('.00', '')}
				</label>
			{/each}
			<label class={["amount", { on: choice === 'other' }]}>
				<input type="radio" name="amount" value="other" bind:group={choice} />
				Other
			</label>
		</fieldset>
		{#if choice === 'other'}
			<div class="field">
				<label for="other">Amount in dollars</label>
				<input id="other" inputmode="decimal" autocomplete="off" placeholder="20.00" bind:value={other} aria-invalid={!!error} aria-describedby={error ? 'amount-error' : undefined} />
			</div>
		{/if}
		{#if error}<p id="amount-error" class="field-error" role="alert">{error}</p>{/if}
		{#if signedIn === false}
			<p class="notice">You’ll need to <a href="/login">log in</a> or <a href="/account/create">create an account</a> to give online. Your receipt goes to that email.</p>
		{/if}
		<div class="form-actions">
			<button class="btn btn-action" disabled={busy || signedIn === false}>
				{busy ? 'Opening secure checkout…' : amount && !tooSmall ? `Donate ${dollars(amount)}` : 'Donate'}
			</button>
		</div>
	</form>
</section>

<style>
	.amounts {
		border: 0;
		padding: 0;
		margin: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(6.5rem, 1fr));
		gap: var(--space-2);
	}
	legend {
		font-weight: 700;
		color: var(--chalk);
		margin-bottom: var(--space-2);
	}
	.amount {
		display: flex;
		align-items: center;
		justify-content: center;
		min-height: 52px;
		border-radius: 12px;
		border: 1px solid rgb(220 160 78 / 0.4);
		background: rgb(10 10 10 / 0.55);
		font-weight: 800;
		font-size: var(--step-1);
		cursor: pointer;
	}
	.amount.on {
		background: var(--gold-surface);
		color: var(--ink);
		border-color: transparent;
	}
	.amount input {
		position: absolute;
		opacity: 0;
		pointer-events: none;
	}
	.amount:has(input:focus-visible) {
		outline: 2px solid var(--gold);
		outline-offset: 2px;
	}
	.notice a {
		color: var(--gold);
	}
</style>

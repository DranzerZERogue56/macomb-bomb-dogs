<script lang="ts">
	import { api, ApiError, newKey, takeHashToken } from '#lib/http.ts';
	import { onMount } from 'svelte';

	let phase = $state<'working' | 'confirmed' | 'guardian' | 'failed'>('working');
	let message = $state('');

	onMount(async () => {
		const token = takeHashToken();
		try {
			const r = await api<{ status: string }>('POST', '/api/v1/registrations/confirm', { token }, { idempotencyKey: newKey() });
			phase = r.status === 'awaiting_guardian' ? 'guardian' : 'confirmed';
		} catch (err) {
			message = (err as ApiError).message;
			phase = 'failed';
		}
	});
</script>

<svelte:head>
	<title>Confirm your sign-up | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page">
	<div class="form-panel glass" role="status" aria-live="polite">
		{#if phase === 'working'}
			<h1>Confirming…</h1>
		{:else if phase === 'confirmed'}
			<h1>You’re signed up</h1>
			<p>Your spot is saved. Your team admin will be in touch before the season starts.</p>
			<div class="form-actions"><a class="btn btn-quiet" href="/">Back to home</a></div>
		{:else if phase === 'guardian'}
			<h1>Email confirmed</h1>
			<p>We’ve emailed your parent or guardian. Your sign-up is finished once they consent and sign; their link works for 7 days.</p>
		{:else}
			<h1>That link didn’t work</h1>
			<p>{message} If your link expired, please register again.</p>
			<div class="form-actions"><a class="btn btn-action" href="/signup">Register</a></div>
		{/if}
	</div>
</section>

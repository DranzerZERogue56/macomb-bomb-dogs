<script lang="ts">
	import { api, ApiError, takeHashToken } from '#lib/http.ts';
	import { onMount } from 'svelte';

	let phase = $state<'working' | 'done' | 'failed'>('working');
	let message = $state('');

	onMount(async () => {
		const token = takeHashToken();
		try {
			const r = await api<{ message: string }>('POST', '/api/v1/accounts/verify', { token });
			message = r.message;
			phase = 'done';
		} catch (err) {
			message = (err as ApiError).message;
			phase = 'failed';
		}
	});
</script>

<svelte:head>
	<title>Confirm your email | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page">
	<div class="form-panel glass" role="status" aria-live="polite">
		{#if phase === 'working'}
			<h1>Confirming…</h1>
		{:else if phase === 'done'}
			<h1>Email confirmed</h1>
			<p>{message}</p>
			<div class="form-actions"><a class="btn btn-action" href="/login">Log in</a></div>
		{:else}
			<h1>That link didn’t work</h1>
			<p>{message} Logging in sends a fresh link if your email isn’t confirmed yet.</p>
			<div class="form-actions"><a class="btn btn-quiet" href="/login">Go to log in</a></div>
		{/if}
	</div>
</section>

<script lang="ts">
	// The "stop these emails" link. Sent from the page, not by opening the
	// link, so email scanners can't turn emails off by accident.
	import { api, ApiError, takeHashToken } from '#lib/http.ts';
	import { onMount } from 'svelte';

	let phase = $state<'ask' | 'working' | 'done' | 'failed'>('ask');
	let token = '';
	let kind = $state('');
	let message = $state('');

	onMount(() => {
		token = takeHashToken();
		if (!token) {
			phase = 'failed';
			message = 'This link is missing its code. You can change your emails on your profile.';
		}
	});

	async function stop() {
		phase = 'working';
		try {
			kind = (await api<{ stopped: string }>('POST', '/api/v1/unsubscribe', { token })).stopped;
			phase = 'done';
		} catch (e) {
			message = (e as ApiError).message;
			phase = 'failed';
		}
	}
</script>

<svelte:head>
	<title>Stop emails | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page">
	<div class="form-panel glass" aria-live="polite">
		{#if phase === 'ask'}
			<h1>Stop these emails?</h1>
			<p>You’ll still get emails when a game moves or is cancelled, and about your orders.</p>
			<div class="form-actions"><button class="btn btn-action" onclick={stop}>Stop these emails</button></div>
		{:else if phase === 'working'}
			<h1>One moment…</h1>
		{:else if phase === 'done'}
			<h1>Done</h1>
			<p>You won’t get {kind === 'reminders' ? 'game reminders' : 'league and team news'} any more. You can turn them back on from your profile.</p>
			<div class="form-actions"><a class="btn btn-quiet" href="/profile">Go to your profile</a></div>
		{:else}
			<h1>That link didn’t work</h1>
			<p>{message}</p>
			<div class="form-actions"><a class="btn btn-quiet" href="/profile">Go to your profile</a></div>
		{/if}
	</div>
</section>

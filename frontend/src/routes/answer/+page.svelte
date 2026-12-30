<script lang="ts">
	// One-tap In / Out from a reminder email. The answer is sent from here, by
	// the page, so email scanners that open links can't answer for anyone.
	import { api, ApiError, takeHashToken } from '#lib/http.ts';
	import { dayOf, gameHref, timeOf } from '#lib/games.ts';
	import { mapHref } from '#lib/calendar.ts';
	import { onMount } from 'svelte';

	type Reply = {
		first_name: string;
		status: 'in' | 'out' | null;
		note: string | null;
		game: { id: string; starts_at: string; venue: string; home_team: string; away_team: string | null };
	};

	let token = '';
	let reply = $state<Reply | null>(null);
	let failed = $state('');
	let busy = $state(false);
	let note = $state('');
	let saved = $state('');
	const g = $derived(reply?.game);

	async function send(status?: 'in' | 'out') {
		busy = true;
		saved = '';
		try {
			reply = await api<Reply>('POST', '/api/v1/answer', status ? { token, status, note } : { token });
			note = reply.note ?? '';
			if (status) {
				saved = 'Saved.';
				navigator.vibrate?.(15);
			}
		} catch (e) {
			failed = (e as ApiError).fields?.[0]?.message ?? (e as ApiError).message;
		}
		busy = false;
	}

	onMount(() => {
		const [t, choice] = takeHashToken().split('&');
		token = t ?? '';
		if (!token) {
			failed = 'This link is missing its code. Please use the link in your email.';
			return;
		}
		void send(choice === 'in' || choice === 'out' ? choice : undefined);
	});
</script>

<svelte:head>
	<title>Are you in? | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page">
	<div class="form-panel glass" aria-live="polite">
		{#if failed && !reply}
			<h1>That link didn’t work</h1>
			<p>{failed}</p>
			<div class="form-actions"><a class="btn btn-quiet" href="/profile">Answer from your profile</a></div>
		{:else if !reply || !g}
			<h1>Saving your answer…</h1>
		{:else}
			<h1>
				{#if reply.status === 'in'}You’re in, {reply.first_name}{:else if reply.status === 'out'}You’re out, {reply.first_name}{:else}Are you in, {reply.first_name}?{/if}
			</h1>
			<p>
				<strong>{g.home_team} vs {g.away_team ?? 'TBA'}</strong><br />
				{dayOf(g.starts_at)}, {timeOf(g.starts_at)}<br />
				{#if mapHref(g.venue)}<a href={mapHref(g.venue)} target="_blank" rel="noopener">{g.venue}</a>{:else}{g.venue}{/if}
			</p>
			<div class="choice">
				<button class={['btn', reply.status === 'in' ? 'btn-gold' : 'btn-quiet']} aria-pressed={reply.status === 'in'} disabled={busy} onclick={() => send('in')}>I’m in</button>
				<button class={['btn', reply.status === 'out' ? 'btn-gold' : 'btn-quiet']} aria-pressed={reply.status === 'out'} disabled={busy} onclick={() => send('out')}>I’m out</button>
			</div>
			{#if reply.status}
				<label class="field">Note for your coach (optional)
					<input bind:value={note} maxlength="80" placeholder="Running 10 minutes late" />
				</label>
				<div class="form-actions">
					<button class="btn btn-quiet small" disabled={busy} onclick={() => send(reply?.status ?? undefined)}>Save note</button>
					{#if saved}<span class="sub" role="status">{saved}</span>{/if}
				</div>
			{/if}
			{#if failed}<p class="notice bad" role="alert">{failed}</p>{/if}
			<p class="sub">You can change your answer until tip-off. <a href={gameHref(g.id)}>Game page</a></p>
		{/if}
	</div>
</section>

<style>
	.choice {
		display: flex;
		gap: var(--space-2);
	}
	.choice .btn {
		flex: 1;
		min-height: 52px;
	}
	.sub {
		color: var(--muted);
		font-size: var(--step--1);
	}
</style>

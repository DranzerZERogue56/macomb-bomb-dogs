<script lang="ts" module>
	export type MyGame = {
		id: string;
		starts_at: string;
		venue: string;
		status: 'scheduled' | 'live' | 'postponed';
		period_label: string | null;
		home_team: string;
		home_slug: string;
		away_team: string | null;
		away_slug: string | null;
		home_score: number | null;
		away_score: number | null;
		my_slug: string;
		mine: 'in' | 'out' | null;
		my_note: string | null;
		in_count: number;
		out_count: number;
		checked_in: boolean;
		can_check_in: boolean;
		can_answer: boolean;
	};
</script>

<script lang="ts">
	// "Your next game" for a logged-in player (design §13t): when and where,
	// In / Out with a note, add to calendar, and "I'm here" at the gym. During
	// a live game it shows the running score instead.
	import AddToCalendar from '#lib/AddToCalendar.svelte';
	import RollNumber from '#lib/RollNumber.svelte';
	import { mapHref, teamFeed } from '#lib/calendar.ts';
	import { gameHref, poll, shortDay, timeOf } from '#lib/games.ts';
	import { api, ApiError } from '#lib/http.ts';
	import { onMount, untrack } from 'svelte';

	let { game: start }: { game: MyGame } = $props();
	let game = $state<MyGame>(untrack(() => ({ ...start })));
	let note = $state(untrack(() => start.my_note ?? ''));
	let saving = $state(false);
	let error = $state('');

	async function refresh() {
		const r = await api<{ game: MyGame | null }>('GET', '/api/v1/me/next-game', undefined, { noCache: true });
		if (r.game) game = r.game;
	}
	// Refresh every 15 seconds while the page is showing, during a live game or
	// in the two hours before tip-off (so "I'm here" appears on time).
	const close = () => game.status === 'live' || Date.parse(game.starts_at) - Date.now() < 2 * 3600_000;
	onMount(() => poll(refresh, 15000, close));

	async function answer(status: 'in' | 'out') {
		error = '';
		saving = true;
		try {
			await api('PUT', `/api/v1/games/${game.id}/availability`, { status, note });
			navigator.vibrate?.(15);
			await refresh();
		} catch (e) {
			error = (e as ApiError).fields?.[0]?.message ?? (e as ApiError).message;
		}
		saving = false;
	}

	async function here() {
		error = '';
		saving = true;
		try {
			await api('POST', `/api/v1/games/${game.id}/checkin`, {});
			navigator.vibrate?.([15, 60, 15]);
			await refresh();
		} catch (e) {
			error = (e as ApiError).message;
		}
		saving = false;
	}

	let live = $derived(game.status === 'live');
	let map = $derived(mapHref(game.venue));
</script>

<section class="mine glass" aria-labelledby="my-next">
	<div class="head">
		<h2 id="my-next">{live ? 'Your game' : 'Your next game'}</h2>
		{#if live}<span class="live"><span class="dot" aria-hidden="true"></span>Live</span>{/if}
	</div>

	{#if live}
		<a class="board" href={gameHref(game.id)}>
			<span class="team">{game.home_team}</span>
			<span class="score tabular"><RollNumber value={game.home_score ?? 0} /></span>
			<span class="team">{game.away_team ?? 'TBA'}</span>
			<span class="score tabular"><RollNumber value={game.away_score ?? 0} /></span>
		</a>
		<p class="sub">{game.period_label ?? ''}. <a href={gameHref(game.id)}>Open the game</a></p>
	{:else}
		<p class="when">
			<strong>{shortDay(game.starts_at)}, {timeOf(game.starts_at)}</strong>
			<a href={gameHref(game.id)}>{game.home_team} vs {game.away_team ?? 'TBA'}</a>
		</p>
		<p class="sub">
			{#if map}<a href={map} target="_blank" rel="noopener">{game.venue}</a>{:else}{game.venue}{/if}.
			{game.status === 'postponed' ? 'Postponed: new time to come.' : `${game.in_count} in, ${game.out_count} out on your team.`}
		</p>
	{/if}

	{#if game.checked_in}
		<p class="arrived" role="status">You’re checked in.</p>
	{:else if game.can_check_in}
		<button class="btn btn-action" disabled={saving} onclick={here}>I’m here</button>
	{/if}

	{#if game.can_answer}
		<div class="answer">
			<button class={['btn', 'small', game.mine === 'in' ? 'btn-gold' : 'btn-quiet']} aria-pressed={game.mine === 'in'} disabled={saving} onclick={() => answer('in')}>I’m in</button>
			<button class={['btn', 'small', game.mine === 'out' ? 'btn-gold' : 'btn-quiet']} aria-pressed={game.mine === 'out'} disabled={saving} onclick={() => answer('out')}>I’m out</button>
			<label class="note field">
				<span class="visually-hidden">Note with your answer</span>
				<input bind:value={note} maxlength="80" placeholder="Add a note (optional)" />
			</label>
		</div>
	{/if}
	{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

	{#if !live}<AddToCalendar path={teamFeed(game.my_slug)} label="Add your team’s games to your calendar" />{/if}
</section>

<style>
	.mine {
		padding: var(--space-3);
		display: grid;
		gap: var(--space-2);
		align-content: start;
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	h2 {
		margin: 0;
		color: var(--gold);
	}
	.when {
		margin: 0;
		display: grid;
		gap: 2px;
		font-size: var(--step-1);
	}
	.sub {
		margin: 0;
	}
	.board {
		display: grid;
		grid-template-columns: 1fr auto;
		gap: var(--space-1) var(--space-2);
		font-size: var(--step-1);
		color: inherit;
		text-decoration: none;
	}
	.score {
		font-weight: 800;
		color: var(--gold);
		text-align: right;
	}
	.answer {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1);
	}
	.note {
		flex-basis: 100%;
	}
	.note input {
		width: 100%;
	}
	.arrived {
		margin: 0;
		font-weight: 700;
		color: var(--gold);
	}
	.live {
		background: var(--red);
		color: #fff;
		border-radius: 6px;
		padding: 1px 6px;
		font-size: var(--step--1);
		font-weight: 700;
	}
	.dot {
		display: inline-block;
		width: 8px;
		height: 8px;
		border-radius: 50%;
		background: #fff;
		margin-right: 6px;
		vertical-align: middle;
		animation: pulse 1.6s ease-in-out infinite;
	}
	@keyframes pulse {
		0%,
		100% {
			opacity: 1;
			transform: scale(1);
		}
		50% {
			opacity: 0.35;
			transform: scale(0.75);
		}
	}
</style>

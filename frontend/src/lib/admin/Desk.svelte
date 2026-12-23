<script lang="ts">
	// Game-day desk: one day's games at a glance, with quick start, end and
	// postpone. Starting and ending go through the scorebook's clock, so the
	// same rules apply as at the scorer's table.
	import { api } from '#lib/http.ts';
	import type { ApiError } from '#lib/http.ts';
	import { gameHref, poll, scoreHref } from '#lib/games.ts';
	import { addDays, explain, gameBody, loadCalendar, periodLabel, startOfDay, timeAt, ymdOf, type CalGame } from './shared.svelte.ts';
	import { onMount } from 'svelte';

	let day = $state(ymdOf(new Date()));
	let games = $state<CalGame[]>([]);
	let league = $state(false);
	let loading = $state(true);
	let busy = $state('');
	let message = $state('');
	let error = $state<ApiError | null>(null);
	let confirming = $state<string | null>(null);

	async function load() {
		const from = startOfDay(day);
		const r = await loadCalendar(from, addDays(from, 1));
		games = r.games;
		league = r.is_league_admin;
		loading = false;
	}

	onMount(() => {
		load().catch((e) => {
			error = explain(e);
			loading = false;
		});
		// Scores move during games; keep the desk fresh.
		return poll(load, 10000, () => games.some((g) => g.status === 'live' || g.status === 'scheduled'));
	});

	async function act(g: CalGame, what: 'start' | 'end' | 'postpone') {
		busy = g.id;
		error = null;
		message = '';
		try {
			if (what === 'postpone') {
				await api('PUT', `/api/v1/admin/games/${g.id}`, gameBody(g, { status: 'postponed' }));
				message = `${g.home_team} vs ${g.away_team ?? 'TBA'} is postponed. Players, parents of players under 18 and ticket buyers are being emailed.`;
				confirming = null;
			} else {
				await api('POST', `/api/v1/games/${g.id}/clock`, { action: what });
				message = what === 'start' ? 'Game started.' : 'Game ended. The score is final.';
			}
			await load();
		} catch (e) {
			error = explain(e);
		}
		busy = '';
	}

	function shift(n: number) {
		day = ymdOf(addDays(startOfDay(day), n));
		loading = true;
		load().catch((e) => (error = explain(e)));
	}

	const longDay = (ymd: string) => startOfDay(ymd).toLocaleDateString('en-US', { weekday: 'long', month: 'long', day: 'numeric' });
	const label = (g: CalGame) =>
		g.status === 'live' ? `Live, ${periodLabel(g.period)}` : g.status === 'final' ? 'Final' : g.status === 'postponed' ? 'Postponed' : g.status === 'cancelled' ? 'Cancelled' : `Starts ${timeAt(g.starts_at)}`;
</script>

<h2>Game day</h2>
<div class="day-pick">
	<button class="btn btn-quiet small" onclick={() => shift(-1)} aria-label="Day before">Day before</button>
	<label class="field"><span class="visually-hidden">Day</span><input type="date" bind:value={day} onchange={() => shift(0)} /></label>
	<button class="btn btn-quiet small" onclick={() => shift(1)} aria-label="Day after">Day after</button>
</div>
<p class="sub">{longDay(day)}. Scores update every 10 seconds while games are on.</p>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
{#if error}<p class="notice bad" role="alert">{error.fields[0]?.message ?? error.message}</p>{/if}

{#if loading}
	<div class="skeleton" style="height: 8rem"></div>
{:else if !games.length}
	<p>No games this day.</p>
{:else}
	<ul class="desk">
		{#each games as g (g.id)}
			<li class={['card', g.status]}>
				<div class="top">
					<span class={['state', g.status]}>{label(g)}</span>
					<span class="sub">{timeAt(g.starts_at)}, {g.venue}</span>
				</div>
				<div class="score">
					<span class="team">{g.home_team}</span><span class="pts">{g.home_score ?? '–'}</span>
					<span class="team">{g.away_team ?? 'To be announced'}</span><span class="pts">{g.away_score ?? '–'}</span>
				</div>
				<p class="sub">
					{g.scorekeepers.length ? `Scorekeeper: ${g.scorekeepers.join(', ')}` : 'No scorekeeper yet. Team admins can keep score.'}
				</p>
				<div class="form-actions">
					{#if g.status === 'scheduled' || g.status === 'postponed'}
						<button class="btn btn-action small" disabled={busy === g.id || !g.away_team_id} onclick={() => act(g, 'start')}>Start game</button>
					{/if}
					{#if g.status === 'live'}
						<button class="btn btn-action small" disabled={busy === g.id} onclick={() => act(g, 'end')}>End game</button>
					{/if}
					{#if g.status === 'scheduled' || g.status === 'live' || g.status === 'final'}
						<a class="btn btn-gold small" href={scoreHref(g.id)}>Scorebook</a>
					{/if}
					<a class="btn btn-quiet small" href={gameHref(g.id)}>Game page</a>
					{#if league && g.status === 'scheduled'}
						{#if confirming === g.id}
							<button class="btn btn-action small" disabled={busy === g.id} onclick={() => act(g, 'postpone')}>Yes, postpone and email everyone</button>
							<button class="btn btn-quiet small" onclick={() => (confirming = null)}>Keep it</button>
						{:else}
							<button class="btn btn-quiet small" onclick={() => (confirming = g.id)}>Postpone</button>
						{/if}
					{/if}
				</div>
			</li>
		{/each}
	</ul>
{/if}

<style>
	.day-pick {
		display: grid;
		grid-template-columns: auto minmax(10rem, 14rem) auto;
		justify-content: start;
		gap: var(--space-2);
		align-items: center;
	}
	/* Phones: the date on its own row, the two buttons side by side under it. */
	@media (max-width: 30rem) {
		.day-pick {
			grid-template-columns: 1fr 1fr;
		}
		.day-pick .field {
			grid-column: 1 / -1;
			order: -1;
		}
	}
	.desk {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-3);
		/* Roomy cards: one across on phones, two on most computers, three on very wide screens. */
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 26rem), 1fr));
	}
	.card {
		display: grid;
		gap: var(--space-2);
		padding: var(--space-4);
		border: 1px solid var(--line);
		border-radius: 12px;
		background: rgb(10 10 10 / 0.45);
	}
	.card.live {
		border-color: var(--red);
	}
	.card.cancelled,
	.card.postponed {
		opacity: 0.75;
	}
	.top {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: var(--space-2);
	}
	.state {
		font-weight: 800;
	}
	.state.live {
		color: #fff;
		background: var(--red);
		border-radius: 999px;
		padding: 0 var(--space-2);
	}
	.score {
		display: grid;
		grid-template-columns: 1fr auto;
		gap: var(--space-1) var(--space-3);
		font-size: var(--step-1);
	}
	.pts {
		font-weight: 800;
		font-variant-numeric: tabular-nums;
		text-align: right;
	}
</style>

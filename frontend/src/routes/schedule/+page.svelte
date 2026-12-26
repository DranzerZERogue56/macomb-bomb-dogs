<script lang="ts">
	// Schedule and scores: every game, or one team's, grouped by day.
	import { api } from '#lib/http.ts';
	import { dayOf, gameHref, isSlug, param, poll, statusWord, teamHref, timeOf, type ScheduleGame } from '#lib/games.ts';
	import { logoFor } from '#lib/teams.ts';
	import { onMount } from 'svelte';
	import AddToCalendar from '#lib/AddToCalendar.svelte';
	import { leagueFeed, teamFeed } from '#lib/calendar.ts';

	type Team = { slug: string; name: string };
	let teams = $state<Team[]>([]);
	let games = $state<ScheduleGame[] | null>(null);
	let failed = $state(false);
	let team = $state('');

	let days = $derived.by(() => {
		const out: { day: string; games: ScheduleGame[] }[] = [];
		for (const g of games ?? []) {
			const d = dayOf(g.starts_at);
			const last = out.at(-1);
			if (last?.day === d) last.games.push(g);
			else out.push({ day: d, games: [g] });
		}
		return out;
	});
	let anyLive = $derived((games ?? []).some((g) => g.status === 'live'));

	async function load() {
		const q = team ? `?team=${encodeURIComponent(team)}&limit=100` : '?limit=100';
		const r = await api<{ games: ScheduleGame[] }>('GET', `/api/v1/games${q}`, undefined, { noCache: anyLive });
		games = r.games;
		failed = false;
	}

	async function choose(slug: string) {
		team = slug;
		history.replaceState(null, '', slug ? `/schedule?team=${slug}` : '/schedule');
		games = null;
		await load().catch(() => (failed = true));
	}

	onMount(() => {
		const t = param('team');
		if (isSlug(t)) team = t;
		api<{ teams: Team[] }>('GET', '/api/v1/teams')
			.then((r) => (teams = r.teams))
			.catch(() => undefined);
		load().catch(() => (failed = true));
		return poll(load, 15_000, () => anyLive);
	});

	const opponent = (g: ScheduleGame) => g.away_team ?? 'Opponent to be announced';
</script>

<svelte:head>
	<title>Schedule and scores | LBA</title>
	<meta name="description" content="Every Liberty Basketball Association game, with live scores." />
</svelte:head>

<section class="page">
	<h1>Schedule and scores</h1>

	<nav class="filter" aria-label="Show games for">
		<button class={['chip', !team && 'on']} aria-pressed={!team} onclick={() => choose('')}>All teams</button>
		{#each teams as t (t.slug)}
			<button class={['chip', team === t.slug && 'on']} aria-pressed={team === t.slug} onclick={() => choose(t.slug)}>
				{#if logoFor(t.slug)}<img src={logoFor(t.slug)} alt="" width="20" height="20" />{/if}{t.name}
			</button>
		{/each}
	</nav>
	{#key team}
		<AddToCalendar path={team ? teamFeed(team) : leagueFeed} label={team ? 'Add this team’s games to your calendar' : 'Add every game to your calendar'} />
	{/key}

	{#if failed}
		<p class="notice bad" role="alert">We couldn’t load the schedule. Please try again in a moment.</p>
	{:else if !games}
		<div class="skeleton" style="height: 12rem" aria-busy="true"></div>
	{:else if games.length === 0}
		<p class="notice">No games are on the schedule yet. Check back once the season is set.</p>
	{:else}
		{#each days as d (d.day)}
			<h2 class="day">{d.day}</h2>
			<ul class="games">
				{#each d.games as g (g.id)}
					<li>
						<a class={['game', 'glass', g.status === 'live' && 'is-live']} href={gameHref(g.id)}>
							<span class="when">
								{#if g.status === 'live'}<span class="live">Live</span>{:else if statusWord[g.status]}<span class="state">{statusWord[g.status]}</span>{:else}<time datetime={g.starts_at}>{timeOf(g.starts_at)}</time>{/if}
							</span>
							<span class="teams">
								<span class="team">
									{#if logoFor(g.home_slug)}<img src={logoFor(g.home_slug)} alt="" width="28" height="28" />{/if}
									<span class="name">{g.home_team}</span>
									{#if g.home_score !== null}<span class="score tabular">{g.home_score}</span>{/if}
								</span>
								<span class="team">
									{#if g.away_slug && logoFor(g.away_slug)}<img src={logoFor(g.away_slug)} alt="" width="28" height="28" />{/if}
									<span class="name">{opponent(g)}</span>
									{#if g.away_score !== null}<span class="score tabular">{g.away_score}</span>{/if}
								</span>
							</span>
							<span class="venue">{g.venue}</span>
						</a>
					</li>
				{/each}
			</ul>
		{/each}
	{/if}
	{#if team}<p><a href={teamHref(team)}>Team page and roster</a></p>{/if}
</section>

<style>
	.page {
		margin-top: var(--space-6);
		display: grid;
		gap: var(--space-4);
	}
	h1 {
		font-size: var(--step-3);
		color: var(--gold);
	}
	.filter {
		display: flex;
		gap: var(--space-2);
		overflow-x: auto;
		padding-bottom: var(--space-2);
		scrollbar-width: thin;
	}
	.chip {
		flex: none;
		display: inline-flex;
		align-items: center;
		gap: var(--space-2);
		min-height: 44px;
		padding: 0 var(--space-4);
		border-radius: 999px;
		border: 1px solid var(--line);
		background: var(--panel-solid);
		color: var(--chalk);
		font: inherit;
		font-size: var(--step--1);
		cursor: pointer;
	}
	.chip.on {
		background: var(--gold-surface);
		color: var(--ink);
		border-color: transparent;
		font-weight: 700;
	}
	.day {
		font-size: var(--step-1);
		color: var(--gold);
		margin-top: var(--space-4);
	}
	.games {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-3);
	}
	.game {
		display: grid;
		grid-template-columns: 5.5rem 1fr;
		gap: var(--space-2) var(--space-4);
		align-items: center;
		padding: var(--card-pad);
		border-radius: var(--radius-panel);
		color: var(--chalk);
		text-decoration: none;
	}
	.game:hover,
	.game:focus-visible {
		outline: 2px solid var(--gold);
		outline-offset: 2px;
	}
	.game.is-live {
		box-shadow: inset 0 0 0 1px var(--red);
	}
	.when {
		font-weight: 700;
		color: var(--gold);
	}
	.live {
		background: var(--red);
		color: #fff;
		border-radius: 6px;
		padding: 2px 8px;
		font-size: var(--step--1);
		letter-spacing: 0.02em;
	}
	.state {
		color: var(--muted);
	}
	.teams {
		display: grid;
		gap: var(--space-1);
	}
	.team {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.team img {
		border-radius: 50%;
	}
	.name {
		flex: 1;
		font-weight: 600;
	}
	.score {
		font-weight: 800;
		font-size: var(--step-1);
		min-width: 2.5ch;
		text-align: right;
	}
	.venue {
		grid-column: 2;
		color: var(--muted);
		font-size: var(--step--1);
	}
</style>

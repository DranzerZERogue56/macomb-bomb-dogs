<script lang="ts">
	// Teams: the standings table (best first), then a card for each team with
	// its record and next game. Each team opens its own page.
	import { api } from '#lib/http.ts';
	import { shortDay, teamHref, timeOf, type ScheduleGame } from '#lib/games.ts';
	import { behindText, diffText, ordinal, pctText, recordText, type Standing, type Standings } from '#lib/standings.ts';
	import { fallbackTeams, logoFor } from '#lib/teams.ts';
	import { onMount } from 'svelte';

	let data = $state<Standings | null>(null);
	let failed = $state(false);
	let played = $derived((data?.standings ?? []).some((s) => s.wins + s.losses + s.ties > 0));

	onMount(async () => {
		try {
			data = await api<Standings>('GET', '/api/v1/standings');
		} catch {
			failed = true;
		}
	});

	const opponent = (g: ScheduleGame, slug: string) => (g.home_slug === slug ? `vs ${g.away_team ?? 'TBA'}` : `at ${g.home_team}`);
</script>

<svelte:head>
	<title>Teams and standings | LBA</title>
	<meta name="description" content="Standings, records and next games for every Liberty Basketball Association team." />
</svelte:head>

<section class="page">
	<header>
		<h1>Teams</h1>
		<p class="sub">{data?.program ? `${data.program.name} standings` : 'Standings'}</p>
	</header>

	{#if failed}
		<p class="notice bad" role="alert">We couldn’t load the standings. Here are the teams; try again in a moment for records.</p>
		<ul class="cards">
			{#each fallbackTeams as t (t.href)}
				<li class="card glass" style:--team={t.colour ?? 'var(--gold)'}>
					{#if t.logo}<img src={t.logo} alt="" width="64" height="64" />{/if}
					<a class="name" href={t.href}>{t.name}</a>
				</li>
			{/each}
		</ul>
	{:else if !data}
		<div class="skeleton" style="height: 18rem" aria-busy="true"></div>
		<span class="visually-hidden">Loading standings</span>
	{:else}
		<div class="table-wrap glass">
			<table>
				<caption class="visually-hidden">Standings, best record first</caption>
				<thead>
					<tr>
						<th scope="col" class="num"><abbr title="Place">#</abbr></th>
						<th scope="col" class="team-col">Team</th>
						<th scope="col" class="num"><abbr title="Wins">W</abbr></th>
						<th scope="col" class="num"><abbr title="Losses">L</abbr></th>
						<th scope="col" class="num"><abbr title="Winning percentage">Pct</abbr></th>
						<th scope="col" class="num"><abbr title="Games behind the leader">GB</abbr></th>
						<th scope="col" class="num wide"><abbr title="Points scored">PF</abbr></th>
						<th scope="col" class="num wide"><abbr title="Points let in">PA</abbr></th>
						<th scope="col" class="num"><abbr title="Points difference">Diff</abbr></th>
					</tr>
				</thead>
				<tbody>
					{#each data.standings as s (s.slug)}
						<tr style:--team={s.accent_hex ?? 'var(--gold)'}>
							<td class="num tabular">{s.rank}</td>
							<th scope="row" class="team-col">
								<a href={teamHref(s.slug)}>
									{#if logoFor(s.slug)}<img src={logoFor(s.slug)} alt="" width="28" height="28" />{/if}
									<span>{s.name}</span>
								</a>
							</th>
							<td class="num tabular">{s.wins}</td>
							<td class="num tabular">{s.losses}</td>
							<td class="num tabular">{pctText(s.pct)}</td>
							<td class="num tabular">{behindText(s.behind_halves)}</td>
							<td class="num tabular wide">{s.points_for}</td>
							<td class="num tabular wide">{s.points_against}</td>
							<td class="num tabular">{diffText(s.diff)}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
		{#if !played}<p class="sub">No games have finished yet, so every team is even. The table fills in after the first final score.</p>{/if}

		<h2>Every team</h2>
		<ul class="cards">
			{#each data.standings as s (s.slug)}
				<li class="card glass" style:--team={s.accent_hex ?? 'var(--gold)'}>
					{@render card(s)}
				</li>
			{/each}
		</ul>
	{/if}
</section>

{#snippet card(s: Standing)}
	{#if logoFor(s.slug)}<img src={logoFor(s.slug)} alt="" width="64" height="64" loading="lazy" decoding="async" />{/if}
	<div class="body">
		<a class="name" href={teamHref(s.slug)}>{s.name}</a>
		<p class="record"><strong class="tabular">{recordText(s)}</strong> <span>{ordinal(s.rank)} place</span></p>
		{#if s.next_game}
			<p class="sub">
				{#if s.next_game.status === 'live'}<span class="live">Live</span> {opponent(s.next_game, s.slug)}
				{:else}Next: {shortDay(s.next_game.starts_at)}, {timeOf(s.next_game.starts_at)} {opponent(s.next_game, s.slug)}{/if}
			</p>
		{:else}
			<p class="sub">No games coming up</p>
		{/if}
	</div>
{/snippet}

<style>
	.page {
		margin-top: var(--space-6);
		display: grid;
		gap: var(--space-4);
	}
	header {
		display: grid;
		gap: var(--space-1);
	}
	h1 {
		font-size: var(--step-3);
		color: var(--gold);
	}
	h2 {
		font-size: var(--step-2);
		color: var(--gold);
		margin-top: var(--space-2);
	}
	.sub {
		color: var(--muted);
		font-size: var(--step--1);
	}
	.table-wrap {
		border-radius: var(--radius-panel);
		padding: var(--space-2) var(--space-3);
		overflow-x: auto;
	}
	table {
		width: 100%;
		border-collapse: collapse;
	}
	th,
	td {
		padding: var(--space-2) var(--space-2);
		border-bottom: 1px solid var(--line);
		text-align: left;
		white-space: nowrap;
	}
	tbody tr:last-child > * {
		border-bottom: 0;
	}
	thead th {
		color: var(--muted);
		font-size: var(--step--1);
		font-weight: 600;
	}
	abbr {
		text-decoration: none;
	}
	.num {
		text-align: right;
	}
	.team-col {
		width: 100%;
		white-space: normal;
	}
	tbody th a {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-height: 44px;
		color: var(--chalk);
		font-weight: 700;
		text-decoration: none;
	}
	tbody th a:hover span,
	tbody th a:focus-visible span {
		text-decoration: underline;
		text-underline-offset: 0.2em;
	}
	tbody img {
		border-radius: 50%;
		box-shadow: 0 0 0 2px var(--team);
		flex: none;
	}
	tbody tr:first-child td:first-child {
		color: var(--gold);
		font-weight: 800;
	}
	.cards {
		list-style: none;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 19rem), 1fr));
		gap: var(--space-3);
	}
	.card {
		position: relative;
		display: flex;
		gap: var(--space-3);
		align-items: center;
		padding: var(--card-pad);
		border-radius: var(--radius-panel);
		border-left: 4px solid var(--team);
	}
	.card:has(.name:hover),
	.card:has(.name:focus-visible) {
		outline: 2px solid var(--gold);
	}
	.card img {
		border-radius: 50%;
		flex: none;
	}
	.body {
		display: grid;
		gap: var(--space-1);
		min-width: 0;
	}
	.name {
		color: var(--chalk);
		font-weight: 800;
		font-size: var(--step-1);
		text-decoration: none;
	}
	/* The whole card opens the team page. */
	.name::after {
		content: '';
		position: absolute;
		inset: 0;
		border-radius: inherit;
	}
	.record {
		display: flex;
		gap: var(--space-2);
		align-items: baseline;
	}
	.record strong {
		color: var(--gold);
		font-size: var(--step-1);
	}
	.live {
		background: var(--red);
		color: #fff;
		border-radius: 6px;
		padding: 1px 6px;
		font-weight: 700;
	}
	@media (max-width: 560px) {
		.wide {
			display: none;
		}
		th,
		td {
			padding-inline: 6px;
		}
	}
</style>

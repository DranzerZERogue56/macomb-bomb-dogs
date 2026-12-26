<script lang="ts">
	// Teams: the standings table (best first), then a card for each team with
	// its record and next game. Each team opens its own page.
	import { api } from '#lib/http.ts';
	import { playerHref, shortDay, teamHref, tenthsText, timeOf, type ScheduleGame } from '#lib/games.ts';
	import { behindText, diffText, ordinal, pctText, recordText, type Standing, type Standings } from '#lib/standings.ts';
	import { fallbackTeams, logoFor } from '#lib/teams.ts';
	import { onMount } from 'svelte';

	type Leader = { roster_id: string | null; name: string; team_slug: string; total: number; played: number; per_game_tenths: number };
	type Leaders = { points: Leader[]; threes: Leader[]; free_throws: Leader[] };
	let data = $state<Standings | null>(null);
	let leaders = $state<Leaders | null>(null);
	const boards = $derived(
		leaders
			? [
					{ title: 'Points per game', list: leaders.points },
					{ title: '3-pointers per game', list: leaders.threes },
					{ title: 'Free throws per game', list: leaders.free_throws }
				].filter((b) => b.list.length)
			: []
	);
	const resultWord = { W: 'win', L: 'loss', T: 'tie' } as const;
	let failed = $state(false);
	let played = $derived((data?.standings ?? []).some((s) => s.wins + s.losses + s.ties > 0));

	onMount(async () => {
		api<Leaders>('GET', '/api/v1/leaders')
			.then((l) => (leaders = l))
			.catch(() => undefined);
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
						<th scope="col" class="form"><abbr title="Last five games, newest first">Last 5</abbr></th>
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
							<td class="form">
								<span class="dots" aria-label={s.last5.length ? `Last ${s.last5.length}, newest first: ${s.last5.map((r) => resultWord[r]).join(', ')}` : 'No games yet'}>
									{#each s.last5 as r, i (i)}<span class="d {r}" aria-hidden="true">{r}</span>{/each}
								</span>
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
		{#if boards.length}
			<h2>League leaders</h2>
			<p class="sub">Per game, for players in at least half of their team’s games.</p>
			<div class="boards">
				{#each boards as b (b.title)}
					<section class="board glass" aria-label={b.title}>
						<h3>{b.title}</h3>
						<ol>
							{#each b.list as l, i (l.name + l.team_slug)}
								<li>
									<span class="rank tabular">{i + 1}</span>
									{#if logoFor(l.team_slug)}<img src={logoFor(l.team_slug)} alt="" width="22" height="22" />{/if}
									<span class="who">{#if l.roster_id}<a href={playerHref(l.roster_id)}>{l.name}</a>{:else}{l.name}{/if}</span>
									<span class="val tabular">{tenthsText(l.per_game_tenths)}</span>
								</li>
							{/each}
						</ol>
					</section>
				{/each}
			</div>
		{/if}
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
	.form {
		text-align: left;
		padding-right: var(--space-3);
	}
	.dots {
		display: inline-flex;
		gap: 3px;
	}
	.d {
		width: 18px;
		height: 18px;
		border-radius: 50%;
		display: inline-grid;
		place-items: center;
		font-size: 10px;
		font-weight: 800;
		color: #0a0a0a;
	}
	.d.W {
		background: var(--gold);
	}
	.d.L {
		background: transparent;
		color: var(--muted);
		box-shadow: inset 0 0 0 1.5px var(--muted);
	}
	.d.T {
		background: var(--muted);
	}
	.boards {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 16rem), 1fr));
		gap: var(--space-3);
	}
	.board {
		border-radius: var(--radius-panel);
		padding: var(--space-3) var(--space-4);
	}
	.board h3 {
		margin: 0 0 var(--space-2);
		font-size: var(--step-0);
		color: var(--gold);
	}
	.board ol {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: var(--space-1);
	}
	.board li {
		display: grid;
		grid-template-columns: 1.5ch 22px 1fr auto;
		align-items: center;
		gap: var(--space-2);
		min-height: 32px;
	}
	.board li:first-child .val {
		color: var(--gold);
		font-size: var(--step-1);
	}
	.board img {
		border-radius: 50%;
	}
	.rank {
		color: var(--muted);
	}
	.who a {
		color: var(--chalk);
		text-decoration-color: var(--gold);
		text-underline-offset: 3px;
	}
	.val {
		font-weight: 800;
	}
</style>

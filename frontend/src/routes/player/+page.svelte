<script lang="ts">
	// A player's card: adults only, short name. Number, team, size, this
	// season's averages, every game, career by season and a highlight clip.
	import { api, ApiError } from '#lib/http.ts';
	import { gameHref, isId, param, positionName, shortDay, teamHref, tenthsText } from '#lib/games.ts';
	import { logoFor } from '#lib/teams.ts';
	import YouTube from '#lib/YouTube.svelte';
	import { onMount } from 'svelte';

	type Card = {
		player: {
			roster_id: string;
			name: string;
			number: number | null;
			position: string | null;
			height: string | null;
			weight_lb: number | null;
			season: string;
			team: { slug: string; name: string; accent_hex: string | null };
		};
		averages: { games: number; points_tenths: number; threes_tenths: number; free_throws_tenths: number };
		game_log: { game_id: string; starts_at: string; home: boolean; opponent: string | null; result: string; team_score: number | null; opponent_score: number | null; points: number; fg3: number; ftm: number }[];
		career: { season: string; team: string; games: number; points: number; points_tenths: number; fg3: number; ftm: number }[];
		highlight: { youtube_id: string; title: string } | null;
	};

	let card = $state<Card | null>(null);
	let missing = $state(false);
	let failed = $state(false);
	let shared = $state('');

	onMount(async () => {
		const id = param('id');
		if (!isId(id)) {
			missing = true;
			return;
		}
		try {
			card = await api<Card>('GET', `/api/v1/players/${id}`);
		} catch (e) {
			if (e instanceof ApiError && e.status === 404) missing = true;
			else failed = true;
		}
	});

	const p = $derived(card?.player);
	const title = $derived(card ? `${card.player.name}, ${card.player.team.name}` : 'Player');

	async function share() {
		try {
			if (navigator.share) await navigator.share({ title, url: location.href });
			else {
				await navigator.clipboard.writeText(location.href);
				shared = 'Link copied.';
			}
		} catch {
			/* closed the share sheet */
		}
	}
</script>

<svelte:head>
	<title>{title} | LBA</title>
	<meta name="description" content="Season averages, game log and career for this Liberty Basketball Association player." />
</svelte:head>

<section class="page">
	{#if missing}
		<h1>Player not found</h1>
		<p>There’s no public card for this player. <a href="/teams">See the teams</a>.</p>
	{:else if failed}
		<p class="notice bad" role="alert">We couldn’t load this player. Please try again in a moment.</p>
	{:else if !card || !p}
		<div class="skeleton" style="height: 16rem" aria-busy="true"></div>
	{:else}
		<article class="card glass" style:--team={p.team.accent_hex ?? 'var(--gold)'}>
			<div class="top">
				<div>
					<h1>{p.name}</h1>
					<a class="team" href={teamHref(p.team.slug)}>
						{#if logoFor(p.team.slug)}<img src={logoFor(p.team.slug)} alt="" width="28" height="28" />{/if}
						{p.team.name}
					</a>
					<p class="facts">
						{[p.position ? positionName[p.position] : null, p.height, p.weight_lb ? `${p.weight_lb} lb` : null].filter(Boolean).join(', ')}
					</p>
				</div>
				{#if p.number !== null}<span class="number tabular" aria-label="Number {p.number}">{p.number}</span>{/if}
			</div>
			<dl class="avgs">
				<div><dt>Points per game</dt><dd class="tabular">{tenthsText(card.averages.points_tenths)}</dd></div>
				<div><dt>3-pointers per game</dt><dd class="tabular">{tenthsText(card.averages.threes_tenths)}</dd></div>
				<div><dt>Free throws per game</dt><dd class="tabular">{tenthsText(card.averages.free_throws_tenths)}</dd></div>
			</dl>
			<p class="sub">{p.season}: {card.averages.games} {card.averages.games === 1 ? 'game' : 'games'} scored in.</p>
		</article>

		<div class="actions">
			<button class="btn btn-quiet small" onclick={share}>Share this player</button>
			{#if shared}<span class="sub" role="status">{shared}</span>{/if}
		</div>

		{#if card.highlight}
			<h2>Highlight</h2>
			<div class="clip"><YouTube id={card.highlight.youtube_id} title={card.highlight.title} /></div>
			<p class="sub">{card.highlight.title}</p>
		{/if}

		<h2>Game log</h2>
		{#if !card.game_log.length}
			<p class="sub">No finished games yet this season.</p>
		{:else}
			<div class="wrap" role="region" aria-label="Game log" tabindex="-1">
				<table>
					<caption class="visually-hidden">Every finished game this season, newest first</caption>
					<thead>
						<tr><th scope="col">Date</th><th scope="col">Opponent</th><th scope="col">Result</th><th scope="col" class="n"><abbr title="Points">PTS</abbr></th><th scope="col" class="n"><abbr title="3-pointers">3PT</abbr></th><th scope="col" class="n"><abbr title="Free throws made">FT</abbr></th></tr>
					</thead>
					<tbody>
						{#each card.game_log as g (g.game_id)}
							<tr>
								<td>{shortDay(g.starts_at)}</td>
								<td>{g.home ? 'vs' : 'at'} {g.opponent ?? 'TBA'}</td>
								<td><a href={gameHref(g.game_id)}><span class="res {g.result}">{g.result}</span> {g.team_score}–{g.opponent_score}</a></td>
								<td class="n tabular strong">{g.points}</td>
								<td class="n tabular">{g.fg3}</td>
								<td class="n tabular">{g.ftm}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}

		{#if card.career.length}
			<h2>Career</h2>
			<div class="wrap" role="region" aria-label="Career" tabindex="-1">
				<table>
					<caption class="visually-hidden">Every season, newest first</caption>
					<thead>
						<tr><th scope="col">Season</th><th scope="col">Team</th><th scope="col" class="n"><abbr title="Games scored in">G</abbr></th><th scope="col" class="n"><abbr title="Points">PTS</abbr></th><th scope="col" class="n"><abbr title="Points per game">PPG</abbr></th><th scope="col" class="n"><abbr title="3-pointers">3PT</abbr></th><th scope="col" class="n"><abbr title="Free throws made">FT</abbr></th></tr>
					</thead>
					<tbody>
						{#each card.career as s (s.season + s.team)}
							<tr>
								<td>{s.season}</td>
								<td>{s.team}</td>
								<td class="n tabular">{s.games}</td>
								<td class="n tabular strong">{s.points}</td>
								<td class="n tabular">{tenthsText(s.points_tenths)}</td>
								<td class="n tabular">{s.fg3}</td>
								<td class="n tabular">{s.ftm}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	{/if}
</section>

<style>
	.page {
		margin-top: var(--space-6);
		display: grid;
		gap: var(--space-4);
	}
	.card {
		border-radius: var(--radius-panel);
		padding: var(--card-pad);
		border-left: 6px solid var(--team);
		display: grid;
		gap: var(--space-3);
	}
	.top {
		display: flex;
		justify-content: space-between;
		align-items: flex-start;
		gap: var(--space-3);
	}
	h1 {
		margin: 0;
		font-size: var(--step-3);
		color: var(--chalk);
	}
	.team {
		display: inline-flex;
		align-items: center;
		gap: var(--space-2);
		color: var(--gold);
		font-weight: 700;
		margin-top: var(--space-1);
	}
	.team img {
		border-radius: 50%;
	}
	.facts {
		color: var(--muted);
		margin: var(--space-1) 0 0;
	}
	.number {
		font-size: clamp(3.5rem, 2.5rem + 5vw, 5.5rem);
		font-weight: 900;
		line-height: 0.9;
		color: var(--team);
		opacity: 0.9;
	}
	.avgs {
		display: grid;
		grid-template-columns: repeat(3, 1fr);
		gap: var(--space-2);
		margin: 0;
	}
	.avgs div {
		display: grid;
		gap: 2px;
	}
	.avgs dt {
		color: var(--muted);
		font-size: var(--step--1);
		order: 2;
	}
	.avgs dd {
		margin: 0;
		font-size: var(--step-3);
		font-weight: 800;
		color: var(--gold);
		order: 1;
	}
	.actions {
		display: flex;
		gap: var(--space-2);
		align-items: center;
	}
	h2 {
		font-size: var(--step-1);
		color: var(--gold);
		margin: 0;
	}
	.clip {
		max-width: 40rem;
	}
	.wrap {
		overflow-x: auto;
		border-radius: var(--radius-panel);
		background: var(--panel);
		border: 1px solid var(--line);
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: var(--step--1);
	}
	th,
	td {
		padding: var(--space-2) var(--space-3);
		text-align: left;
		white-space: nowrap;
	}
	thead th {
		color: var(--muted);
		font-weight: 600;
	}
	tbody tr + tr td {
		border-top: 1px solid var(--line);
	}
	.n {
		text-align: right;
	}
	.strong {
		font-weight: 800;
		color: var(--chalk);
	}
	td a {
		color: var(--chalk);
	}
	.res {
		font-weight: 800;
	}
	.res.W {
		color: var(--gold);
	}
	.res.L {
		color: var(--muted);
	}
	.sub {
		color: var(--muted);
		font-size: var(--step--1);
		margin: 0;
	}
</style>

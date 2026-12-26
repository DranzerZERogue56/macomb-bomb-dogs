<script lang="ts">
	// One game: scoreboard, quarter by quarter, and box score. Refreshes every
	// 5 seconds while the game is live. Teammates see whole names; scorekeepers
	// get a link to the scorebook.
	import StatTable from '#lib/StatTable.svelte';
	import { api, ApiError, loadMe } from '#lib/http.ts';
	import { dayOf, isId, param, poll, scoreHref, statusWord, teamHref, timeOf, type GameHead, type Line } from '#lib/games.ts';
	import { logoFor } from '#lib/teams.ts';
	import { onMount } from 'svelte';
	import YouTube from '#lib/YouTube.svelte';
	import { mapHref } from '#lib/calendar.ts';
	import { loadVideos, type Video } from '#lib/videos.ts';

	type BoxSide = { players: Line[]; team_points: number };
	type Page = {
		game: GameHead;
		periods: { period: number; label: string; home: number; away: number }[];
		box: { home: BoxSide; away: BoxSide };
	};
	type Inside = { me: string | null; names: { roster_id: string; full_name: string }[] };

	let id = $state('');
	let page = $state<Page | null>(null);
	let missing = $state(false);
	let failed = $state(false);
	let canScore = $state(false);
	let names = $state<Record<string, string>>({});
	let me = $state<string | null>(null);
	let film = $state<Video[]>([]);

	let live = $derived(page?.game.status === 'live');
	let g = $derived(page?.game);

	async function load() {
		page = await api<Page>('GET', `/api/v1/games/${id}`, undefined, { noCache: true });
		failed = false;
	}

	async function insider(slug: string) {
		const r = await api<Inside>('GET', `/api/v1/teams/${slug}/inside`).catch(() => null);
		if (!r) return;
		for (const n of r.names) names[n.roster_id] = n.full_name;
		me ??= r.me;
	}

	onMount(() => {
		id = param('id');
		if (!isId(id)) {
			missing = true;
			return;
		}
		loadVideos(id)
			.then((v) => (film = v))
			.catch(() => undefined);
		load()
			.then(async () => {
				const who = await loadMe().catch(() => null);
				if (!who || who.two_step_needed || !page) return;
				await Promise.all([
					insider(page.game.home.slug),
					page.game.away ? insider(page.game.away.slug) : Promise.resolve(),
					api('GET', `/api/v1/games/${id}/scorebook`)
						.then(() => (canScore = true))
						.catch(() => undefined)
				]);
			})
			.catch((e) => {
				if (e instanceof ApiError && e.status === 404) missing = true;
				else failed = true;
			});
		return poll(load, 5_000, () => live);
	});

	/** A quarter the live game hasn't reached yet. */
	const ahead = (period: number) => live && period > (g?.period ?? 0);
	const title = $derived(g ? `${g.home.name} vs ${g.away?.name ?? 'TBA'}` : 'Game');
</script>

<svelte:head>
	<title>{title} | LBA</title>
	<meta name="description" content="Live score and box score for this Liberty Basketball Association game." />
</svelte:head>

<section class="page">
	{#if missing}
		<h1>Game not found</h1>
		<p>This game isn’t on the schedule. <a href="/schedule">See every game</a>.</p>
	{:else if failed}
		<p class="notice bad" role="alert">We couldn’t load this game. Please try again in a moment.</p>
	{:else if !page || !g}
		<div class="skeleton" style="height: 14rem" aria-busy="true"></div>
	{:else}
		<p class="crumb"><a href="/schedule">Schedule and scores</a></p>
		<article class="board glass" aria-labelledby="board-title">
			<h1 id="board-title" class="visually-hidden">{title}</h1>
			<a class="side" href={teamHref(g.home.slug)}>
				{#if logoFor(g.home.slug)}<img src={logoFor(g.home.slug)} alt="" width="72" height="72" />{/if}
				<span class="name">{g.home.name}</span>
				<span class="label">Home</span>
			</a>
			<div class="middle">
				<p class="scores tabular" aria-live={live ? 'polite' : 'off'}>
					{#if g.home.score !== null}
						<span>{g.home.score}</span><span class="dash" aria-hidden="true">–</span><span>{g.away?.score ?? 0}</span>
					{:else}
						<span class="vs">vs</span>
					{/if}
				</p>
				{#if live}
					<p><span class="live">Live</span> {g.period_label}</p>
				{:else if g.status === 'scheduled'}
					<p class="when">{dayOf(g.starts_at)}<br />{timeOf(g.starts_at)}</p>
				{:else}
					<p class="state">{statusWord[g.status]}</p>
				{/if}
			</div>
			{#if g.away}
				<a class="side" href={teamHref(g.away.slug)}>
					{#if logoFor(g.away.slug)}<img src={logoFor(g.away.slug)} alt="" width="72" height="72" />{/if}
					<span class="name">{g.away.name}</span>
					<span class="label">Away</span>
				</a>
			{:else}
				<span class="side"><span class="name">Opponent to be announced</span></span>
			{/if}
			<p class="venue">{#if mapHref(g.venue)}<a href={mapHref(g.venue)} target="_blank" rel="noopener">{g.venue}</a>{:else}{g.venue}{/if}</p>
		</article>

		{#if canScore}
			<a class="btn btn-action keep" href={scoreHref(g.id)}>Open the scorebook</a>
		{/if}

		{#if page.periods.some((p) => p.home || p.away) || g.status !== 'scheduled'}
			<div class="wrap">
				<table class="line">
					<caption>Quarter by quarter</caption>
					<thead>
						<tr>
							<th scope="col">Team</th>
							{#each page.periods as p (p.period)}<th scope="col">{p.label}</th>{/each}
							<th scope="col">Total</th>
						</tr>
					</thead>
					<tbody>
						<tr>
							<th scope="row">{g.home.name}</th>
							{#each page.periods as p (p.period)}<td class="tabular">{ahead(p.period) ? '–' : p.home}</td>{/each}
							<td class="tabular total">{g.home.score ?? 0}</td>
						</tr>
						{#if g.away}
							<tr>
								<th scope="row">{g.away.name}</th>
								{#each page.periods as p (p.period)}<td class="tabular">{ahead(p.period) ? '–' : p.away}</td>{/each}
								<td class="tabular total">{g.away.score ?? 0}</td>
							</tr>
						{/if}
					</tbody>
				</table>
			</div>
		{/if}

		<h2>Box score</h2>
		<StatTable caption={g.home.name} lines={page.box.home.players} teamPoints={page.box.home.team_points} {names} {me} />
		{#if g.away}
			<StatTable caption={g.away.name} lines={page.box.away.players} teamPoints={page.box.away.team_points} {names} {me} />
		{/if}
		<p class="sub">FT: free throws made. 2PT and 3PT: baskets made. {live ? 'Updates every few seconds.' : ''}</p>
		{#if film.length}
			<h2>Game film</h2>
			<ul class="film">
				{#each film as v (v.id)}
					<li>
						<YouTube id={v.youtube_id} title={v.title} />
						<span><strong>{v.title}</strong> <span class="sub">from the {v.team_name}</span></span>
					</li>
				{/each}
			</ul>
		{/if}
	{/if}
</section>

<style>
	.film {
		list-style: none;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 22rem), 1fr));
		gap: var(--space-3);
	}
	.film li {
		display: grid;
		gap: var(--space-1);
	}
	.page {
		margin-top: var(--space-6);
		display: grid;
		gap: var(--space-4);
	}
	.crumb a {
		color: var(--gold);
	}
	.board {
		border-radius: var(--radius-panel);
		padding: var(--card-pad);
		display: grid;
		grid-template-columns: 1fr auto 1fr;
		align-items: center;
		gap: var(--space-3);
		text-align: center;
	}
	.side {
		display: grid;
		justify-items: center;
		gap: var(--space-1);
		color: var(--chalk);
		text-decoration: none;
	}
	.side img {
		border-radius: 50%;
	}
	.name {
		font-weight: 700;
		font-size: var(--step-0);
	}
	.label {
		color: var(--muted);
		font-size: var(--step--1);
	}
	.middle {
		display: grid;
		gap: var(--space-2);
		justify-items: center;
	}
	.scores {
		font-size: clamp(2.25rem, 1.6rem + 3vw, 3.75rem);
		font-weight: 800;
		line-height: 1;
		display: flex;
		gap: var(--space-2);
		color: var(--chalk);
	}
	.dash {
		color: var(--muted);
	}
	.vs {
		font-size: var(--step-2);
		color: var(--muted);
	}
	.live {
		background: var(--red);
		color: #fff;
		border-radius: 6px;
		padding: 2px 8px;
		font-weight: 700;
	}
	.when,
	.state {
		color: var(--gold);
		font-weight: 700;
	}
	.venue {
		grid-column: 1 / -1;
		color: var(--muted);
		font-size: var(--step--1);
	}
	.keep {
		justify-self: start;
	}
	h2 {
		font-size: var(--step-2);
		color: var(--gold);
		margin-top: var(--space-4);
	}
	.wrap {
		overflow-x: auto;
		border-radius: var(--radius-panel);
		background: var(--panel);
		border: 1px solid var(--line);
	}
	.line {
		width: 100%;
		border-collapse: collapse;
		font-size: var(--step--1);
	}
	.line caption {
		text-align: left;
		padding: var(--space-3) var(--space-4);
		font-weight: 700;
		color: var(--gold);
		font-size: var(--step-0);
	}
	.line th,
	.line td {
		padding: var(--space-2) var(--space-2);
		text-align: right;
	}
	.line th[scope='row'],
	.line thead th:first-child {
		text-align: left;
		padding-left: var(--space-4);
	}
	.line thead th {
		color: var(--muted);
		font-weight: 600;
	}
	.total {
		font-weight: 800;
		color: var(--gold);
		padding-right: var(--space-4);
	}
	.sub {
		color: var(--muted);
		font-size: var(--step--1);
	}
</style>

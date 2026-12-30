<script lang="ts">
	// One game: a scoreboard that stays on screen, then tabs for Summary
	// (recap, leaders, quarters, photos), Box score, Plays and Film. Refreshes
	// every 5 seconds while live. Teammates see whole names; scorekeepers get a
	// link to the scorebook. The open tab is in the address, so it can be shared.
	import StatTable from '#lib/StatTable.svelte';
	import { api, ApiError, loadMe } from '#lib/http.ts';
	import { dayOf, isId, param, poll, scoreHref, statusWord, teamHref, timeOf, type GameHead, type Line } from '#lib/games.ts';
	import { logoFor } from '#lib/teams.ts';
	import { onMount } from 'svelte';
	import YouTube from '#lib/YouTube.svelte';
	import { mapHref } from '#lib/calendar.ts';
	import { loadVideos, type Video } from '#lib/videos.ts';
	import RollNumber from '#lib/RollNumber.svelte';
	import { API_URL } from '#lib/api.ts';
	import { fly } from 'svelte/transition';

	type BoxSide = { players: Line[]; team_points: number };
	type Leader = { roster_id: string; name: string; points: number; fg3: number };
	type Photo = { id: string; url: string; width: number; height: number; alt_text: string };
	type Play = { id: string; period: number; period_label: string; home: boolean; points: number; roster_id: string | null; name: string | null; home_score: number; away_score: number };
	type Page = {
		game: GameHead;
		leaders: { home: Leader | null; away: Leader | null; threes: (Leader & { home: boolean }) | null };
		recap: string | null;
		photos: Photo[];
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
	let plays = $state<Play[]>([]);
	let tab = $state<Tab | null>(null);
	let loadedAt = $state(0);
	let now = $state(Date.now());
	let shared = $state('');

	let live = $derived(page?.game.status === 'live');
	let g = $derived(page?.game);

	type Tab = 'summary' | 'box' | 'plays' | 'film';
	const tabs = $derived<{ id: Tab; label: string }[]>([
		{ id: 'summary', label: 'Summary' },
		{ id: 'box', label: 'Box score' },
		{ id: 'plays', label: 'Plays' },
		...(film.length ? [{ id: 'film' as Tab, label: 'Film' }] : [])
	]);
	/** Newest first, the way people follow a live game. */
	const newestFirst = $derived([...plays].reverse());
	const ago = $derived(Math.max(0, Math.round((now - loadedAt) / 1000)));

	async function load() {
		const [p, pl] = await Promise.all([
			api<Page>('GET', `/api/v1/games/${id}`, undefined, { noCache: true }),
			api<{ plays: Play[] }>('GET', `/api/v1/games/${id}/plays`, undefined, { noCache: true })
		]);
		page = p;
		plays = pl.plays;
		loadedAt = Date.now();
		failed = false;
		if (!tab) {
			const fromHash = location.hash.slice(1) as Tab;
			tab = ['summary', 'box', 'plays', 'film'].includes(fromHash) ? fromHash : p.game.status === 'live' ? 'plays' : 'summary';
		}
	}

	function pick(t: Tab) {
		tab = t;
		history.replaceState(history.state, '', `#${t}`);
	}
	function onTabKey(e: KeyboardEvent) {
		if (e.key !== 'ArrowRight' && e.key !== 'ArrowLeft') return;
		const i = tabs.findIndex((t) => t.id === tab);
		const next = tabs[(i + (e.key === 'ArrowRight' ? 1 : tabs.length - 1)) % tabs.length];
		pick(next.id);
		document.getElementById(`tab-${next.id}`)?.focus();
	}

	async function share() {
		const url = location.href;
		try {
			if (navigator.share) await navigator.share({ title, url });
			else {
				await navigator.clipboard.writeText(url);
				shared = 'Link copied.';
			}
		} catch {
			/* they closed the share sheet */
		}
	}

	const nameOf = (rosterId: string | null, short: string | null) => (rosterId && names[rosterId]) || short || 'Team';
	const reduce = () => typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

	async function insider(slug: string) {
		const r = await api<Inside>('GET', `/api/v1/teams/${slug}/inside`).catch(() => null);
		if (!r) return;
		for (const n of r.names) names[n.roster_id] = n.full_name;
		me ??= r.me;
	}

	// "I'm here" for a player in this game, from an hour before tip-off.
	let checkin = $state<'' | 'open' | 'done'>('');
	let checkinError = $state('');
	async function checkIn() {
		checkinError = '';
		try {
			await api('POST', `/api/v1/games/${id}/checkin`, {});
			navigator.vibrate?.([15, 60, 15]);
			checkin = 'done';
		} catch (e) {
			checkinError = (e as ApiError).message;
		}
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
					api<{ game: { id: string; can_check_in: boolean; checked_in: boolean } | null }>('GET', '/api/v1/me/next-game', undefined, { noCache: true })
						.then((r) => {
							if (r.game?.id === id) checkin = r.game.checked_in ? 'done' : r.game.can_check_in ? 'open' : '';
						})
						.catch(() => undefined),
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
		const stop = poll(load, 5_000, () => live);
		const tick = setInterval(() => (now = Date.now()), 1_000);
		return () => {
			stop();
			clearInterval(tick);
		};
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
				{#if logoFor(g.home.slug)}<img src={logoFor(g.home.slug)} alt="" width="56" height="56" />{/if}
				<span class="name">{g.home.name}</span>
			</a>
			<div class="middle">
				<p class="scores tabular" aria-live={live ? 'polite' : 'off'}>
					{#if g.home.score !== null}
						<RollNumber value={g.home.score} /><span class="dash" aria-hidden="true">–</span><RollNumber value={g.away?.score ?? 0} />
					{:else}
						<span class="vs">vs</span>
					{/if}
				</p>
				{#if live}
					<p class="status"><span class="live"><span class="dot" aria-hidden="true"></span>Live</span> {g.period_label}</p>
				{:else if g.status === 'scheduled'}
					<p class="when">{dayOf(g.starts_at)}<br />{timeOf(g.starts_at)}</p>
				{:else}
					<p class="state">{statusWord[g.status]}</p>
				{/if}
			</div>
			{#if g.away}
				<a class="side" href={teamHref(g.away.slug)}>
					{#if logoFor(g.away.slug)}<img src={logoFor(g.away.slug)} alt="" width="56" height="56" />{/if}
					<span class="name">{g.away.name}</span>
				</a>
			{:else}
				<span class="side"><span class="name">Opponent to be announced</span></span>
			{/if}
			{#if live}<p class="updated" aria-hidden="true">Updated {ago < 3 ? 'just now' : `${ago}s ago`}</p>{/if}
		</article>

		<div class="actions">
			<p class="venue">{#if mapHref(g.venue)}<a href={mapHref(g.venue)} target="_blank" rel="noopener">{g.venue}</a>{:else}{g.venue}{/if}</p>
			<button class="btn btn-quiet small" onclick={share}>Share this game</button>
			{#if shared}<span class="sub" role="status">{shared}</span>{/if}
			{#if canScore}<a class="btn btn-action small" href={scoreHref(g.id)}>Open the scorebook</a>{/if}
			{#if checkin === 'open'}<button class="btn btn-action small" onclick={checkIn}>I’m here</button>{/if}
			{#if checkin === 'done'}<span class="sub" role="status">You’re checked in.</span>{/if}
			{#if checkinError}<span class="sub" role="alert">{checkinError}</span>{/if}
		</div>

		<div class="tabs" role="tablist" aria-label="Game sections" tabindex="-1" onkeydown={onTabKey}>
			{#each tabs as t (t.id)}
				<button id="tab-{t.id}" role="tab" aria-selected={tab === t.id} aria-controls="game-panel" tabindex={tab === t.id ? 0 : -1} onclick={() => pick(t.id)}>{t.label}</button>
			{/each}
		</div>

		<div id="game-panel" role="tabpanel" aria-labelledby="tab-{tab}" class="panel">
			{#if tab === 'summary'}
				{#if page.recap}<p class="recap">{page.recap}</p>{/if}
				{#if g.status === 'scheduled' && !plays.length}
					<p class="sub">Tip-off is {dayOf(g.starts_at)} at {timeOf(g.starts_at)}. Scores, plays and leaders show up here once the game starts.</p>
				{/if}
				{#if page.leaders.home || page.leaders.away}
					<h2>Leaders</h2>
					<ul class="leaders">
						{#if page.leaders.home}
							<li><span class="lab">Top scorer, {g.home.name}</span><strong>{nameOf(page.leaders.home.roster_id, page.leaders.home.name)}</strong><span class="big tabular">{page.leaders.home.points}<small> pts</small></span></li>
						{/if}
						{#if page.leaders.away && g.away}
							<li><span class="lab">Top scorer, {g.away.name}</span><strong>{nameOf(page.leaders.away.roster_id, page.leaders.away.name)}</strong><span class="big tabular">{page.leaders.away.points}<small> pts</small></span></li>
						{/if}
						{#if page.leaders.threes}
							<li><span class="lab">Most 3-pointers</span><strong>{nameOf(page.leaders.threes.roster_id, page.leaders.threes.name)}</strong><span class="big tabular">{page.leaders.threes.fg3}<small> made</small></span></li>
						{/if}
					</ul>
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
				{#if page.photos.length}
					<h2>Photos from this game</h2>
					<ul class="photos">
						{#each page.photos as ph (ph.id)}
							<li><img src="{API_URL}{ph.url}" alt={ph.alt_text} width={ph.width} height={ph.height} loading="lazy" /></li>
						{/each}
					</ul>
				{/if}
			{:else if tab === 'box'}
				<StatTable caption={g.home.name} lines={page.box.home.players} teamPoints={page.box.home.team_points} {names} {me} />
				{#if g.away}
					<StatTable caption={g.away.name} lines={page.box.away.players} teamPoints={page.box.away.team_points} {names} {me} />
				{/if}
				<p class="sub">FT: free throws made. 2PT and 3PT: baskets made. {live ? 'Updates every few seconds.' : ''}</p>
			{:else if tab === 'plays'}
				{#if !plays.length}
					<p class="sub">No baskets yet. {live ? 'They show up here as they happen.' : ''}</p>
				{:else}
					<ol class="plays" aria-label="Every basket, newest first">
						{#each newestFirst as p, i (p.id)}
							{#if i === 0 || newestFirst[i - 1].period !== p.period}
								<li class="q" aria-hidden="true">{p.period_label}</li>
							{/if}
							<li class={["play", { home: p.home }]} in:fly={{ y: -12, duration: reduce() ? 0 : 320 }}>
								<span class={["pts", { three: p.points === 3 }]}>+{p.points}</span>
								<span class="who">
									<strong>{nameOf(p.roster_id, p.name)}</strong>
									<span class="sub">{p.home ? g.home.name : (g.away?.name ?? '')}, {p.points === 1 ? 'free throw' : `${p.points}-pointer`}, {p.period_label}</span>
								</span>
								<span class="run tabular" aria-label="Score {p.home_score} to {p.away_score}">{p.home_score}–{p.away_score}</span>
							</li>
						{/each}
					</ol>
				{/if}
			{:else if tab === 'film'}
				<ul class="film">
					{#each film as v (v.id)}
						<li>
							<YouTube id={v.youtube_id} title={v.title} />
							<span><strong>{v.title}</strong> <span class="sub">from the {v.team_name}</span></span>
						</li>
					{/each}
				</ul>
			{/if}
		</div>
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
		padding: var(--space-3) var(--space-4);
		display: grid;
		grid-template-columns: 1fr auto 1fr;
		align-items: center;
		gap: var(--space-3);
		text-align: center;
		/* stays on screen while you read plays and stats */
		position: sticky;
		top: var(--space-2);
		z-index: 5;
	}
	.updated {
		grid-column: 1 / -1;
		margin: 0;
		color: var(--muted);
		font-size: var(--step--1);
	}
	.status {
		display: flex;
		align-items: center;
		gap: var(--space-1);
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
	.actions {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-2);
	}
	.actions .venue {
		flex: 1 1 12rem;
		margin: 0;
	}
	.tabs {
		display: flex;
		gap: var(--space-1);
		overflow-x: auto;
		border-bottom: 1px solid var(--line);
	}
	.tabs button {
		background: none;
		border: 0;
		border-bottom: 3px solid transparent;
		color: var(--muted);
		font: inherit;
		font-weight: 700;
		padding: var(--space-2) var(--space-3);
		min-height: 44px;
		cursor: pointer;
		white-space: nowrap;
	}
	.tabs button[aria-selected='true'] {
		color: var(--gold);
		border-bottom-color: var(--gold);
	}
	.tabs button:focus-visible {
		outline: 2px solid var(--gold);
		outline-offset: -2px;
	}
	.panel {
		display: grid;
		gap: var(--space-4);
	}
	.recap {
		font-size: var(--step-0);
		line-height: 1.55;
		max-width: 65ch;
		margin: 0;
	}
	.leaders {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 13rem), 1fr));
		gap: var(--space-2);
	}
	.leaders li {
		display: grid;
		gap: 2px;
		padding: var(--space-3);
		border-radius: var(--radius-panel);
		background: var(--panel);
		border: 1px solid var(--line);
	}
	.lab {
		color: var(--muted);
		font-size: var(--step--1);
	}
	.big {
		font-size: var(--step-2);
		font-weight: 800;
		color: var(--gold);
	}
	.big small {
		font-size: var(--step--1);
		color: var(--muted);
		font-weight: 600;
	}
	.photos {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 14rem), 1fr));
		gap: var(--space-2);
	}
	.photos img {
		width: 100%;
		height: auto;
		border-radius: var(--radius-panel);
		display: block;
	}
	.plays {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		gap: var(--space-1);
	}
	.q {
		color: var(--gold);
		font-weight: 800;
		margin-top: var(--space-2);
	}
	.play {
		display: grid;
		grid-template-columns: auto 1fr auto;
		align-items: center;
		gap: var(--space-3);
		padding: var(--space-2) var(--space-3);
		border-radius: 12px;
		background: var(--panel);
		border-left: 4px solid var(--line);
	}
	.play.home {
		border-left-color: var(--gold);
	}
	.who {
		display: grid;
	}
	.pts {
		font-weight: 800;
		min-width: 2.5ch;
		color: var(--chalk);
	}
	.pts.three {
		color: var(--gold);
	}
	.run {
		font-weight: 700;
		color: var(--muted);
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
		color: var(--muted);
		font-size: var(--step--1);
	}
	h2 {
		font-size: var(--step-1);
		color: var(--gold);
		margin: 0;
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

<script lang="ts">
	// The live scorebook, built for a phone at the scorer's table.
	// Each tap is one basket with its own Idempotency-Key: if the connection
	// drops, "Try again" resends the same key, so it can never count twice.
	import { api, ApiError, loadMe, newKey } from '#lib/http.ts';
	import { gameHref, isId, param, poll, type GameHead, type Line } from '#lib/games.ts';
	import { goto } from '$app/navigation';
	import { onMount } from 'svelte';

	type Basket = { id: string; side: 'home' | 'away'; name: string | null; number: number | null; points: number; period_label: string; void: boolean };
	type Book = { game: GameHead; can_reopen: boolean; home_roster: Line[]; away_roster: Line[]; baskets: Basket[]; arrived: string[] };
	type Pending = { body: { side: 'home' | 'away'; roster_id: string | null; points: number }; key: string; label: string };

	let id = $state('');
	let book = $state<Book | null>(null);
	let missing = $state(false);
	let busy = $state(false);
	let error = $state('');
	let failed = $state<Pending | null>(null);
	let last = $state('');

	let g = $derived(book?.game);
	let live = $derived(g?.status === 'live');
	const rosterOf = (s: 'home' | 'away') => (s === 'home' ? (book?.home_roster ?? []) : (book?.away_roster ?? []));
	let teamName = (s: 'home' | 'away') => (s === 'home' ? g?.home.name : g?.away?.name) ?? '';

	async function load() {
		book = await api<Book>('GET', `/api/v1/games/${id}/scorebook`, undefined, { noCache: true });
	}

	onMount(() => {
		id = param('game');
		if (!isId(id)) {
			missing = true;
			return;
		}
		(async () => {
			const me = await loadMe().catch(() => null);
			if (!me || me.two_step_needed) return goto(`/login`);
			await load().catch((e) => {
				if (e instanceof ApiError && (e.code === 'two_step_needed' || e.code === 'two_step_setup_needed')) error = e.message;
				else missing = true;
			});
		})();
		return poll(load, 4_000, () => live && !busy);
	});

	async function send(p: Pending) {
		busy = true;
		error = '';
		try {
			await api('POST', `/api/v1/games/${id}/baskets`, p.body, { idempotencyKey: p.key });
			failed = null;
			last = `${p.label}: +${p.body.points}`;
			await load();
		} catch (e) {
			const a = e as ApiError;
			if (a.status === 0 || a.status >= 500) failed = p;
			error = a.status === 0 ? 'That basket didn’t save: no connection. Tap “Try again”.' : (a.fields[0]?.message ?? a.message);
		}
		busy = false;
	}

	function tap(side: 'home' | 'away', player: Line | null, points: number) {
		if (busy || !live) return;
		const label = player ? `${player.number !== null ? `#${player.number} ` : ''}${player.name}` : `${teamName(side)} (team)`;
		send({ body: { side, roster_id: player?.roster_id ?? null, points }, key: newKey(), label });
	}

	async function undo(b: Basket) {
		busy = true;
		error = '';
		try {
			await api('POST', `/api/v1/games/${id}/baskets/${b.id}/undo`, {});
			last = `Undone: ${b.name ?? 'Team'} +${b.points}`;
			await load();
		} catch (e) {
			error = (e as ApiError).message;
		}
		busy = false;
	}

	async function clock(action: string, ask?: string) {
		if (ask && !confirm(ask)) return;
		busy = true;
		error = '';
		try {
			book = await api<Book>('POST', `/api/v1/games/${id}/clock`, { action });
		} catch (e) {
			error = (e as ApiError).message;
		}
		busy = false;
	}
</script>

<svelte:head>
	<title>Scorebook | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="page">
	{#if missing}
		<h1>Scorebook not available</h1>
		<p>Only this game’s scorekeepers and its teams’ admins can keep score. <a href="/schedule">Back to the schedule</a>.</p>
	{:else if !book || !g}
		{#if error}<p class="notice bad" role="alert">{error} <a href="/login">Log in</a></p>{:else}<div class="skeleton" style="height: 16rem" aria-busy="true"></div>{/if}
	{:else}
		<header class="board" aria-label="Scoreboard">
			<div class="team"><span class="name">{g.home.name}</span><span class="pts tabular">{g.home.score ?? 0}</span></div>
			<div class="state">
				{#if live}<span class="live">Live</span><span class="q">{g.period_label}</span>
				{:else if g.status === 'final'}<span class="q">Final</span>
				{:else}<span class="q">Not started</span>{/if}
			</div>
			<div class="team"><span class="name">{g.away?.name ?? 'TBA'}</span><span class="pts tabular">{g.away?.score ?? 0}</span></div>
		</header>

		<p class="visually-hidden" role="status" aria-live="polite">{last}</p>
		{#if error}
			<p class="notice bad" role="alert">
				{error}
				{#if failed}<button class="btn btn-action small" disabled={busy} onclick={() => failed && send(failed)}>Try again</button>{/if}
			</p>
		{:else if last}
			<p class="notice good" aria-hidden="true">{last}</p>
		{/if}

		{#if g.status === 'scheduled' || g.status === 'postponed'}
			<button class="btn btn-action big" disabled={busy || !g.away} onclick={() => clock('start', 'Start the game now? The score goes live for everyone.')}>Start the game</button>
			{#if !g.away}<p class="sub">Set the opponent in the admin area before starting.</p>{/if}
		{/if}

		{#if live || g.status === 'final'}
			<div class="sides">
				{@render column('home')}
				{#if g.away}{@render column('away')}{/if}
			</div>

			<div class="clock">
				{#if live}
					<button class="btn btn-quiet" disabled={busy || (g.period ?? 1) <= 1} onclick={() => clock('previous_period')}>Back a quarter</button>
					<button class="btn btn-gold" disabled={busy || (g.period ?? 8) >= 8} onclick={() => clock('next_period')}>{(g.period ?? 1) >= 4 ? 'Start overtime' : 'Next quarter'}</button>
					<button class="btn btn-action" disabled={busy} onclick={() => clock('end', 'End the game? The score becomes final.')}>End game</button>
				{:else if book.can_reopen}
					<button class="btn btn-quiet" disabled={busy} onclick={() => clock('reopen', 'Reopen this game to fix its score?')}>Reopen to fix the score</button>
				{:else}
					<p class="sub">This game is final. A team admin can reopen it to fix a mistake.</p>
				{/if}
			</div>

			<h2>Last baskets</h2>
			{#if !book.baskets.length}<p class="sub">No baskets yet.</p>{/if}
			<ol class="log">
				{#each book.baskets as b (b.id)}
					<li class={[b.void && 'void']}>
						<span>{b.period_label}</span>
						<span class="what">+{b.points} {b.side === 'home' ? g.home.name : g.away?.name}: {b.name ? `${b.number !== null ? `#${b.number} ` : ''}${b.name}` : 'Team'}</span>
						{#if b.void}<span class="sub">Undone</span>
						{:else if live}<button class="btn btn-quiet small" disabled={busy} onclick={() => undo(b)}>Undo</button>{/if}
					</li>
				{/each}
			</ol>
		{/if}
		<p><a href={gameHref(g.id)}>See the public game page</a></p>
	{/if}
</section>

{#snippet column(side: 'home' | 'away')}
	<section class="side" aria-label="Players on {teamName(side)}">
		<h2 class="side-name">{teamName(side)}</h2>
		<ul class="players">
			{#each [...rosterOf(side), null] as p (p?.roster_id ?? 'team')}
				<li class="player">
					<span class="num tabular">{p ? (p.number ?? '–') : 'T'}</span>
					<span class="who">
						<span class="pname">{p ? p.name : 'Team'}</span>
						<span class="sub">{p ? `${p.points} pts` : 'not one player'}{#if p && book?.arrived.includes(p.roster_id)}<span class="arrived">Arrived</span>{/if}</span>
					</span>
					<span class="taps">
						{#each [1, 2, 3] as n (n)}
							<button class="tap" disabled={busy || !live} onclick={() => tap(side, p, n)} aria-label="Add {n} {n === 1 ? 'point' : 'points'} for {p ? p.name : `${teamName(side)} (team)`}">+{n}</button>
						{/each}
					</span>
				</li>
			{/each}
		</ul>
	</section>
{/snippet}

<style>
	.arrived {
		margin-left: var(--space-1);
		padding: 0 6px;
		border-radius: 6px;
		background: var(--gold);
		color: #000;
		font-weight: 700;
	}
	.page {
		margin-top: var(--space-4);
		display: grid;
		gap: var(--space-4);
	}
	.board {
		position: sticky;
		top: calc(var(--safe-top) + var(--space-2));
		z-index: 5;
		display: grid;
		grid-template-columns: 1fr auto 1fr;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-3) var(--space-4);
		border-radius: var(--radius-panel);
		background: var(--panel-solid);
		border: 1px solid var(--gold);
		box-shadow: 0 8px 24px rgb(0 0 0 / 0.5);
	}
	.team {
		display: grid;
		justify-items: center;
		text-align: center;
	}
	.name {
		font-size: var(--step--1);
		color: var(--muted);
		font-weight: 600;
	}
	.pts {
		font-size: clamp(2.25rem, 1.8rem + 2vw, 3rem);
		font-weight: 800;
		line-height: 1.05;
	}
	.state {
		display: grid;
		justify-items: center;
		gap: var(--space-1);
	}
	.live {
		background: var(--red);
		color: #fff;
		border-radius: 6px;
		padding: 2px 8px;
		font-weight: 700;
		font-size: var(--step--1);
	}
	.q {
		color: var(--gold);
		font-weight: 800;
		font-size: var(--step-1);
	}
	.big {
		min-height: 64px;
		font-size: var(--step-1);
	}
	/* One column per team, side by side on every screen. */
	.sides {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: var(--space-2);
		align-items: start;
		/* Wide screens: keep boxes tight so the buttons sit next to the name. */
		max-width: 50rem;
		width: 100%;
		margin-inline: auto;
	}
	.side {
		container-type: inline-size;
		display: grid;
		gap: var(--space-2);
		min-width: 0;
	}
	.side-name {
		font-size: var(--step-0);
		color: var(--gold);
		margin: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.players {
		list-style: none;
		padding: 0;
		display: grid;
		gap: 6px;
	}
	/* Narrow column (phones): number and name on top, the three buttons below.
	   Wide column: everything on one line, buttons right after the name. */
	.player {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		grid-template-areas: 'num who' 'taps taps';
		align-items: center;
		gap: 6px var(--space-2);
		padding: 6px var(--space-2);
		border-radius: var(--radius-btn);
		background: var(--panel);
		border: 1px solid var(--line);
	}
	@container (min-width: 22rem) {
		.player {
			grid-template-columns: auto minmax(0, 1fr) auto;
			grid-template-areas: 'num who taps';
		}
	}
	.num {
		grid-area: num;
		display: inline-grid;
		place-items: center;
		min-width: 2rem;
		height: 2rem;
		border-radius: 8px;
		background: rgb(220 160 78 / 0.16);
		color: var(--gold);
		font-weight: 800;
	}
	.who {
		grid-area: who;
		display: grid;
		min-width: 0;
		line-height: 1.2;
	}
	.pname {
		font-weight: 700;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.who .sub {
		font-size: 0.8rem;
	}
	.taps {
		grid-area: taps;
		display: grid;
		grid-template-columns: repeat(3, minmax(44px, 1fr));
		gap: 6px;
	}
	.tap {
		height: 44px;
		border-radius: 10px;
		border: 1px solid var(--gold);
		background: rgb(220 160 78 / 0.12);
		color: var(--chalk);
		font: inherit;
		font-weight: 800;
		cursor: pointer;
		touch-action: manipulation;
	}
	@container (min-width: 22rem) {
		.taps {
			grid-template-columns: repeat(3, 48px);
		}
	}
	.tap:active:not(:disabled) {
		background: var(--gold);
		color: var(--ink);
	}
	.tap:disabled {
		opacity: 0.4;
		cursor: not-allowed;
	}
	.clock {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	h2 {
		font-size: var(--step-1);
		color: var(--gold);
	}
	.log {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-1);
	}
	.log li {
		display: flex;
		gap: var(--space-3);
		align-items: center;
		padding: var(--space-2) 0;
		border-top: 1px solid rgb(220 160 78 / 0.1);
		font-size: var(--step--1);
	}
	.log .what {
		flex: 1;
	}
	.log .void .what {
		text-decoration: line-through;
		color: var(--muted);
	}
	.sub {
		color: var(--muted);
		font-size: var(--step--1);
		font-weight: 400;
	}
</style>

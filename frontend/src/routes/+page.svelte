<script lang="ts">
	import Logo from '#lib/Logo.svelte';
	import Socials from '#lib/Socials.svelte';
	import { brand } from '#lib/brand.ts';
	import NextGame from '#lib/NextGame.svelte';
	import TeamList from '#lib/TeamList.svelte';
	import type { Game } from '#lib/NextGame.svelte';
	import type { Team } from '#lib/TeamList.svelte';
	import { cachedHome, loadHome, saveHome } from '#lib/api.ts';
	import { fallbackTeams } from '#lib/teams.ts';
	import { api, logOut } from '#lib/http.ts';
	import { session } from '#lib/session.svelte.ts';
	import News from '#lib/News.svelte';
	import Files from '#lib/Files.svelte';
	import { loadFiles, type Doc } from '#lib/files.ts';
	import MyNextGame, { type MyGame } from '#lib/MyNextGame.svelte';
	import { loadNews, type Post } from '#lib/news.ts';

	let game: Game | null = $state(null);
	let teams: Team[] = $state(fallbackTeams);
	let loading = $state(false);
	// Logged in: the front box shrinks to the logo, "My profile" and "Log out".
	// The layout reads the saved hint and checks with the server.
	let signedIn = $derived(session.signedIn);
	let leaving = $state(false);
	async function leave() {
		leaving = true;
		await logOut();
		leaving = false;
	}

	// Live data from the backend: last copy first, then a fresh one (stale-while-revalidate).
	$effect(() => {
		const cached = cachedHome();
		if (cached) {
			game = cached.game;
			teams = cached.teams.length ? cached.teams : fallbackTeams;
		} else {
			loading = true;
		}
		const ctrl = new AbortController();
		const slow = setTimeout(() => ctrl.abort(), 8000);
		loadHome(ctrl.signal)
			.then((data) => {
				game = data.game;
				teams = data.teams.length ? data.teams : fallbackTeams;
				saveHome(data);
			})
			.catch(() => {
				// Backend unreachable: keep the last copy or the placeholder.
			})
			.finally(() => {
				clearTimeout(slow);
				loading = false;
			});
		return () => ctrl.abort();
	});
	// Logged-in players: their own next game, first.
	let mine = $state<MyGame | null>(null);
	$effect(() => {
		if (!signedIn) {
			mine = null;
			return;
		}
		api<{ game: MyGame | null }>('GET', '/api/v1/me/next-game', undefined, { noCache: true })
			.then((r) => (mine = r.game))
			.catch(() => (mine = null));
	});

	// League documents: only shown when there are some.
	let docs = $state<Doc[]>([]);
	$effect(() => {
		loadFiles()
			.then((f) => (docs = f.slice(0, 6)))
			.catch(() => {});
	});

	// League news: only shown when there is some.
	let news = $state<Post[]>([]);
	$effect(() => {
		loadNews()
			.then((p) => (news = p.slice(0, 3)))
			.catch(() => {});
	});

	const guestLinks = [
		{ label: 'Schedule and scores', note: 'Every game across the league', href: '/schedule', action: 'See games' },
		{ label: 'Tryouts, camps and clinics', note: 'Train with league coaches', href: '/events', action: 'See events' },
		{ label: 'Shop', note: 'Jerseys, shirts and gear', href: '/shop', action: 'Shop gear' },
		{ label: 'Tickets', note: 'Get in the door on game night', href: '/tickets', action: 'Buy tickets' },
		{ label: 'Donate', note: 'Help keep the league running', href: '/donate', action: 'Donate' },
		{ label: 'Gallery', note: 'Photos from every team', href: '/photos', action: 'See photos' }
	];
</script>

<svelte:head>
	<title>Liberty Basketball Association</title>
	<meta
		name="description"
		content="The Liberty Basketball Association: adult basketball. Sign up for the season, follow every game and back your team."
	/>
</svelte:head>

<div class="hero-row">
<section class={['board', 'glass', 'glass-hero', signedIn && 'compact']} aria-labelledby="league-name">
	<h1 id="league-name">
		{#if brand.logo}
			<Logo size="hero" />
		{:else}
			<Logo size="hero" decorative />
			<span class="full">{brand.name}</span>
		{/if}
	</h1>
	{#if signedIn}
		<div class="signed-in">
			<a class="btn btn-gold" href="/profile">My profile</a>
			<button type="button" class="btn btn-quiet" onclick={leave} disabled={leaving}>{leaving ? 'Logging out…' : 'Log out'}</button>
		</div>
	{:else}
		<p class="lede">Adult basketball. Sign up for the season, follow every game and back your team.</p>

		<div class="doors">
			<a class="btn btn-action" href="/login">Player log-in</a>
			<a class="btn btn-gold" href="#explore">Continue as guest</a>
		</div>
		<p class="new">New to the league? <a class="hit-slop" href="/signup">Create a player account</a></p>
	{/if}
</section>
	<Socials />
</div>

<!-- Tablets and computers: the season sign-up call to action -->
<a class="register-band" href="/signup">
	<span class="band-title">Play in the LBA this season</span>
	<span class="band-action">Register</span>
</a>

<section id="explore" class="explore" aria-label="League">
	{#if mine}
		<div class="my-game">
			{#key mine.id}<MyNextGame game={mine} />{/key}
		</div>
	{/if}
	<NextGame {game} {loading} />
	<TeamList {teams} {loading} />

	{#if news.length}
		<section class="news-panel glass" aria-labelledby="news-title">
			<h2 id="news-title">League news</h2>
			<News posts={news} tagLeague={false} />
		</section>
	{/if}

	{#if docs.length}
		<section class="news-panel glass" aria-labelledby="docs-title">
			<h2 id="docs-title">League documents</h2>
			<Files files={docs} />
		</section>
	{/if}

	<nav class="guest" aria-label="For fans and guests">
		{#each guestLinks as link (link.href)}
			<a class="gold-card tile" href={link.href}>
				<span class="tile-label">{link.label}</span>
				<span class="note clamp" style:--lines="2" title={link.note}>{link.note}</span>
				<span class="chip-action" aria-hidden="true">{link.action}</span>
			</a>
		{/each}
	</nav>
</section>

<!-- Phones: the main call to action stays in reach of the thumb -->
<div class="sticky-cta">
	<a class="btn btn-action" href="/signup">Register for the season</a>
</div>

<style>
	/* The scoreboard: the one bold element on the page (stays black: the "60") */
	/* The LBA box with the Socials box to its right (below it on phones). */
	.hero-row {
		margin: var(--space-6) auto var(--space-7);
		display: grid;
		gap: var(--space-4);
		justify-content: center;
		grid-template-columns: minmax(0, 44rem);
	}
	@media (min-width: 56rem) {
		.hero-row {
			margin-top: var(--space-7);
			grid-template-columns: minmax(0, 44rem) minmax(15rem, 20rem);
			align-items: stretch;
		}
		.hero-row:has(.compact) {
			grid-template-columns: minmax(0, 26rem) minmax(15rem, 20rem);
		}
	}
	.board {
		margin: 0;
		max-width: 44rem;
		text-align: center;
		padding: var(--space-6) var(--space-5);
		border-radius: var(--radius-panel);
	}
	@media (min-width: 48rem) {
		.board {
			padding: var(--space-7);
		}
	}
	/* Logged in: just the logo and one button, in a smaller box. */
	.board.compact {
		max-width: 26rem;
		padding: var(--space-5);
	}
	@media (min-width: 48rem) {
		.board.compact {
			padding: var(--space-5) var(--space-6);
		}
	}
	.signed-in {
		margin-top: var(--space-4);
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: var(--space-2);
	}
	.signed-in .btn {
		min-width: 10rem;
	}
	h1 {
		display: grid;
		gap: var(--space-2);
	}
	.full {
		font-size: var(--step-2);
		font-weight: 700;
		font-stretch: 110%;
		color: var(--chalk);
	}
	.lede {
		margin: var(--space-5) auto var(--space-6);
		max-width: 34ch;
		color: var(--muted);
		font-size: var(--step-0);
	}
	.doors {
		display: grid;
		gap: var(--space-3);
		max-width: 26rem;
		margin: 0 auto;
	}
	@media (min-width: 34rem) {
		.doors {
			grid-template-columns: 1fr 1fr;
			gap: var(--space-4);
		}
	}
	.new {
		margin-top: var(--space-5);
		color: var(--muted);
		font-size: var(--step--1);
	}
	.new a {
		color: var(--gold);
		font-weight: 600;
	}

	.explore {
		display: grid;
		gap: var(--card-gap);
		scroll-margin-top: var(--space-4);
	}
	@media (min-width: 48rem) {
		.explore {
			grid-template-columns: 3fr 2fr;
		}
		.guest,
		.news-panel,
		.my-game {
			grid-column: 1 / -1;
		}
	}
	.news-panel {
		padding: var(--space-3);
	}
	.news-panel h2 {
		margin: 0 0 var(--space-2);
		color: var(--gold);
	}
	/* Even rows: 2 x 2 on phones and tablets, 4 across on big screens */
	.guest {
		display: grid;
		gap: var(--card-gap);
		grid-template-columns: repeat(2, 1fr);
	}
	@media (min-width: 64rem) {
		.guest {
			grid-template-columns: repeat(3, 1fr);
		}
	}
	.tile {
		display: grid;
		gap: var(--space-2);
		align-content: start;
		text-decoration: none;
		transition: filter 120ms ease;
	}
	.tile:hover {
		filter: brightness(1.06);
	}
	.tile-label {
		font-weight: 800;
		font-size: var(--step-1);
	}
	.note {
		color: var(--ink-soft);
		font-size: var(--step--1);
	}
	.tile .chip-action {
		margin-top: auto; /* actions line up along the bottom of every box */
	}
	.tile {
		grid-template-rows: auto 1fr auto;
	}

	/* Red sign-up band (tablet and up) */
	.register-band {
		display: none;
	}
	@media (min-width: 48rem) {
		.register-band {
			display: flex;
			align-items: center;
			justify-content: space-between;
			gap: var(--space-5);
			margin: 0 0 var(--space-7);
			padding: var(--space-6) var(--space-6);
			border-radius: var(--radius-panel);
			/* same red glass as the buttons, a touch deeper for a big surface */
			background:
				linear-gradient(180deg, rgb(255 255 255 / 0.12) 0%, rgb(255 255 255 / 0.03) 48%, transparent 50%),
				linear-gradient(180deg, #9a0a0b 0%, #7a0606 55%, #5e0303 100%);
			border: 1px solid rgb(255 120 110 / 0.3);
			color: #fff;
			text-decoration: none;
			box-shadow:
				inset 0 1px 0 rgb(255 200 190 / 0.3),
				inset 0 -3px 8px rgb(30 0 0 / 0.45),
				0 10px 28px rgb(0 0 0 / 0.5);
			transition: filter 120ms ease;
		}
		.register-band:hover {
			filter: brightness(1.08);
		}
		.band-title {
			font-size: var(--step-3);
			font-weight: 800;
			font-stretch: 110%;
			line-height: 1.1;
			text-wrap: balance;
		}
		.band-action {
			flex: none;
			display: inline-flex;
			align-items: center;
			min-height: 52px;
			padding: 0 var(--space-6);
			border-radius: var(--radius-btn);
			border: 1px solid rgb(255 230 220 / 0.6);
			background: rgb(255 255 255 / 0.08);
			box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.25);
			font-weight: 800;
			font-size: var(--step-1);
		}
	}
	@supports (corner-shape: squircle) {
		.register-band,
		.band-action {
			corner-shape: squircle;
		}
	}

	/* Sticky call to action on phones */
	.sticky-cta {
		position: fixed;
		inset: auto 0 0 0;
		z-index: 5;
		padding: var(--space-3) calc(var(--space-4) + var(--safe-right)) calc(var(--space-3) + var(--safe-bottom))
			calc(var(--space-4) + var(--safe-left));
		background: linear-gradient(to top, rgb(10 10 10 / 0.96) 60%, rgb(10 10 10 / 0));
	}
	.sticky-cta .btn {
		width: 100%;
	}
	/* leave room so the bar never covers the end of the page */
	:global(body:has(.sticky-cta)) {
		padding-bottom: calc(5rem + var(--safe-bottom));
	}
	@media (min-width: 48rem) {
		.sticky-cta {
			display: none;
		}
		:global(body:has(.sticky-cta)) {
			padding-bottom: 0;
		}
	}
</style>

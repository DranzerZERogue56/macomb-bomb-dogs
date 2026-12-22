<script lang="ts">
	import Logo from '#lib/Logo.svelte';
	import { brand } from '#lib/brand.ts';

	// Placeholder content until the backend (Phase 2) supplies real games and teams.
	const teams = [{ name: 'Macomb Bomb Dogs', href: '/teams/macomb-bomb-dogs' }];
	const guestLinks = [
		{ label: 'Schedule and scores', note: 'Every game across the league', href: '/schedule' },
		{ label: 'Shop', note: 'Jerseys, shirts and gear', href: '/shop' },
		{ label: 'Tickets', note: 'Get in the door on game night', href: '/tickets' },
		{ label: 'Donate', note: 'Help keep the league running', href: '/donate' }
	];
</script>

<svelte:head>
	<title>Liberty Basketball Association</title>
	<meta
		name="description"
		content="The Liberty Basketball Association: adult basketball. Sign up for the season, follow every game and back your team."
	/>
</svelte:head>

<section class="board glass glass-hero" aria-labelledby="league-name">
	<h1 id="league-name">
		{#if brand.logo}
			<Logo size="hero" />
		{:else}
			<Logo size="hero" decorative />
			<span class="full">{brand.name}</span>
		{/if}
	</h1>
	<p class="lede">Adult basketball. Sign up for the season, follow every game and back your team.</p>

	<div class="doors">
		<a class="btn btn-action" href="/login">Player log-in</a>
		<a class="btn btn-quiet" href="#explore">Continue as guest</a>
	</div>
	<p class="new">New to the league? <a href="/signup">Create a player account</a></p>
</section>

<section id="explore" class="explore" aria-labelledby="next-game">
	<article class="panel glass game">
		<h2 id="next-game">Next game</h2>
		<div class="matchup">
			<span class="side">
				<span class="team-name">Bomb Dogs</span>
				<span class="score" aria-hidden="true">–</span>
			</span>
			<span class="vs" aria-hidden="true">vs</span>
			<span class="side">
				<span class="team-name">To be announced</span>
				<span class="score" aria-hidden="true">–</span>
			</span>
		</div>
		<p class="when">The season schedule is posted here once it's set.</p>
	</article>

	<article class="panel glass">
		<h2>Teams</h2>
		<ul class="teams">
			{#each teams as team (team.href)}
				<li><a href={team.href}>{team.name}</a></li>
			{/each}
		</ul>
		<p class="muted">More teams join as the league grows.</p>
	</article>

	<nav class="guest" aria-label="For fans and guests">
		{#each guestLinks as link (link.href)}
			<a class="panel glass tile" href={link.href}>
				<span class="tile-label">{link.label}</span>
				<span class="muted">{link.note}</span>
			</a>
		{/each}
	</nav>
</section>

<style>
	/* The scoreboard: the one bold element on the page */
	.board {
		margin: clamp(1.5rem, 8vh, 5rem) auto 3rem;
		max-width: 44rem;
		text-align: center;
		padding: clamp(1.75rem, 5vw, 3rem) clamp(1.25rem, 5vw, 3rem);
		border-radius: var(--radius-panel);
	}
	h1 {
		display: grid;
		gap: 0.5rem;
	}
	.full {
		font-size: clamp(1.125rem, 4.2vw, 1.625rem);
		font-weight: 700;
		font-stretch: 110%;
		color: var(--chalk);
	}
	.lede {
		margin: 1.25rem auto 2rem;
		max-width: 34ch;
		color: var(--muted);
		font-size: 1.0625rem;
	}
	.doors {
		display: grid;
		gap: 0.75rem;
		max-width: 26rem;
		margin: 0 auto;
	}
	@media (min-width: 34rem) {
		.doors {
			grid-template-columns: 1fr 1fr;
		}
	}
	.new {
		margin-top: 1.25rem;
		color: var(--muted);
		font-size: 0.9375rem;
	}
	.new a {
		color: var(--gold);
		font-weight: 600;
	}

	/* Everything below the scoreboard stays quiet */
	.explore {
		display: grid;
		gap: 1rem;
		scroll-margin-top: 1rem;
	}
	@media (min-width: 48rem) {
		.explore {
			grid-template-columns: 3fr 2fr;
		}
		.guest {
			grid-column: 1 / -1;
		}
	}
	.panel {
		border-radius: 14px;
		padding: 1.25rem 1.25rem 1.375rem;
	}
	h2 {
		font-size: 1.25rem;
		font-stretch: 110%;
		margin-bottom: 1rem;
	}
	.matchup {
		display: grid;
		grid-template-columns: 1fr auto 1fr;
		align-items: center;
		gap: 0.75rem;
		text-align: center;
	}
	.side {
		display: grid;
		gap: 0.25rem;
	}
	.team-name {
		font-weight: 700;
	}
	.score {
		font-size: 2.75rem;
		font-weight: 800;
		font-stretch: 125%;
		font-variant-numeric: tabular-nums;
		color: var(--gold);
	}
	.vs {
		color: var(--muted);
	}
	.when {
		margin-top: 1rem;
		color: var(--muted);
		text-align: center;
	}
	.teams {
		list-style: none;
		margin: 0 0 0.75rem;
		padding: 0;
	}
	.teams a {
		display: flex;
		align-items: center;
		min-height: 48px;
		padding-left: 0.875rem;
		border-left: 4px solid var(--team);
		font-weight: 700;
		font-size: 1.125rem;
		text-decoration: none;
	}
	.teams a:hover {
		color: var(--gold);
	}
	.muted {
		color: var(--muted);
		font-size: 0.9375rem;
	}
	.guest {
		display: grid;
		gap: 0.75rem;
	}
	/* Even rows: 2 x 2 on tablets, 4 across on big screens */
	@media (min-width: 34rem) {
		.guest {
			grid-template-columns: repeat(2, 1fr);
		}
	}
	@media (min-width: 64rem) {
		.guest {
			grid-template-columns: repeat(4, 1fr);
		}
	}
	.tile {
		display: grid;
		gap: 0.25rem;
		text-decoration: none;
		transition: border-color 120ms ease;
	}
	.tile:hover {
		border-color: var(--gold);
		background: linear-gradient(160deg, rgb(60 46 24 / 0.5), rgb(12 9 6 / 0.55));
	}
	.tile-label {
		color: var(--gold);
		font-weight: 700;
		font-size: 1.0625rem;
	}
</style>

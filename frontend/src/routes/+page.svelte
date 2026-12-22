<script lang="ts">
	import Logo from '#lib/Logo.svelte';
	import { brand } from '#lib/brand.ts';
	import NextGame from '#lib/NextGame.svelte';
	import TeamList from '#lib/TeamList.svelte';

	// Placeholder content until the backend (Phase 2) supplies real games and teams.
	// Then: show <NextGame loading /> / <TeamList loading /> until the data arrives.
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
	<p class="new">New to the league? <a class="hit-slop" href="/signup">Create a player account</a></p>
</section>

<section id="explore" class="explore" aria-label="League">
	<NextGame />
	<TeamList {teams} />

	<nav class="guest" aria-label="For fans and guests">
		{#each guestLinks as link (link.href)}
			<a class="panel glass tile" href={link.href}>
				<span class="tile-label">{link.label}</span>
				<span class="muted clamp" style:--lines="2" title={link.note}>{link.note}</span>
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
		font-size: var(--step--1);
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
	.muted {
		color: var(--muted);
		font-size: var(--step--1);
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
		font-size: var(--step-1);
	}
</style>

<!--
	"Next game" card. While loading, shows a skeleton the same size and shape,
	so nothing jumps when the real game arrives. When there's a game, tapping
	anywhere on the card opens it (the "Game page" link stretches over the card;
	"Get tickets" sits on top and still goes to tickets).
-->
<script module lang="ts">
	export type Game = { home: string; away: string; homeScore?: number; awayScore?: number; when?: string; href?: string };
</script>

<script lang="ts">
	let { game = null, loading = false }: { game?: Game | null; loading?: boolean } = $props();
</script>

<article class={['gold-card', 'game', !loading && game?.href && 'opens']} aria-labelledby="next-game" aria-busy={loading}>
	<h2 id="next-game">Next game</h2>

	{#if loading}
		<div class="matchup" aria-hidden="true">
			<span class="side">
				<span class="skeleton" style:width="70%" style:height="1.1rem"></span>
				<span class="skeleton score-block"></span>
			</span>
			<span class="vs">vs</span>
			<span class="side">
				<span class="skeleton" style:width="80%" style:height="1.1rem"></span>
				<span class="skeleton score-block"></span>
			</span>
		</div>
		<span class="skeleton when-block" aria-hidden="true"></span>
		<span class="visually-hidden">Loading the next game</span>
	{:else}
		<div class="matchup">
			<span class="side">
				<span class="team-name clamp" style:--lines="2" title={game?.home ?? 'Bomb Dogs'}
					>{game?.home ?? 'Bomb Dogs'}</span
				>
				<span class="score tabular" aria-hidden={game?.homeScore == null}
					>{game?.homeScore ?? '–'}</span
				>
			</span>
			<span class="vs" aria-hidden="true">vs</span>
			<span class="side">
				<span class="team-name clamp" style:--lines="2" title={game?.away ?? 'To be announced'}
					>{game?.away ?? 'To be announced'}</span
				>
				<span class="score tabular" aria-hidden={game?.awayScore == null}
					>{game?.awayScore ?? '–'}</span
				>
			</span>
		</div>
		<p class="when">{game?.when ?? 'The season schedule is posted here once it’s set.'}</p>
		<div class="ctas">
			<a class="chip-action cta" href="/tickets">Get tickets</a>
			{#if game?.href}<a class="game-link" href={game.href}>{game.when === 'Live now' ? 'Live score' : 'Game page'}</a>{/if}
		</div>
	{/if}
</article>

<style>
	.game {
		display: grid;
		gap: var(--space-4);
		position: relative;
	}
	.opens {
		cursor: pointer;
		transition: transform 120ms ease-out;
	}
	.opens:active {
		transform: scale(0.99);
	}
	@media (prefers-reduced-motion: reduce) {
		.opens:active {
			transform: none;
		}
	}
	/* The whole card is the game link's tap area. */
	.game-link::after {
		content: '';
		position: absolute;
		inset: 0;
		border-radius: inherit;
	}
	.cta {
		position: relative;
		z-index: 1;
	}
	h2 {
		font-size: var(--step-1);
		font-stretch: 110%;
	}
	.matchup {
		display: grid;
		grid-template-columns: 1fr auto 1fr;
		align-items: center;
		gap: var(--space-3);
		text-align: center;
	}
	.side {
		display: grid;
		gap: var(--space-2);
		justify-items: center;
	}
	.team-name {
		font-weight: 700;
	}
	.score {
		font-size: 2.75rem;
		line-height: 1;
		font-weight: 800;
		font-stretch: 125%;
		color: var(--ink);
	}
	.score-block {
		width: 3rem;
		height: 2.75rem;
	}
	.vs {
		color: var(--ink-soft);
	}
	.when {
		color: var(--ink-soft);
		text-align: center;
	}
	.when-block {
		width: 70%;
		height: 1rem;
		margin-inline: auto;
	}
	.ctas {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-3);
		align-items: center;
		justify-content: center;
	}
	.game-link {
		color: var(--ink);
		font-weight: 700;
		text-underline-offset: 3px;
		min-height: 44px;
		display: inline-flex;
		align-items: center;
	}
</style>

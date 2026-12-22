<!--
	"Next game" card. While loading, shows a skeleton the same size and shape,
	so nothing jumps when the real game arrives.
-->
<script module lang="ts">
	export type Game = { home: string; away: string; homeScore?: number; awayScore?: number; when?: string };
</script>

<script lang="ts">
	let { game = null, loading = false }: { game?: Game | null; loading?: boolean } = $props();
</script>

<article class="panel glass game" aria-labelledby="next-game" aria-busy={loading}>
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
	{/if}
</article>

<style>
	.panel {
		border-radius: 14px;
		padding: 1.25rem 1.25rem 1.375rem;
	}
	h2 {
		font-size: var(--step-1);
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
		gap: 0.5rem;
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
		color: var(--gold);
	}
	.score-block {
		width: 3rem;
		height: 2.75rem;
	}
	.vs {
		color: var(--muted);
	}
	.when {
		margin-top: 1rem;
		color: var(--muted);
		text-align: center;
	}
	.when-block {
		width: 70%;
		height: 1rem;
		margin: 1.25rem auto 0.25rem;
	}
</style>

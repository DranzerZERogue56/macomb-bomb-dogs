<!--
	Teams card. Long team names are capped at 2 lines (full name on hover/long-press).
	While loading, shows skeleton rows the same size as real ones.
-->
<script module lang="ts">
	export type Team = { name: string; href: string; colour?: string };
</script>

<script lang="ts">
	let { teams = [], loading = false }: { teams?: Team[]; loading?: boolean } = $props();
</script>

<article class="panel glass" aria-labelledby="teams-title" aria-busy={loading}>
	<h2 id="teams-title">Teams</h2>
	{#if loading}
		<ul class="teams" aria-hidden="true">
			{#each [60, 45] as w, i (i)}
				<li class="row"><span class="skeleton" style:width="{w}%" style:height="1.2rem"></span></li>
			{/each}
		</ul>
		<span class="visually-hidden">Loading teams</span>
	{:else}
		<ul class="teams">
			{#each teams as team (team.href)}
				<li>
					<a href={team.href} style:--team={team.colour}>
						<span class="clamp" style:--lines="2" title={team.name}>{team.name}</span>
					</a>
				</li>
			{/each}
		</ul>
		<p class="muted">More teams join as the league grows.</p>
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
	.teams {
		list-style: none;
		margin: 0 0 0.75rem;
		padding: 0;
	}
	.teams a,
	.row {
		display: flex;
		align-items: center;
		min-height: 48px;
		padding-left: 0.875rem;
		border-left: 4px solid var(--team);
		font-weight: 700;
		font-size: var(--step-1);
		text-decoration: none;
	}
	.row {
		border-left-color: rgb(220 160 78 / 0.25);
	}
	.teams a:hover {
		color: var(--gold);
	}
	.muted {
		color: var(--muted);
		font-size: var(--step--1);
	}
</style>

<!--
	Teams card. Long team names are capped at 2 lines (full name on hover/long-press).
	While loading, shows skeleton rows the same size as real ones.
-->
<script module lang="ts">
	export type Team = { name: string; href: string; colour?: string; logo?: string };
</script>

<script lang="ts">
	let { teams = [], loading = false }: { teams?: Team[]; loading?: boolean } = $props();
</script>

<article class="gold-card teams-card" aria-labelledby="teams-title" aria-busy={loading}>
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
					<a href={team.href} style:--team={team.colour ?? 'var(--ink)'}>
						{#if team.logo}
							<img class="logo" src={team.logo} alt="" width="48" height="48" loading="lazy" decoding="async" />
						{/if}
						<span class="clamp" style:--lines="2" title={team.name}>{team.name}</span>
					</a>
				</li>
			{/each}
		</ul>
		<p class="muted">More teams join as the league grows. <a href="/teams">See the standings</a>.</p>
		<a class="chip-action cta" href="/signup">Join a team</a>
	{/if}
</article>

<style>
	.teams-card {
		display: grid;
		gap: var(--space-4);
		align-content: start;
	}
	h2 {
		font-size: var(--step-1);
		font-stretch: 110%;
	}
	.teams {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: var(--space-2);
	}
	.teams a,
	.row {
		display: flex;
		align-items: center;
		min-height: 48px;
		padding-left: var(--space-4);
		border-left: 4px solid var(--team, var(--ink));
		font-weight: 700;
		font-size: var(--step-1);
		text-decoration: none;
	}
	.teams a {
		gap: var(--space-3);
	}
	.logo {
		flex: none;
		width: 48px;
		height: 48px;
		border-radius: 10px;
		box-shadow: 0 0 0 1px rgb(10 10 10 / 0.35);
	}
	.row {
		border-left-color: rgb(10 10 10 / 0.25);
	}
	.teams a:hover {
		text-decoration: underline;
	}
	.cta {
		justify-self: start;
	}
	.muted {
		color: var(--ink-soft);
		font-size: var(--step--1);
	}
</style>

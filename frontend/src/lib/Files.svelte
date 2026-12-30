<script lang="ts">
	// A list of PDF documents to download.
	import { API_URL } from '#lib/api.ts';
	import { fileSize, type Doc } from '#lib/files.ts';

	let { files, showTeam = false }: { files: Doc[]; showTeam?: boolean } = $props();
</script>

<ul class="docs">
	{#each files as f (f.id)}
		<li>
			<a href="{API_URL}{f.url}" download>{f.title}</a>
			<span class="meta">PDF, {fileSize(f.bytes)}{showTeam ? `, ${f.team_name ?? 'League'}` : ''}</span>
		</li>
	{/each}
</ul>

<style>
	.docs {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: var(--space-2);
	}
	li {
		display: grid;
		gap: 2px;
	}
	a {
		font-weight: 700;
		min-height: 44px;
		display: flex;
		align-items: center;
	}
	.meta {
		font-size: var(--step--1);
		color: var(--muted);
	}
</style>

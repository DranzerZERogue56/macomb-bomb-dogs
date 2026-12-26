<script lang="ts">
	// Gallery videos: short clips from every team, newest first (design §13m).
	// Game film has its own page.
	import GalleryTabs from '#lib/GalleryTabs.svelte';
	import YouTube from '#lib/YouTube.svelte';
	import { teamHref } from '#lib/games.ts';
	import { logoFor } from '#lib/teams.ts';
	import { loadVideos, type Video } from '#lib/videos.ts';
	import { onMount } from 'svelte';

	let videos = $state<Video[] | null>(null);
	let failed = $state(false);
	let team = $state('all');

	let clips = $derived((videos ?? []).filter((v) => v.kind === 'clip'));
	let teams = $derived([...new Map(clips.map((v) => [v.team_slug, v.team_name])).entries()].sort((a, b) => a[1].localeCompare(b[1])));
	let shown = $derived(clips.filter((v) => team === 'all' || v.team_slug === team));

	onMount(async () => {
		try {
			videos = await loadVideos();
		} catch {
			failed = true;
		}
	});
</script>

<svelte:head>
	<title>Videos | LBA</title>
	<meta name="description" content="Highlights and clips from Liberty Basketball Association teams." />
</svelte:head>

<section class="page">
	<header>
		<h1>Gallery</h1>
		<p class="sub">Highlights and clips from every team, newest first.</p>
	</header>
	<GalleryTabs current="videos" />

	{#if failed}
		<p class="notice bad" role="alert">We couldn’t load the videos. Please try again in a moment.</p>
	{:else if !videos}
		<div class="skeleton" style="height: 16rem" aria-busy="true"></div>
		<span class="visually-hidden">Loading videos</span>
	{:else if !clips.length}
		<div class="empty glass">
			<h2>No videos yet</h2>
			<p class="sub">Clips show up here as soon as a coach adds them. Full games are under <a href="/film">Game film</a>.</p>
		</div>
	{:else}
		{#if teams.length > 1}
			<div class="chips" role="group" aria-label="Show videos from">
				<button type="button" aria-pressed={team === 'all'} onclick={() => (team = 'all')}>All teams</button>
				{#each teams as [slug, name] (slug)}
					<button type="button" aria-pressed={team === slug} onclick={() => (team = slug)}>
						{#if logoFor(slug)}<img src={logoFor(slug)} alt="" width="24" height="24" />{/if}{name}
					</button>
				{/each}
			</div>
		{/if}
		<ul class="grid">
			{#each shown as v (v.id)}
				<li>
					<YouTube id={v.youtube_id} title={v.title} />
					<strong>{v.title}</strong>
					<a href={teamHref(v.team_slug)}>{v.team_name}</a>
				</li>
			{/each}
		</ul>
	{/if}
</section>

<style>
	.page {
		margin-top: var(--space-6);
		display: grid;
		gap: var(--space-4);
	}
	header {
		display: grid;
		gap: var(--space-1);
	}
	h1 {
		font-size: var(--step-3);
		color: var(--gold);
	}
	h2 {
		font-size: var(--step-2);
		color: var(--gold);
	}
	.sub {
		color: var(--muted);
		font-size: var(--step--1);
	}
	.sub a {
		color: var(--gold);
	}
	.empty {
		border-radius: var(--radius-panel);
		padding: var(--card-pad);
		display: grid;
		gap: var(--space-1);
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1);
	}
	.chips button {
		display: inline-flex;
		align-items: center;
		gap: var(--space-1);
		min-height: 44px;
		padding: 0 var(--space-3);
		border-radius: 999px;
		border: 1px solid var(--line);
		background: transparent;
		color: var(--chalk);
		font: inherit;
		font-weight: 600;
		cursor: pointer;
	}
	.chips img {
		border-radius: 50%;
	}
	.chips button[aria-pressed='true'] {
		background: var(--gold);
		border-color: var(--gold);
		color: #000;
	}
	.grid {
		list-style: none;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 20rem), 1fr));
		gap: var(--space-4);
	}
	.grid li {
		display: grid;
		gap: var(--space-1);
		align-content: start;
	}
	.grid a {
		color: var(--gold);
		font-size: var(--step--1);
		font-weight: 700;
	}
</style>

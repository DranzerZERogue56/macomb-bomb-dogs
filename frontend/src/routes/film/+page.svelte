<script lang="ts">
	// Game film: full videos of games already played, newest game first
	// (design §13m). A game shows up here once a coach adds its video.
	import GalleryTabs from '#lib/GalleryTabs.svelte';
	import YouTube from '#lib/YouTube.svelte';
	import { dayOf, gameHref } from '#lib/games.ts';
	import { loadVideos, type Video } from '#lib/videos.ts';
	import { onMount } from 'svelte';

	type FilmGame = { id: string; home: string; away: string; home_score: number | null; away_score: number | null; starts_at: string; videos: Video[] };

	let videos = $state<Video[] | null>(null);
	let failed = $state(false);

	let games = $derived.by(() => {
		const by = new Map<string, FilmGame>();
		for (const v of videos ?? []) {
			if (v.kind !== 'game_film' || !v.game_id || !v.game_starts_at) continue;
			const g = by.get(v.game_id) ?? {
				id: v.game_id,
				home: v.home_team ?? '',
				away: v.away_team ?? 'TBA',
				home_score: v.home_score,
				away_score: v.away_score,
				starts_at: v.game_starts_at,
				videos: []
			};
			g.videos.push(v);
			by.set(v.game_id, g);
		}
		return [...by.values()].sort((a, b) => b.starts_at.localeCompare(a.starts_at));
	});

	onMount(async () => {
		try {
			videos = await loadVideos();
		} catch {
			failed = true;
		}
	});
</script>

<svelte:head>
	<title>Game film | LBA</title>
	<meta name="description" content="Full game videos from Liberty Basketball Association games already played." />
</svelte:head>

<section class="page">
	<header>
		<h1>Gallery</h1>
		<p class="sub">Full videos of games already played, newest first.</p>
	</header>
	<GalleryTabs current="film" />

	{#if failed}
		<p class="notice bad" role="alert">We couldn’t load the game film. Please try again in a moment.</p>
	{:else if !videos}
		<div class="skeleton" style="height: 16rem" aria-busy="true"></div>
		<span class="visually-hidden">Loading game film</span>
	{:else if !games.length}
		<div class="empty glass">
			<h2>No game film yet</h2>
			<p class="sub">A game shows up here once a coach adds its video.</p>
		</div>
	{:else}
		<ol class="games">
			{#each games as g (g.id)}
				<li class="glass">
					<div class="head">
						<h2><a href={gameHref(g.id)}>{g.home} {g.home_score ?? 0}, {g.away} {g.away_score ?? 0}</a></h2>
						<span class="sub">{dayOf(g.starts_at)}. Final</span>
					</div>
					<ul class="vids">
						{#each g.videos as v (v.id)}
							<li>
								<YouTube id={v.youtube_id} title={v.title} />
								<span><strong>{v.title}</strong> <span class="sub">from the {v.team_name}</span></span>
							</li>
						{/each}
					</ul>
				</li>
			{/each}
		</ol>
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
		font-size: var(--step-1);
		color: var(--gold);
	}
	h2 a {
		color: inherit;
		text-decoration: none;
	}
	h2 a:hover {
		text-decoration: underline;
	}
	.sub {
		color: var(--muted);
		font-size: var(--step--1);
	}
	.empty {
		border-radius: var(--radius-panel);
		padding: var(--card-pad);
		display: grid;
		gap: var(--space-1);
	}
	.games {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-4);
	}
	.games > li {
		border-radius: var(--radius-panel);
		padding: var(--card-pad);
		display: grid;
		gap: var(--space-3);
	}
	.head {
		display: grid;
		gap: var(--space-1);
	}
	.vids {
		list-style: none;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 20rem), 1fr));
		gap: var(--space-3);
	}
	.vids li {
		display: grid;
		gap: var(--space-1);
	}
</style>

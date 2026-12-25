<script lang="ts">
	// Gallery: every team's photos, newest first (design §13j). Tap a photo to
	// see it large; the team chips narrow the grid to one team.
	import { API_URL } from '#lib/api.ts';
	import { api } from '#lib/http.ts';
	import { teamHref } from '#lib/games.ts';
	import { logoFor } from '#lib/teams.ts';
	import GalleryTabs from '#lib/GalleryTabs.svelte';
	import { onMount } from 'svelte';

	type Photo = { id: string; url: string; width: number; height: number; alt_text: string; team_slug: string; team_name: string; created_at: string };

	let photos = $state<Photo[] | null>(null);
	let failed = $state(false);
	let team = $state('all');
	let open = $state<Photo | null>(null);
	let dialog: HTMLDialogElement | undefined = $state();

	let teams = $derived([...new Map((photos ?? []).map((p) => [p.team_slug, p.team_name])).entries()].sort((a, b) => a[1].localeCompare(b[1])));
	let shown = $derived((photos ?? []).filter((p) => team === 'all' || p.team_slug === team));

	onMount(async () => {
		try {
			photos = (await api<{ photos: Photo[] }>('GET', '/api/v1/photos')).photos;
		} catch {
			failed = true;
		}
	});

	function show(p: Photo) {
		open = p;
		dialog?.showModal();
	}
	function step(by: number) {
		if (!open) return;
		const i = shown.findIndex((p) => p.id === open?.id);
		const next = shown[(i + by + shown.length) % shown.length];
		if (next) open = next;
	}
	function keys(e: KeyboardEvent) {
		if (e.key === 'ArrowRight') step(1);
		if (e.key === 'ArrowLeft') step(-1);
	}
</script>

<svelte:head>
	<title>Gallery | LBA</title>
	<meta name="description" content="Photos from Liberty Basketball Association teams and games." />
</svelte:head>

<section class="page">
	<header>
		<h1>Gallery</h1>
		<p class="sub">Photos from every team, newest first.</p>
	</header>
	<GalleryTabs current="photos" />

	{#if failed}
		<p class="notice bad" role="alert">We couldn’t load the photos. Please try again in a moment.</p>
	{:else if !photos}
		<div class="skeleton" style="height: 20rem" aria-busy="true"></div>
		<span class="visually-hidden">Loading photos</span>
	{:else if !photos.length}
		<div class="empty glass">
			<h2>No photos yet</h2>
			<p class="sub">Team photos show up here as soon as a team admin adds them.</p>
		</div>
	{:else}
		{#if teams.length > 1}
			<div class="chips" role="group" aria-label="Show photos from">
				<button type="button" aria-pressed={team === 'all'} onclick={() => (team = 'all')}>All teams</button>
				{#each teams as [slug, name] (slug)}
					<button type="button" aria-pressed={team === slug} onclick={() => (team = slug)}>
						{#if logoFor(slug)}<img src={logoFor(slug)} alt="" width="24" height="24" />{/if}{name}
					</button>
				{/each}
			</div>
		{/if}
		<ul class="grid">
			{#each shown as p (p.id)}
				<li>
					<button type="button" class="thumb" onclick={() => show(p)} aria-label="Open photo: {p.alt_text}">
						<img src="{API_URL}{p.url}" alt="" width={p.width} height={p.height} loading="lazy" decoding="async" />
					</button>
				</li>
			{/each}
		</ul>
	{/if}
</section>

<dialog bind:this={dialog} onclose={() => (open = null)} onkeydown={keys} aria-label="Photo">
	{#if open}
		<figure>
			<img src="{API_URL}{open.url}" alt={open.alt_text} width={open.width} height={open.height} />
			<figcaption>
				<span>{open.alt_text}</span>
				<a href={teamHref(open.team_slug)}>{open.team_name}</a>
			</figcaption>
		</figure>
		<div class="bar">
			{#if shown.length > 1}
				<button type="button" class="btn" onclick={() => step(-1)}>Previous</button>
				<button type="button" class="btn" onclick={() => step(1)}>Next</button>
			{/if}
			<button type="button" class="btn btn-gold" onclick={() => dialog?.close()}>Close</button>
		</div>
	{/if}
</dialog>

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
		grid-template-columns: repeat(auto-fill, minmax(min(46%, 14rem), 1fr));
		gap: var(--space-2);
	}
	.thumb {
		display: block;
		width: 100%;
		aspect-ratio: 1;
		padding: 0;
		border: 0;
		border-radius: 12px;
		overflow: hidden;
		background: var(--line);
		cursor: zoom-in;
	}
	.thumb img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		transition: transform 0.2s ease-out;
	}
	.thumb:hover img,
	.thumb:focus-visible img {
		transform: scale(1.04);
	}
	.thumb:focus-visible {
		outline: 3px solid var(--gold);
		outline-offset: 2px;
	}
	dialog {
		max-width: min(96vw, 64rem);
		max-height: 96dvh;
		padding: var(--space-2);
		border: 1px solid var(--gold);
		border-radius: var(--radius-panel);
		background: #000;
		color: var(--chalk);
	}
	dialog::backdrop {
		background: rgb(0 0 0 / 0.85);
	}
	figure {
		margin: 0;
		display: grid;
		gap: var(--space-2);
	}
	figure img {
		max-width: 100%;
		max-height: 75dvh;
		width: auto;
		height: auto;
		margin: 0 auto;
		border-radius: 8px;
	}
	figcaption {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: var(--space-2);
		color: var(--muted);
	}
	figcaption a {
		color: var(--gold);
		font-weight: 700;
	}
	.bar {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: var(--space-1);
		margin-top: var(--space-2);
	}
	@media (prefers-reduced-motion: reduce) {
		.thumb img {
			transition: none;
		}
	}
</style>

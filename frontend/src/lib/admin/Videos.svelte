<script lang="ts">
	// Team videos (design §13m). Coaches paste a YouTube link for a clip, or for
	// the full video of a finished game (game film). Only the video's ID is kept.
	import { api, ApiError } from '#lib/http.ts';
	import YouTube from '#lib/YouTube.svelte';
	import { loadVideos, type Video } from '#lib/videos.ts';
	import { explain, when, type Overview } from './shared.svelte.ts';
	import { onMount, untrack } from 'svelte';

	let { overview }: { overview: Overview } = $props();

	type Game = { id: string; home_team_id: string; away_team_id: string | null; home_team: string; away_team: string | null; starts_at: string; status: string; home_score: number | null; away_score: number | null };

	let teamId = $state(untrack(() => overview.teams[0]?.id ?? ''));
	let all = $state<Video[]>([]);
	let games = $state<Game[]>([]);
	let form = $state({ link: '', title: '', kind: 'clip', game_id: '' });
	let busy = $state(false);
	let message = $state('');
	let error = $state<ApiError | null>(null);

	let videos = $derived(all.filter((v) => v.team_id === teamId));
	let finished = $derived(
		games.filter((g) => g.status === 'final' && (g.home_team_id === teamId || g.away_team_id === teamId)).sort((a, b) => b.starts_at.localeCompare(a.starts_at))
	);
	const gameName = (g: Game) => `${when(g.starts_at)}: ${g.home_team} ${g.home_score ?? 0}, ${g.away_team ?? 'TBA'} ${g.away_score ?? 0}`;

	async function load() {
		try {
			const [v, g] = await Promise.all([loadVideos(), api<{ games: Game[] }>('GET', '/api/v1/admin/games')]);
			all = v;
			games = g.games;
		} catch (e) {
			error = explain(e);
		}
	}
	onMount(load);

	async function add(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		message = '';
		busy = true;
		try {
			await api('POST', `/api/v1/admin/teams/${teamId}/videos`, {
				link: form.link,
				title: form.title,
				game_id: form.kind === 'game_film' ? form.game_id : null
			});
			message = form.kind === 'game_film' ? 'Game film added. It’s on the game’s page and under Game film in the gallery.' : 'Video added to the gallery.';
			form = { link: '', title: '', kind: form.kind, game_id: '' };
			await load();
		} catch (e) {
			error = explain(e);
		}
		busy = false;
	}

	async function remove(v: Video) {
		if (!confirm(`Take “${v.title}” off the site? The video stays on YouTube.`)) return;
		error = null;
		try {
			await api('DELETE', `/api/v1/admin/videos/${v.id}`);
			message = 'Video taken off the site.';
			await load();
		} catch (e) {
			error = explain(e);
		}
	}
</script>

<h2>Videos</h2>
<p class="sub">Paste a YouTube link. Clips show in the gallery under Videos. Game film is the video of a finished game; it shows on that game’s page and under Game film.</p>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
{#if error}<p class="notice bad" role="alert">{error.fields[0]?.message ?? error.message}</p>{/if}

{#if overview.teams.length > 1}
	<label class="field">Team
		<select bind:value={teamId}>
			{#each overview.teams as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
		</select>
	</label>
{/if}

<form class="add" onsubmit={add}>
	<h3>Add a video</h3>
	<div class="grid">
		<label class="field">YouTube link
			<input bind:value={form.link} required inputmode="url" autocomplete="off" placeholder="https://youtu.be/…" />
		</label>
		<label class="field">Title <input bind:value={form.title} required maxlength="120" placeholder="Fourth quarter comeback" /></label>
		<label class="field">What is it?
			<select bind:value={form.kind}>
				<option value="clip">A clip or highlight</option>
				<option value="game_film">Film of a finished game</option>
			</select>
		</label>
		{#if form.kind === 'game_film'}
			<label class="field">Which game?
				<select bind:value={form.game_id} required>
					<option value="" disabled>{finished.length ? 'Choose a game' : 'No finished games yet'}</option>
					{#each finished as g (g.id)}<option value={g.id}>{gameName(g)}</option>{/each}
				</select>
			</label>
		{/if}
	</div>
	<div class="form-actions"><button class="btn btn-action small" disabled={busy}>{busy ? 'Adding…' : 'Add video'}</button></div>
</form>

<h3>On the site ({videos.length})</h3>
{#if !videos.length}
	<p class="sub">No videos for this team yet.</p>
{:else}
	<ul class="vids">
		{#each videos as v (v.id)}
			<li>
				<YouTube id={v.youtube_id} title={v.title} />
				<strong>{v.title}</strong>
				<span class="sub">
					{v.kind === 'game_film' ? `Game film: ${v.home_team} ${v.home_score ?? 0}, ${v.away_team ?? 'TBA'} ${v.away_score ?? 0}` : 'Clip'}
				</span>
				<button class="btn btn-quiet small" onclick={() => remove(v)}>Take off the site</button>
			</li>
		{/each}
	</ul>
{/if}

<style>
	.vids {
		list-style: none;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 16rem), 1fr));
		gap: var(--space-3);
	}
	.vids li {
		display: grid;
		gap: var(--space-1);
		align-content: start;
		justify-items: start;
	}
	.vids li > :global(.yt) {
		justify-self: stretch;
	}
</style>

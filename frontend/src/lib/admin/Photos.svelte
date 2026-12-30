<script lang="ts">
	// Team photos. The server checks, shrinks and re-saves every photo, which
	// also removes hidden details like GPS location.
	import { API_URL } from '#lib/api.ts';
	import { api, ApiError } from '#lib/http.ts';
	import { explain, type Overview } from './shared.svelte.ts';
	import { waitForUpload } from './uploads.ts';
	import { untrack } from 'svelte';

	let { overview }: { overview: Overview } = $props();

	type Photo = { id: string; url: string; width: number; height: number; alt_text: string };
	let teamId = $state(untrack(() => overview.teams[0]?.id ?? ''));
	let team = $derived(overview.teams.find((t) => t.id === teamId));
	let photos = $state<Photo[]>([]);
	let file = $state<File | null>(null);
	let alt = $state('');
	// Optional: which game the photo is from (shows on that game's page too).
	type TeamGame = { id: string; home_team_id: string; away_team_id: string | null; home_team: string; away_team: string | null; starts_at: string; status: string };
	let allGames = $state<TeamGame[]>([]);
	let gameId = $state('');
	let teamGames = $derived(
		allGames
			.filter((g) => (g.home_team_id === teamId || g.away_team_id === teamId) && g.status !== 'scheduled' && g.status !== 'cancelled')
			.sort((a, b) => b.starts_at.localeCompare(a.starts_at))
			.slice(0, 30)
	);
	api<{ games: TeamGame[] }>('GET', '/api/v1/admin/games')
		.then((r) => (allGames = r.games))
		.catch(() => undefined);
	const gameLabel = (g: TeamGame) => `${new Date(g.starts_at).toLocaleDateString(undefined, { month: 'short', day: 'numeric' })}: ${g.home_team} vs ${g.away_team ?? 'TBA'}`;
	let busy = $state(false);
	let dragging = $state(false);
	let fileInput: HTMLInputElement | undefined = $state();
	// A small preview of the chosen photo, freed when it changes.
	let preview = $state('');
	$effect(() => {
		if (!file) {
			preview = '';
			return;
		}
		const url = URL.createObjectURL(file);
		preview = url;
		return () => URL.revokeObjectURL(url);
	});
	const okTypes = ['image/jpeg', 'image/png', 'image/webp'];
	function pick(f: File | null | undefined) {
		error = null;
		message = '';
		if (!f) return;
		if (!okTypes.includes(f.type)) {
			error = new ApiError(415, 'bad_type', 'Please choose a JPEG, PNG or WebP photo.');
			return;
		}
		file = f;
	}
	function drop(e: DragEvent) {
		e.preventDefault();
		dragging = false;
		pick(e.dataTransfer?.files?.[0]);
	}
	const sizeText = (n: number) => (n >= 1024 * 1024 ? `${(n / 1024 / 1024).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`);
	let message = $state('');
	let error = $state<ApiError | null>(null);

	async function load() {
		if (!team) return;
		try {
			photos = (await api<{ photos: Photo[] }>('GET', `/api/v1/teams/${team.slug}/photos`, undefined, { noCache: true })).photos;
		} catch (e) {
			error = explain(e);
		}
	}
	$effect(() => {
		void teamId;
		gameId = '';
		load();
	});

	/** Photos still being processed; the form stays usable meanwhile. */
	let processing = $state<{ id: string; label: string }[]>([]);
	async function follow(id: string, label: string) {
		processing = [...processing, { id, label }];
		const done = await waitForUpload(id);
		processing = processing.filter((p) => p.id !== id);
		if (done?.status === 'failed') error = new ApiError(422, 'failed', `“${label}”: ${done.error}`);
		else if (done) message = 'Photo added.';
		await load();
	}

	async function upload(e: SubmitEvent) {
		e.preventDefault();
		if (!file) return;
		error = null;
		if (file.size > 10 * 1024 * 1024) {
			message = '';
			error = new ApiError(413, 'too_large', 'Photos can be at most 10 MB.');
			return;
		}
		busy = true;
		try {
			const queued = await api<{ id: string }>('POST', `/api/v1/admin/teams/${teamId}/photos?alt_text=${encodeURIComponent(alt)}${gameId ? `&game_id=${gameId}` : ''}`, undefined, { raw: { body: file, type: file.type } });
			message = '';
			void follow(queued.id, alt);
			alt = '';
			file = null;
			(e.target as HTMLFormElement).reset();
			if (fileInput) fileInput.value = '';
		} catch (err) {
			error = explain(err);
		} finally {
			busy = false;
		}
	}

	async function remove(p: Photo) {
		if (!confirm('Delete this photo?')) return;
		try {
			await api('DELETE', `/api/v1/admin/photos/${p.id}`);
			photos = photos.filter((x) => x.id !== p.id);
		} catch (e) {
			error = explain(e);
		}
	}
</script>

<h2>Photos</h2>
<label class="field">Team
	<select bind:value={teamId}>{#each overview.teams as t (t.id)}<option value={t.id}>{t.name}</option>{/each}</select>
</label>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
{#if error}<p class="notice bad" role="alert">{error.fields[0]?.message ?? error.message}</p>{/if}
{#each processing as p (p.id)}<p class="notice" role="status">Processing “{p.label}”… You can keep working.</p>{/each}
<form class="add upload" onsubmit={upload}>
	<div class="upload-head">
		<h3>Add a photo to {team?.name ?? 'this team'}</h3>
		<p class="sub">It shows on the team page and in the gallery. We remove hidden details like location before saving.</p>
	</div>

	<section class="step" aria-labelledby="step-photo">
		<h4 id="step-photo"><span class="num" aria-hidden="true">1</span> Choose the photo</h4>
		<input
			bind:this={fileInput}
			id="photo-file"
			class="visually-hidden"
			type="file"
			accept="image/jpeg,image/png,image/webp"
			onchange={(e) => pick((e.currentTarget as HTMLInputElement).files?.[0])}
		/>
		<label
			for="photo-file"
			class={['drop', dragging && 'over', file && 'chosen']}
			ondragover={(e) => {
				e.preventDefault();
				dragging = true;
			}}
			ondragleave={() => (dragging = false)}
			ondrop={drop}
		>
			{#if file && preview}
				<img src={preview} alt="" />
				<span class="drop-text">
					<strong>{file.name}</strong>
					<span class="sub">{sizeText(file.size)}</span>
					<span class="btn btn-quiet small">Choose a different photo</span>
				</span>
			{:else}
				<svg viewBox="0 0 24 24" width="36" height="36" aria-hidden="true"><path fill="currentColor" d="M19 5H5a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2Zm0 12H5l3.5-4.5 2.5 3 3.5-4.5L19 17ZM8.5 10A1.5 1.5 0 1 0 8.5 7a1.5 1.5 0 0 0 0 3Z" /></svg>
				<span class="drop-text">
					<span class="btn btn-gold small">Choose a photo</span>
					<span class="sub">or drag one here. JPEG, PNG or WebP, up to 10 MB.</span>
				</span>
			{/if}
		</label>
	</section>

	<section class="step" aria-labelledby="step-describe">
		<h4 id="step-describe"><span class="num" aria-hidden="true">2</span> Describe the photo</h4>
		<p class="sub">A short sentence about what’s in it. It’s read aloud to people who can’t see the photo, and shows as the caption in the gallery.</p>
		<label class="visually-hidden" for="photo-alt">Describe the photo</label>
		<input id="photo-alt" bind:value={alt} maxlength="200" required placeholder="The team after the home opener" />
		<span class="sub count" aria-live="polite">{alt.length} / 200</span>
	</section>

	{#if teamGames.length}
		<section class="step" aria-labelledby="step-game">
			<h4 id="step-game"><span class="num" aria-hidden="true">3</span> From which game? (optional)</h4>
			<p class="sub">Pick a game and the photo also shows on that game’s page.</p>
			<label class="visually-hidden" for="photo-game">From which game?</label>
			<select id="photo-game" bind:value={gameId}>
				<option value="">Not from a game</option>
				{#each teamGames as g (g.id)}<option value={g.id}>{gameLabel(g)}</option>{/each}
			</select>
		</section>
	{/if}

	<div class="form-actions"><button class="btn btn-action" disabled={busy || !file || !alt.trim()}>{busy ? 'Uploading…' : 'Upload photo'}</button></div>
</form>
<ul class="photos">
	{#each photos as p (p.id)}
		<li>
			<img src="{API_URL}{p.url}" alt={p.alt_text} width={p.width} height={p.height} loading="lazy" />
			<button class="btn btn-quiet small" onclick={() => remove(p)}>Delete</button>
		</li>
	{/each}
</ul>

<style>
	.upload {
		gap: var(--space-4);
	}
	.upload-head {
		display: grid;
		gap: var(--space-1);
	}
	.step {
		display: grid;
		gap: var(--space-2);
		padding: var(--space-3);
		border: 1px solid var(--line);
		border-radius: var(--radius-panel);
		background: rgb(0 0 0 / 0.25);
	}
	h4 {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		font-size: var(--step-0);
		color: var(--chalk);
	}
	.num {
		display: inline-grid;
		place-items: center;
		width: 1.75rem;
		height: 1.75rem;
		border-radius: 50%;
		background: var(--gold);
		color: #000;
		font-weight: 800;
		font-size: var(--step--1);
	}
	.drop {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: var(--space-2);
		min-height: 10rem;
		padding: var(--space-4);
		border: 2px dashed var(--gold);
		border-radius: 12px;
		color: var(--gold);
		text-align: center;
		cursor: pointer;
		transition: background-color 0.15s ease-out;
	}
	.drop:hover,
	.drop.over,
	:global(#photo-file:focus-visible) + .drop {
		background: rgb(220 160 78 / 0.12);
	}
	:global(#photo-file:focus-visible) + .drop {
		outline: 3px solid var(--gold);
		outline-offset: 2px;
	}
	.drop.chosen {
		flex-direction: row;
		justify-content: flex-start;
		text-align: left;
		border-style: solid;
		min-height: 0;
	}
	.drop img {
		width: 6rem;
		height: 6rem;
		object-fit: cover;
		border-radius: 8px;
		flex: none;
	}
	.drop-text {
		display: grid;
		gap: var(--space-1);
		justify-items: center;
		color: var(--chalk);
		min-width: 0;
	}
	.drop.chosen .drop-text {
		justify-items: start;
	}
	.drop-text strong {
		overflow-wrap: anywhere;
	}
	.drop .btn {
		pointer-events: none;
	}
	#photo-alt {
		min-height: 44px;
	}
	.count {
		justify-self: end;
	}
	@media (prefers-reduced-motion: reduce) {
		.drop {
			transition: none;
		}
	}
	.photos {
		list-style: none;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(11rem, 1fr));
		gap: var(--space-4);
	}
	.photos img {
		width: 100%;
		height: auto;
		aspect-ratio: 4 / 3;
		object-fit: cover;
		border-radius: 10px;
		margin-bottom: var(--space-2);
	}
</style>

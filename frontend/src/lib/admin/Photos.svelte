<script lang="ts">
	// Team photos. The server checks, shrinks and re-saves every photo, which
	// also removes hidden details like GPS location.
	import { API_URL } from '#lib/api.ts';
	import { api, ApiError } from '#lib/http.ts';
	import { explain, type Overview } from './shared.svelte.ts';
	import { untrack } from 'svelte';

	let { overview }: { overview: Overview } = $props();

	type Photo = { id: string; url: string; width: number; height: number; alt_text: string };
	let teamId = $state(untrack(() => overview.teams[0]?.id ?? ''));
	let team = $derived(overview.teams.find((t) => t.id === teamId));
	let photos = $state<Photo[]>([]);
	let file = $state<File | null>(null);
	let alt = $state('');
	let busy = $state(false);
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
		load();
	});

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
			const added = await api<Omit<Photo, 'alt_text'>>('POST', `/api/v1/admin/teams/${teamId}/photos?alt_text=${encodeURIComponent(alt)}`, undefined, { raw: { body: file, type: file.type } });
			photos = [{ ...added, alt_text: alt }, ...photos.filter((x) => x.id !== added.id)];
			message = 'Photo added. It may take a minute to show on the public page.';
			alt = '';
			file = null;
			(e.target as HTMLFormElement).reset();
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
<form class="add" onsubmit={upload}>
	<h3>Add a photo</h3>
	<div class="grid">
		<label class="field">Photo (JPEG, PNG or WebP, up to 10 MB)
			<input type="file" accept="image/jpeg,image/png,image/webp" required onchange={(e) => (file = (e.currentTarget as HTMLInputElement).files?.[0] ?? null)} />
		</label>
		<label class="field">Describe the photo <input bind:value={alt} maxlength="200" required placeholder="The team after the home opener" /></label>
	</div>
	<p class="sub">The description is read aloud to people who can’t see the photo.</p>
	<div class="form-actions"><button class="btn btn-action small" disabled={busy || !file}>{busy ? 'Uploading…' : 'Upload photo'}</button></div>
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

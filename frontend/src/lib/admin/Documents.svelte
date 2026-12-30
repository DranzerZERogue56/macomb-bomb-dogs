<script lang="ts">
	// Public PDFs (design §18): rules, flyers, schedules. League admins add
	// league-wide or team documents; coaches add their own team's.
	import { api, ApiError } from '#lib/http.ts';
	import Files from '#lib/Files.svelte';
	import type { Doc } from '#lib/files.ts';
	import { explain, type Overview } from './shared.svelte.ts';
	import { waitForUpload } from './uploads.ts';
	import { onMount, untrack } from 'svelte';

	let { overview }: { overview: Overview } = $props();

	const LEAGUE = 'league';
	let to = $state(untrack(() => (overview.is_league_admin ? LEAGUE : (overview.teams[0]?.id ?? ''))));
	let teams = $derived(overview.is_league_admin ? overview.all_teams : overview.teams);
	let title = $state('');
	let file = $state<File | null>(null);
	let docs = $state<Doc[]>([]);
	/** Titles still being processed. */
	let processing = $state<{ id: string; title: string }[]>([]);
	let busy = $state(false);
	let message = $state('');
	let error = $state<ApiError | null>(null);

	async function load() {
		try {
			docs = (await api<{ files: Doc[] }>('GET', '/api/v1/admin/files', undefined, { noCache: true })).files;
		} catch (e) {
			error = explain(e);
		}
	}
	onMount(load);

	async function follow(id: string, name: string) {
		processing = [...processing, { id, title: name }];
		const done = await waitForUpload(id);
		processing = processing.filter((p) => p.id !== id);
		if (done?.status === 'failed') error = new ApiError(422, 'failed', `“${name}”: ${done.error}`);
		else if (done) message = `“${name}” is ready.`;
		await load();
	}

	async function upload(e: SubmitEvent) {
		e.preventDefault();
		if (!file) return;
		error = null;
		message = '';
		if (file.type !== 'application/pdf') {
			error = new ApiError(415, 'bad_type', 'Please choose a PDF file.');
			return;
		}
		if (file.size > 10 * 1024 * 1024) {
			error = new ApiError(413, 'too_large', 'PDFs can be at most 10 MB.');
			return;
		}
		busy = true;
		try {
			const team = to === LEAGUE ? '' : `&team_id=${to}`;
			const queued = await api<{ id: string }>('POST', `/api/v1/admin/files?title=${encodeURIComponent(title)}${team}`, undefined, { raw: { body: file, type: file.type } });
			void follow(queued.id, title);
			title = '';
			file = null;
			(e.target as HTMLFormElement).reset();
		} catch (err) {
			error = explain(err);
		}
		busy = false;
	}

	async function remove(d: Doc) {
		if (!confirm(`Remove “${d.title}” from the site?`)) return;
		error = null;
		try {
			await api('DELETE', `/api/v1/admin/files/${d.id}`);
			message = 'Removed.';
			await load();
		} catch (e) {
			error = explain(e);
		}
	}
</script>

<h2>Documents</h2>
<p class="sub">PDFs anyone can download, such as rules, flyers and schedules. Don’t upload anything private.</p>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
{#if error}<p class="notice bad" role="alert">{error.fields[0]?.message ?? error.message}</p>{/if}
{#each processing as p (p.id)}<p class="notice" role="status">Processing “{p.title}”… You can keep working.</p>{/each}

<form class="add" onsubmit={upload}>
	<h3>Add a document</h3>
	<div class="grid">
		<label class="field">Who is it for?
			<select bind:value={to}>
				{#if overview.is_league_admin}<option value={LEAGUE}>Everyone in the league</option>{/if}
				{#each teams as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
			</select>
		</label>
		<label class="field">Title <input bind:value={title} required maxlength="120" placeholder="League rules 2027" /></label>
		<label class="field">PDF file
			<input type="file" accept="application/pdf" required onchange={(e) => (file = e.currentTarget.files?.[0] ?? null)} />
		</label>
	</div>
	<div class="form-actions"><button class="btn btn-action small" disabled={busy || !file || !title.trim()}>{busy ? 'Uploading…' : 'Upload PDF'}</button></div>
</form>

<h3>On the site ({docs.length})</h3>
{#if !docs.length}
	<p class="sub">No documents yet.</p>
{:else}
	<ul class="listed">
		{#each docs as d (d.id)}
			<li>
				<Files files={[d]} showTeam />
				<button class="btn btn-quiet small" onclick={() => remove(d)}>Remove</button>
			</li>
		{/each}
	</ul>
{/if}

<style>
	.listed {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-3);
	}
	.listed li {
		display: grid;
		gap: var(--space-1);
		justify-items: start;
	}
	input[type='file'] {
		padding-top: var(--space-2);
	}
</style>

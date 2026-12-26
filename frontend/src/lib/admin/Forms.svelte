<script lang="ts">
	// Waiver, code of conduct, photo release, guardian consent (league admins).
	// Publishing makes a new version; old versions stay exactly as signed.
	import { api, type ApiError } from '#lib/http.ts';
	import { explain } from './shared.svelte.ts';
	import { onMount } from 'svelte';

	type Doc = { id: string; kind: string; version: number; title: string; body_text: string; published_at: string };
	const labels: Record<string, string> = { waiver: 'Waiver', code_of_conduct: 'Code of conduct', photo_release: 'Photo release', guardian_consent: 'Parent or guardian consent' };
	let docs = $state<Doc[]>([]);
	let editing = $state<string | null>(null);
	let form = $state({ title: '', body_text: '' });
	let message = $state('');
	let error = $state<ApiError | null>(null);

	async function load() {
		try {
			docs = (await api<{ documents: Doc[] }>('GET', '/api/v1/admin/documents')).documents;
		} catch (e) {
			error = explain(e);
		}
	}
	onMount(load);

	function status(kind: string): string {
		const d = docs.find((x) => x.kind === kind);
		return d ? `Version ${d.version}, published ${new Date(d.published_at).toLocaleDateString()}` : 'Not published yet';
	}

	function edit(kind: string) {
		const d = docs.find((x) => x.kind === kind);
		editing = kind;
		message = '';
		error = null;
		form = { title: d?.title ?? labels[kind], body_text: d?.body_text ?? '' };
	}

	async function publish(e: SubmitEvent) {
		e.preventDefault();
		if (!editing || !confirm('Publish this version? New sign-ups will sign it from now on.')) return;
		error = null;
		try {
			const r = await api<{ version: number }>('POST', '/api/v1/admin/documents', { kind: editing, ...form });
			message = `${labels[editing]} version ${r.version} published.`;
			editing = null;
			await load();
		} catch (err) {
			error = explain(err);
		}
	}
</script>

<h2>Forms</h2>
<p class="sub">Publishing a form makes a new version. Signed versions are never changed.</p>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
<ul class="rows">
	{#each Object.keys(labels) as kind (kind)}
		<li class="row">
			<div><strong>{labels[kind]}</strong><span class="sub">{status(kind)}</span></div>
			<button class="btn btn-quiet small" onclick={() => edit(kind)}>New version</button>
		</li>
	{/each}
</ul>
{#if editing}
	<form class="add" onsubmit={publish}>
		<h3>New version: {labels[editing]}</h3>
		{#if error}<p class="notice bad" role="alert">{error.fields.map((f) => f.message).join(' ') || error.message}</p>{/if}
		<label class="field">Title <input bind:value={form.title} maxlength="120" required /></label>
		<label class="field">Full text <textarea bind:value={form.body_text} maxlength="50000" rows="14" required></textarea></label>
		<div class="form-actions">
			<button class="btn btn-action small">Publish</button>
			<button type="button" class="btn btn-quiet small" onclick={() => (editing = null)}>Cancel</button>
		</div>
	</form>
{/if}

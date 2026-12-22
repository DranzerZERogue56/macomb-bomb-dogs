<script lang="ts">
	import { api, type ApiError } from '#lib/http.ts';
	import { explain, type Overview } from './shared.svelte.ts';

	let { overview, reload }: { overview: Overview; reload: () => Promise<void> } = $props();

	let edits = $state<Record<string, { name: string; accent_hex: string }>>({});
	let add = $state({ slug: '', name: '', accent_hex: '' });
	let message = $state('');
	let error = $state<ApiError | null>(null);

	$effect(() => {
		for (const t of overview.teams) edits[t.id] ??= { name: t.name, accent_hex: t.accent_hex ?? '' };
	});

	async function save(id: string) {
		error = null;
		try {
			await api('PUT', `/api/v1/admin/teams/${id}`, { slug: null, name: edits[id].name, accent_hex: edits[id].accent_hex || null });
			message = 'Team saved.';
			await reload();
		} catch (e) {
			error = explain(e);
		}
	}

	async function create(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		try {
			await api('POST', '/api/v1/admin/teams', { slug: add.slug, name: add.name, accent_hex: add.accent_hex || null });
			message = `${add.name} added.`;
			add = { slug: '', name: '', accent_hex: '' };
			await reload();
		} catch (e) {
			error = explain(e);
		}
	}
</script>

<h2>Teams</h2>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
{#if error}<p class="notice bad" role="alert">{error.fields[0]?.message ?? error.message}</p>{/if}
<ul class="rows">
	{#each overview.teams as t (t.id)}
		{#if edits[t.id]}
			<li class="row">
				<div class="grid">
					<label class="field">Name <input bind:value={edits[t.id].name} maxlength="80" /></label>
					<label class="field">Team colour <input bind:value={edits[t.id].accent_hex} placeholder="#C8102E" maxlength="7" /></label>
				</div>
				<button class="btn btn-action small" onclick={() => save(t.id)}>Save</button>
			</li>
		{/if}
	{/each}
</ul>
{#if overview.is_league_admin}
	<form class="add" onsubmit={create}>
		<h3>Add a team</h3>
		<div class="grid">
			<label class="field">Name <input bind:value={add.name} maxlength="80" required /></label>
			<label class="field">Web address name <input bind:value={add.slug} placeholder="detroit-hoopers" maxlength="60" required /></label>
			<label class="field">Team colour (optional) <input bind:value={add.accent_hex} placeholder="#1D428A" maxlength="7" /></label>
		</div>
		<div class="form-actions"><button class="btn btn-action small">Add team</button></div>
	</form>
{/if}

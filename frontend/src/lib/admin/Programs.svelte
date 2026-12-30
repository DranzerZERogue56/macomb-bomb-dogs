<script lang="ts">
	// Seasons, tryouts, camps and clinics (league admins).
	import { api, dollars, type ApiError } from '#lib/http.ts';
	import { explain, fromCents, fromLocalInput, toCents, toLocalInput, type Overview, type Program } from './shared.svelte.ts';

	let { overview, reload }: { overview: Overview; reload: () => Promise<void> } = $props();

	type Form = { kind: string; slug: string; name: string; status: string; starts_on: string; opens: string; closes: string; fee: string; capacity: string; venue: string; details: string; docs: string[] };
	const blank = (): Form => ({ kind: 'season', slug: '', name: '', status: 'draft', starts_on: '', opens: '', closes: '', fee: '0', capacity: '', venue: '', details: '', docs: ['waiver', 'code_of_conduct'] });
	let editing = $state<string | null>(null);
	let form = $state<Form>(blank());
	let message = $state('');
	let error = $state<ApiError | null>(null);
	const docKinds = [
		['waiver', 'Waiver'],
		['code_of_conduct', 'Code of conduct'],
		['photo_release', 'Photo release']
	] as const;

	function edit(p: Program | null) {
		message = '';
		error = null;
		editing = p?.id ?? 'new';
		form = p
			? { kind: p.kind, slug: p.slug, name: p.name, status: p.status, starts_on: p.starts_on, opens: toLocalInput(p.registration_opens_at), closes: toLocalInput(p.registration_closes_at), fee: fromCents(p.fee_cents), capacity: p.capacity?.toString() ?? '', venue: p.venue ?? '', details: p.details ?? '', docs: [...p.required_documents] }
			: blank();
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		const body = {
			kind: editing === 'new' ? form.kind : null,
			slug: editing === 'new' ? form.slug : null,
			name: form.name,
			status: form.status,
			starts_on: form.starts_on,
			registration_opens_at: fromLocalInput(form.opens),
			registration_closes_at: fromLocalInput(form.closes),
			fee_cents: toCents(form.fee || '0'),
			capacity: form.capacity.trim() ? Number(form.capacity) : null,
			venue: form.venue.trim() || null,
			details: form.details.trim() || null
		};
		try {
			let id = editing;
			if (editing === 'new') id = (await api<{ id: string }>('POST', '/api/v1/admin/programs', body)).id;
			else await api('PUT', `/api/v1/admin/programs/${editing}`, body);
			await api('PUT', `/api/v1/admin/programs/${id}/documents`, { kinds: form.docs });
			message = `${form.name} saved.`;
			editing = null;
			await reload();
		} catch (err) {
			error = explain(err);
		}
	}
</script>

<h2>Seasons and programs</h2>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
<ul class="rows">
	{#each overview.programs as p (p.id)}
		<li class="row">
			<div>
				<strong>{p.name}</strong>
				<span class="sub">{p.status}, starts {p.starts_on}, {p.fee_cents ? dollars(p.fee_cents) : 'free'}{p.capacity !== null ? `, ${p.spots_left} of ${p.capacity} spots left` : ', no spot limit'}</span>
			</div>
			<button class="btn btn-quiet small" onclick={() => edit(p)}>Edit</button>
		</li>
	{/each}
</ul>
{#if editing}
	<form class="add" onsubmit={save}>
		<h3>{editing === 'new' ? 'New program' : `Edit ${form.name}`}</h3>
		{#if error}<p class="notice bad" role="alert">{error.fields.map((f) => f.message).join(' ') || error.message}</p>{/if}
		<div class="grid">
			{#if editing === 'new'}
				<label class="field">Kind
					<select bind:value={form.kind}>{#each ['season', 'tryout', 'camp', 'clinic'] as k (k)}<option value={k}>{k}</option>{/each}</select>
				</label>
				<label class="field">Web address name <input bind:value={form.slug} placeholder="fall-2027" maxlength="60" required /></label>
			{/if}
			<label class="field">Name <input bind:value={form.name} maxlength="80" required /></label>
			<label class="field">Status
				<select bind:value={form.status}>
					<option value="draft">Draft (hidden)</option>
					<option value="open">Open for sign-ups</option>
					<option value="closed">Closed</option>
					<option value="archived">Archived</option>
				</select>
			</label>
			<label class="field">First day <input type="date" bind:value={form.starts_on} required /></label>
			<label class="field">Sign-ups open <input type="datetime-local" bind:value={form.opens} required /></label>
			<label class="field">Sign-ups close <input type="datetime-local" bind:value={form.closes} required /></label>
			<label class="field">Fee ($) <input inputmode="decimal" bind:value={form.fee} /></label>
			<label class="field">Spots (empty = no limit) <input inputmode="numeric" bind:value={form.capacity} /></label>
			<label class="field">Place (optional, shown on the Events page) <input maxlength="120" bind:value={form.venue} /></label>
			<label class="field">Description (optional, shown on the Events page) <textarea maxlength="1000" rows="3" bind:value={form.details}></textarea></label>
		</div>
		<fieldset class="field">
			<legend>Forms players must sign</legend>
			{#each docKinds as [k, label] (k)}
				<label class="check"><input type="checkbox" value={k} bind:group={form.docs} /> {label}</label>
			{/each}
		</fieldset>
		<div class="form-actions">
			<button class="btn btn-action small">Save</button>
			<button type="button" class="btn btn-quiet small" onclick={() => (editing = null)}>Cancel</button>
		</div>
	</form>
{:else}
	<div class="form-actions"><button class="btn btn-action small" onclick={() => edit(null)}>New program</button></div>
{/if}

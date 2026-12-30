<script lang="ts">
	// Who can manage what (league admins; needs a fresh two-step code).
	import { api, type ApiError } from '#lib/http.ts';
	import { explain, type Overview } from './shared.svelte.ts';
	import { onMount, untrack } from 'svelte';

	let { overview }: { overview: Overview } = $props();
	type Row = { id: string; email: string; role: string; team_id: string | null; team_name: string | null; mfa_enabled: boolean; it_admin: boolean };
	let rows = $state<Row[]>([]);
	let add = $state({ email: '', role: 'team_admin', team_id: untrack(() => overview.all_teams[0]?.id ?? '') });
	let message = $state('');
	let error = $state<ApiError | null>(null);

	async function load() {
		try {
			rows = (await api<{ admins: Row[] }>('GET', '/api/v1/admin/admins')).admins;
		} catch (e) {
			error = explain(e);
		}
	}
	onMount(load);

	async function grant(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		try {
			const r = await api<{ changed: boolean }>('POST', '/api/v1/admin/admins', { email: add.email, role: add.role, team_id: add.role === 'team_admin' ? add.team_id : null });
			message = r.changed ? `${add.email} is now an admin. They must turn on two-step login before using the admin area.` : `${add.email} already had that role.`;
			add.email = '';
			await load();
		} catch (err) {
			error = explain(err);
		}
	}

	// The IT admin's league access is set in stone; their team roles only they can drop.
	const locked = (r: Row) => r.it_admin && (r.role === 'league_admin' || !overview.is_it_admin);

	async function revoke(r: Row) {
		if (!confirm(`Remove ${r.email} as ${r.role === 'league_admin' ? 'league admin' : `admin of ${r.team_name}`}?`)) return;
		error = null;
		try {
			await api('DELETE', `/api/v1/admin/admins/${r.id}`);
			message = 'Removed.';
			await load();
		} catch (err) {
			error = explain(err);
		}
	}
</script>

<h2>Admins</h2>
<p class="sub">IT admin: full control, set from the server. League admins: full control of the league. Team admins: their own team only.</p>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
{#if error}<p class="notice bad" role="alert">{error.fields[0]?.message ?? error.message}</p>{/if}
<ul class="rows">
	{#each rows as r (r.id)}
		<li class="row">
			<div>
				<strong>{r.email}</strong>
				<span class="sub">{r.role === 'league_admin' ? (r.it_admin ? 'IT admin (also league admin)' : 'League admin') : `Team admin, ${r.team_name}`}. {r.mfa_enabled ? 'Two-step login on.' : 'Two-step login not set up yet.'}</span>
			</div>
			{#if locked(r)}
				<span class="sub">Can only be changed from the server</span>
			{:else}
				<button class="btn btn-quiet small" onclick={() => revoke(r)}>Remove</button>
			{/if}
		</li>
	{/each}
</ul>
<form class="add" onsubmit={grant}>
	<h3>Add an admin</h3>
	<p class="sub">They need an LBA account first.</p>
	<div class="grid">
		<label class="field">Their email <input type="email" bind:value={add.email} required /></label>
		<label class="field">Role
			<select bind:value={add.role}>
				<option value="team_admin">Team admin</option>
				<option value="league_admin">League admin</option>
			</select>
		</label>
		{#if add.role === 'team_admin'}
			<label class="field">Team
				<select bind:value={add.team_id}>{#each overview.all_teams as t (t.id)}<option value={t.id}>{t.name}</option>{/each}</select>
			</label>
		{/if}
	</div>
	<div class="form-actions"><button class="btn btn-action small">Add admin</button></div>
</form>

<script lang="ts">
	// Rosters: confirmed players only. Contact details show for your own team.
	import { api, type ApiError } from '#lib/http.ts';
	import { explain, type Overview } from './shared.svelte.ts';
	import { untrack } from 'svelte';

	let { overview }: { overview: Overview } = $props();

	type Player = { id: string; full_name: string; email: string; phone: string; jersey_number: number | null; position: string | null };
	const positions: [string, string][] = [
		['', 'No position'],
		['point_guard', 'Point guard'],
		['shooting_guard', 'Shooting guard'],
		['small_forward', 'Small forward'],
		['power_forward', 'Power forward'],
		['center', 'Center']
	];
	let pos = $state<Record<string, string>>({});
	let editNum = $state<Record<string, string>>({});
	type Candidate = { registration_id: string; full_name: string; is_minor: boolean };

	let teamId = $state(untrack(() => overview.teams[0]?.id ?? ''));
	let programId = $state(untrack(() => overview.programs[0]?.id ?? ''));
	let players = $state<Player[]>([]);
	let candidates = $state<Candidate[]>([]);
	let jersey = $state<Record<string, string>>({});
	let loading = $state(false);
	let message = $state('');
	let error = $state<ApiError | null>(null);

	async function load() {
		if (!teamId || !programId) return;
		loading = true;
		try {
			const r = await api<{ players: Player[]; candidates: Candidate[] }>('GET', `/api/v1/admin/teams/${teamId}/roster?program_id=${programId}`);
			players = r.players;
			candidates = r.candidates;
			for (const p of players) {
				editNum[p.id] = p.jersey_number?.toString() ?? '';
				pos[p.id] = p.position ?? '';
			}
		} catch (e) {
			error = explain(e);
		}
		loading = false;
	}
	$effect(() => {
		void teamId;
		void programId;
		load();
	});

	async function addPlayer(c: Candidate) {
		error = null;
		const n = jersey[c.registration_id]?.trim();
		try {
			await api('POST', `/api/v1/admin/teams/${teamId}/roster`, {
				registration_id: c.registration_id,
				jersey_number: n ? Number(n) : null,
				position: pos[c.registration_id] || null
			});
			message = `${c.full_name} added.`;
			await load();
		} catch (e) {
			error = explain(e);
		}
	}

	async function saveDetails(p: Player) {
		error = null;
		const n = editNum[p.id]?.trim();
		try {
			await api('PUT', `/api/v1/admin/roster/${p.id}`, { jersey_number: n ? Number(n) : null, position: pos[p.id] || null });
			message = `${p.full_name} saved.`;
			await load();
		} catch (e) {
			error = explain(e);
		}
	}

	async function remove(p: Player) {
		if (!confirm(`Remove ${p.full_name} from the roster?`)) return;
		error = null;
		try {
			await api('DELETE', `/api/v1/admin/roster/${p.id}`);
			message = `${p.full_name} removed.`;
			await load();
		} catch (e) {
			error = explain(e);
		}
	}
</script>

<h2>Roster</h2>
<div class="grid">
	<label class="field">Team
		<select bind:value={teamId}>{#each overview.teams as t (t.id)}<option value={t.id}>{t.name}</option>{/each}</select>
	</label>
	<label class="field">Season
		<select bind:value={programId}>{#each overview.programs as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select>
	</label>
</div>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
{#if error}<p class="notice bad" role="alert">{error.fields[0]?.message ?? error.message}</p>{/if}

{#if loading}
	<div class="skeleton" style="height: 5rem"></div>
{:else}
	<h3>On the team ({players.length})</h3>
	{#if !players.length}<p>No players yet.</p>{/if}
	<ul class="rows">
		{#each players as p (p.id)}
			<li class="row">
				<div>
					<strong>{p.jersey_number !== null ? `#${p.jersey_number} ` : ''}{p.full_name}</strong>
					<span class="sub"><a href="mailto:{p.email}">{p.email}</a>, <a href="tel:{p.phone}">{p.phone}</a></span>
				</div>
				<label class="jersey">Jersey <input inputmode="numeric" maxlength="2" bind:value={editNum[p.id]} aria-label="Jersey number for {p.full_name}" /></label>
				<label class="jersey">Position
					<select bind:value={pos[p.id]} aria-label="Position for {p.full_name}">
						{#each positions as [v, label] (v)}<option value={v}>{label}</option>{/each}
					</select>
				</label>
				<button class="btn btn-gold small" onclick={() => saveDetails(p)}>Save</button>
				<button class="btn btn-quiet small" onclick={() => remove(p)}>Remove</button>
			</li>
		{/each}
	</ul>
	<h3>Signed up, not on a team ({candidates.length})</h3>
	{#if !candidates.length}<p>Everyone who finished signing up is on a team.</p>{/if}
	<ul class="rows">
		{#each candidates as c (c.registration_id)}
			<li class="row">
				<div><strong>{c.full_name}</strong>{#if c.is_minor}<span class="sub">Under 18: parent or guardian consented</span>{/if}</div>
				<label class="jersey">Jersey <input inputmode="numeric" maxlength="2" bind:value={jersey[c.registration_id]} aria-label="Jersey number for {c.full_name}" /></label>
				<label class="jersey">Position
					<select bind:value={pos[c.registration_id]} aria-label="Position for {c.full_name}">
						{#each positions as [v, label] (v)}<option value={v}>{label}</option>{/each}
					</select>
				</label>
				<button class="btn btn-action small" onclick={() => addPlayer(c)}>Add</button>
			</li>
		{/each}
	</ul>
{/if}

<style>
	.jersey {
		display: flex;
		gap: var(--space-2);
		align-items: center;
		font-size: var(--step--1);
	}
	.jersey input {
		width: 3.5rem;
		min-height: 44px;
	}
	.jersey select {
		min-height: 44px;
	}
</style>

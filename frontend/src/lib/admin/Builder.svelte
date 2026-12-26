<script lang="ts">
	// Season builder (league admins): pick teams, game nights and times, see
	// who plays whom, change anything, then save the whole schedule at once.
	// Also: postpone every game on one night.
	import { api } from '#lib/http.ts';
	import type { ApiError } from '#lib/http.ts';
	import { untrack } from 'svelte';
	import { addDays, clashWords, explain, firstSeason, startOfDay, ymdOf, type Clash, type Overview } from './shared.svelte.ts';

	let { overview }: { overview: Overview } = $props();

	type Row = { night: number; home_team_id: string; away_team_id: string; date: string; time: string; venue: string };
	type Key = { new: number } | { game: string };
	type PreviewClash = { kind: Clash['kind']; first: Key; second: Key };

	// Starting values only; the admin changes them from here.
	let program = $state(untrack(() => firstSeason(overview.programs)));
	let picked = $state<string[]>(untrack(() => overview.all_teams.map((t) => t.id)));
	let firstNight = $state(ymdOf(addDays(new Date(), 14)));
	let nights = $state(5);
	let every = $state(7);
	let times = $state('19:00, 20:30, 22:00');
	let venue = $state('');
	let rows = $state<Row[]>([]);
	let clashes = $state<PreviewClash[]>([]);
	let message = $state('');
	let error = $state<ApiError | null>(null);
	let working = $state(false);
	let postponeDay = $state(ymdOf(new Date()));
	let confirmPostpone = $state(false);

	const teamName = (id: string) => overview.all_teams.find((t) => t.id === id)?.name ?? 'Unknown team';
	const iso = (date: string, time: string) => new Date(`${date}T${time}:00`).toISOString();
	const timeList = $derived(
		times
			.split(/[,\s]+/)
			.map((t) => t.trim())
			.filter((t) => /^\d{1,2}:\d{2}$/.test(t))
			.map((t) => t.padStart(5, '0'))
	);
	const need = $derived(Math.floor(picked.length / 2));

	function toggle(id: string) {
		picked = picked.includes(id) ? picked.filter((t) => t !== id) : [...picked, id];
	}

	async function preview(e?: SubmitEvent) {
		e?.preventDefault();
		error = null;
		message = '';
		working = true;
		try {
			const nightList = Array.from({ length: nights }, (_, k) => {
				const date = ymdOf(addDays(startOfDay(firstNight), k * every));
				return timeList.map((t) => ({ starts_at: iso(date, t), venue }));
			});
			const r = await api<{ games: { night: number; home_team_id: string; away_team_id: string; starts_at: string; venue: string }[]; clashes: PreviewClash[] }>(
				'POST',
				'/api/v1/admin/schedule/preview',
				{ program_id: program, team_ids: picked, nights: nightList }
			);
			rows = r.games.map((g) => {
				const d = new Date(g.starts_at);
				return { night: g.night, home_team_id: g.home_team_id, away_team_id: g.away_team_id, date: ymdOf(d), time: d.toTimeString().slice(0, 5), venue: g.venue };
			});
			clashes = r.clashes;
		} catch (err) {
			error = explain(err);
		}
		working = false;
	}

	const asGames = () =>
		rows.map((row) => ({ home_team_id: row.home_team_id, away_team_id: row.away_team_id, starts_at: iso(row.date, row.time), venue: row.venue }));

	/** Checks the edited games again for clashes, without saving. */
	async function recheck() {
		error = null;
		try {
			clashes = (await api<{ clashes: PreviewClash[] }>('POST', '/api/v1/admin/schedule/check', { games: asGames() })).clashes;
			message = clashes.length ? '' : 'No clashes found.';
		} catch (err) {
			error = explain(err);
		}
	}

	function swap(i: number) {
		const r = rows[i];
		rows[i] = { ...r, home_team_id: r.away_team_id, away_team_id: r.home_team_id };
	}

	async function save() {
		error = null;
		working = true;
		try {
			const r = await api<{ created: number }>('POST', '/api/v1/admin/schedule/games', {
				program_id: program,
				games: asGames()
			});
			message = `${r.created} games saved to the schedule.`;
			rows = [];
			clashes = [];
		} catch (err) {
			error = explain(err);
		}
		working = false;
	}

	async function postpone() {
		error = null;
		message = '';
		try {
			const from = startOfDay(postponeDay);
			const r = await api<{ postponed: number }>('POST', '/api/v1/admin/schedule/postpone', {
				from: from.toISOString(),
				to: addDays(from, 1).toISOString()
			});
			message = r.postponed
				? `${r.postponed} game${r.postponed === 1 ? '' : 's'} postponed. Players, parents of players under 18 and ticket buyers are being emailed; tickets stay valid.`
				: 'There were no scheduled games that day.';
			confirmPostpone = false;
		} catch (err) {
			error = explain(err);
		}
	}

	const keyLabel = (k: Key) => ('new' in k ? `Game ${k.new + 1} below` : 'a game already on the schedule');
	const rowClash = (i: number) => clashes.some((c) => ('new' in c.first && c.first.new === i) || ('new' in c.second && c.second.new === i));
</script>

<h2>Season builder</h2>
<p class="sub">Every team plays every other team once, then again with home and away swapped. You can change any game before saving.</p>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
{#if error}<p class="notice bad" role="alert">{error.fields[0]?.message ?? error.message}</p>{/if}

<form class="add" onsubmit={preview}>
	<div class="grid">
		<label class="field">Season
			<select bind:value={program} required>
				{#each overview.programs as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
			</select>
		</label>
		<label class="field">First game night <input type="date" bind:value={firstNight} required /></label>
		<label class="field">Number of game nights <input type="number" min="1" max="60" bind:value={nights} required /></label>
		<label class="field">Days between nights <input type="number" min="1" max="28" bind:value={every} required /></label>
		<label class="field">Game times each night <input bind:value={times} placeholder="19:00, 20:30" /></label>
		<label class="field">Gym <input bind:value={venue} maxlength="120" required /></label>
	</div>
	<fieldset>
		<legend class="sub">Teams ({picked.length} picked: {need} game{need === 1 ? '' : 's'} a night{picked.length % 2 ? ', one team sits out each night' : ''})</legend>
		<div class="teams">
			{#each overview.all_teams as t (t.id)}
				<label class="check"><input type="checkbox" checked={picked.includes(t.id)} onchange={() => toggle(t.id)} /> {t.name}</label>
			{/each}
		</div>
	</fieldset>
	{#if timeList.length < need}<p class="sub warn">Each night needs {need} game times; you have {timeList.length}.</p>{/if}
	<div class="form-actions"><button class="btn btn-gold small" disabled={working}>Show the schedule</button></div>
</form>

{#if rows.length}
	<h3>{rows.length} games over {new Set(rows.map((r) => r.night)).size} nights</h3>
	{#if clashes.length}
		<div class="clashes" role="status">
			<strong>Clashes to sort out</strong>
			<ul>
				{#each clashes as c, i (i)}<li>{clashWords[c.kind]}: {keyLabel(c.first)} and {keyLabel(c.second)}.</li>{/each}
			</ul>
		</div>
	{/if}
	<ol class="games">
		{#each rows as row, i (i)}
			<li class={['g', rowClash(i) && 'clash']}>
				<div class="who">
					<span class="n">Game {i + 1}, night {row.night}</span>
					<strong>{teamName(row.home_team_id)} vs {teamName(row.away_team_id)}</strong>
				</div>
				<label class="field">Date <input type="date" bind:value={row.date} /></label>
				<label class="field">Time <input type="time" bind:value={row.time} /></label>
				<label class="field">Gym <input bind:value={row.venue} maxlength="120" /></label>
				<div class="form-actions">
					<button type="button" class="btn btn-quiet small" onclick={() => swap(i)}>Swap home and away</button>
					<button type="button" class="btn btn-quiet small" onclick={() => (rows = rows.filter((_, j) => j !== i))}>Leave out</button>
				</div>
			</li>
		{/each}
	</ol>
	<div class="form-actions">
		<button class="btn btn-quiet small" onclick={recheck}>Check for clashes again</button>
		<button class="btn btn-action small" disabled={working} onclick={save}>Save {rows.length} games</button>
	</div>
{/if}

<div class="add">
	<h3>Postpone a whole night</h3>
	<p class="sub">Weather, a gym problem: every scheduled game that day is postponed, and everyone involved is emailed. Tickets stay valid.</p>
	<div class="grid"><label class="field">Day <input type="date" bind:value={postponeDay} /></label></div>
	<div class="form-actions">
		{#if confirmPostpone}
			<button class="btn btn-action small" onclick={postpone}>Yes, postpone them all</button>
			<button class="btn btn-quiet small" onclick={() => (confirmPostpone = false)}>Keep them</button>
		{:else}
			<button class="btn btn-gold small" onclick={() => (confirmPostpone = true)}>Postpone that night</button>
		{/if}
	</div>
</div>

<style>
	.teams {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(13rem, 1fr));
		gap: var(--space-2);
		margin-top: var(--space-2);
	}
	.check {
		display: flex;
		gap: var(--space-2);
		align-items: center;
		min-height: 44px;
	}
	.check input {
		width: 1.25rem;
		height: 1.25rem;
	}
	.warn {
		color: var(--gold);
	}
	.clashes {
		border: 1px solid var(--red);
		border-radius: 12px;
		padding: var(--space-3);
		background: rgb(94 3 3 / 0.35);
	}
	.clashes ul {
		margin: var(--space-2) 0 0;
		padding-left: var(--space-4);
	}
	.games {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-2);
	}
	.g {
		display: grid;
		grid-template-columns: 2fr 1fr 1fr 1.5fr;
		gap: var(--space-2) var(--space-3);
		align-items: end;
		padding: var(--space-3);
		border: 1px solid var(--line);
		border-radius: 12px;
		background: rgb(10 10 10 / 0.4);
	}
	.g.clash {
		border-color: var(--red);
	}
	.g .form-actions {
		grid-column: 1 / -1;
	}
	.who {
		display: grid;
		gap: 2px;
	}
	.n {
		color: var(--muted);
		font-size: var(--step--1);
	}
	@media (max-width: 48rem) {
		.g {
			grid-template-columns: 1fr 1fr;
		}
		.who {
			grid-column: 1 / -1;
		}
	}
</style>

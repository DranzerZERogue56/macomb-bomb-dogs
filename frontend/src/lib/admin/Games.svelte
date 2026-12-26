<script lang="ts">
	// Schedule, scores and ticket caps (design P1a: each game's admins set its cap).
	// Only league admins add or change games; team admins ask the league (§13e).
	import { api, dollars } from '#lib/http.ts';
	import { explain, firstSeason, focus, fromCents, fromLocalInput, toCents, toLocalInput, when, type Overview } from './shared.svelte.ts';
	import type { ApiError } from '#lib/http.ts';
	import { onMount } from 'svelte';
	import { gameHref, scoreHref } from '#lib/games.ts';

	let { overview }: { overview: Overview } = $props();

	type Game = {
		id: string;
		program_id: string;
		home_team_id: string;
		away_team_id: string | null;
		home_team: string;
		away_team: string | null;
		starts_at: string;
		venue: string;
		status: string;
		home_score: number | null;
		away_score: number | null;
		ticket_capacity: number | null;
		tickets_available: number | null;
		max_per_order: number | null;
		ticket_price_cents: number | null;
	};

	let games = $state<Game[]>([]);
	let loading = $state(true);
	let editing = $state<string | null>(null);
	let form = $state({ away_team_id: '', starts_at: '', venue: '', status: 'scheduled', home_score: '', away_score: '' });
	let tickets = $state({ capacity: '', max_per_order: '8', price: '' });
	let add = $state({ program_id: '', home_team_id: '', away_team_id: '', starts_at: '', venue: '' });
	let message = $state('');
	let error = $state<ApiError | null>(null);
	let allTeams = $derived(overview.all_teams);
	const league = $derived(overview.is_league_admin);
	let ask = $state({ team_id: '', kind: 'move', new_starts_at: '', new_venue: '', note: '' });
	let addForm = $state<HTMLFormElement | null>(null);
	let propose = $state({ team_id: '', program_id: '', opponent_team_id: '', home: 'home', starts_at: '', venue: '', note: '' });
	$effect.pre(() => {
		if (!propose.team_id && overview.teams[0]) propose.team_id = overview.teams[0].id;
		if (!propose.program_id) propose.program_id = firstSeason(overview.programs);
	});

	async function sendProposal(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		message = '';
		try {
			await api('POST', `/api/v1/admin/teams/${propose.team_id}/game-proposals`, {
				program_id: propose.program_id,
				opponent_team_id: propose.opponent_team_id,
				home: propose.home === 'home',
				starts_at: fromLocalInput(propose.starts_at),
				venue: propose.venue,
				note: propose.note.trim() || null
			});
			message = 'Game proposed. The league will approve or decline it, and the other team’s coach has been told. Follow it in the Requests tab.';
			propose = { ...propose, opponent_team_id: '', starts_at: '', note: '' };
		} catch (e) {
			error = explain(e);
		}
	}

	/** Starts a new game with the same teams, season and gym; only the time is left to pick. */
	function copy(g: Game) {
		add = { program_id: g.program_id, home_team_id: g.home_team_id, away_team_id: g.away_team_id ?? '', starts_at: '', venue: g.venue };
		message = 'Copied. Pick the new date and time, then press Add game.';
		addForm?.scrollIntoView({ behavior: 'smooth', block: 'center' });
		addForm?.querySelector<HTMLInputElement>('input[type="datetime-local"]')?.focus({ preventScroll: true });
	}

	async function sendRequest(g: Game) {
		error = null;
		try {
			await api('POST', `/api/v1/admin/games/${g.id}/requests`, {
				team_id: ask.team_id,
				kind: ask.kind,
				new_starts_at: ask.kind === 'move' && ask.new_starts_at ? fromLocalInput(ask.new_starts_at) : null,
				new_venue: ask.kind === 'move' && ask.new_venue.trim() ? ask.new_venue : null,
				note: ask.note
			});
			message = 'Request sent to the league. You can follow it in the Requests tab.';
			editing = null;
		} catch (e) {
			error = explain(e);
		}
	}

	function openScores(id: string) {
		focus.game = id;
		focus.tab = 'scores';
	}
	type Keeper = { account_id: string; email: string };
	let keepers = $state<Keeper[]>([]);
	let keeperEmail = $state('');

	async function loadKeepers(id: string) {
		keepers = (await api<{ scorekeepers: Keeper[] }>('GET', `/api/v1/admin/games/${id}/scorekeepers`).catch(() => ({ scorekeepers: [] }))).scorekeepers;
	}

	async function addKeeper(id: string) {
		error = null;
		try {
			await api('POST', `/api/v1/admin/games/${id}/scorekeepers`, { email: keeperEmail });
			message = `${keeperEmail} can now keep score for this game.`;
			keeperEmail = '';
			await loadKeepers(id);
		} catch (e) {
			error = explain(e);
		}
	}

	async function removeKeeper(id: string, k: Keeper) {
		error = null;
		try {
			await api('DELETE', `/api/v1/admin/games/${id}/scorekeepers/${k.account_id}`);
			message = `${k.email} can no longer keep score for this game.`;
			await loadKeepers(id);
		} catch (e) {
			error = explain(e);
		}
	}

	async function load() {
		loading = true;
		try {
			games = (await api<{ games: Game[] }>('GET', '/api/v1/admin/games')).games;
		} catch (e) {
			error = explain(e);
		}
		loading = false;
	}
	onMount(load);

	function edit(g: Game) {
		editing = g.id;
		keepers = [];
		loadKeepers(g.id);
		message = '';
		error = null;
		form = {
			away_team_id: g.away_team_id ?? '',
			starts_at: toLocalInput(g.starts_at),
			venue: g.venue,
			status: g.status,
			home_score: g.home_score?.toString() ?? '',
			away_score: g.away_score?.toString() ?? ''
		};
		const mine = overview.teams.find((t) => t.id === g.home_team_id || t.id === g.away_team_id);
		ask = { team_id: mine?.id ?? '', kind: 'move', new_starts_at: toLocalInput(g.starts_at), new_venue: '', note: '' };
		tickets = {
			capacity: g.ticket_capacity?.toString() ?? '',
			max_per_order: g.max_per_order?.toString() ?? '8',
			price: g.ticket_price_cents !== null ? fromCents(g.ticket_price_cents) : ''
		};
	}

	const statusLabel: Record<string, string> = { scheduled: 'Scheduled', live: 'Live now', final: 'Final', postponed: 'Postponed', cancelled: 'Cancelled' };
	const num = (v: string) => (v.trim() === '' ? null : Number(v));

	async function save(id: string) {
		error = null;
		try {
			await api('PUT', `/api/v1/admin/games/${id}`, {
				away_team_id: form.away_team_id || null,
				starts_at: fromLocalInput(form.starts_at),
				venue: form.venue,
				status: form.status,
				home_score: num(form.home_score),
				away_score: num(form.away_score)
			});
			message = 'Game saved.';
			editing = null;
			await load();
		} catch (e) {
			error = explain(e);
		}
	}

	async function saveTickets(id: string) {
		error = null;
		try {
			const r = await api<{ capacity: number; available: number }>('PUT', `/api/v1/admin/games/${id}/tickets`, {
				capacity: Number(tickets.capacity),
				max_per_order: Number(tickets.max_per_order),
				price_cents: toCents(tickets.price || '0')
			});
			message = `Ticket cap saved: ${r.available} of ${r.capacity} left.`;
			await load();
		} catch (e) {
			error = explain(e);
		}
	}

	async function create(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		try {
			await api('POST', '/api/v1/admin/games', {
				program_id: add.program_id,
				home_team_id: add.home_team_id,
				away_team_id: add.away_team_id || null,
				starts_at: fromLocalInput(add.starts_at),
				venue: add.venue
			});
			message = 'Game added.';
			add = { ...add, starts_at: '', venue: '' };
			await load();
		} catch (e) {
			error = explain(e);
		}
	}
</script>

<h2>Schedule and tickets</h2>
{#if !league}<p class="sub">You can set scorekeepers and ticket caps for your games. To move, postpone or cancel one, open it and ask the league. To add a game, propose it below.</p>{/if}
{#if message}<p class="notice good" role="status">{message}</p>{/if}
{#if error}<p class="notice bad" role="alert">{error.fields[0]?.message ?? error.message}</p>{/if}

{#if loading}
	<div class="skeleton" style="height: 6rem"></div>
{:else if !games.length}
	<p>No games yet. Add the first one below.</p>
{:else}
	<ul class="rows">
		{#each games as g (g.id)}
			<li class="row">
				<div>
					<strong>{g.home_team} vs {g.away_team ?? 'To be announced'}</strong>
					<span class="sub">{when(g.starts_at)}, {g.venue === 'To be announced' ? 'place to be announced' : g.venue}</span>
					<span class="sub">{statusLabel[g.status] ?? g.status}{g.home_score !== null ? `: ${g.home_score} to ${g.away_score ?? 0}` : ''}</span>
					<span class="sub">
						{g.ticket_capacity !== null ? `Tickets: ${g.tickets_available} of ${g.ticket_capacity} left, ${dollars(g.ticket_price_cents ?? 0)} each` : 'No ticket cap set'}
					</span>
				</div>
				<button class="btn btn-quiet small" onclick={() => (editing === g.id ? (editing = null) : edit(g))} aria-expanded={editing === g.id}>
					{editing === g.id ? 'Close' : 'Edit'}
				</button>
				{#if editing === g.id}
					<div class="edit">
						{#if league}
							<div class="grid">
								<label class="field">When <input type="datetime-local" bind:value={form.starts_at} /></label>
								<label class="field">Where <input bind:value={form.venue} maxlength="120" /></label>
								<label class="field">Opponent
									<select bind:value={form.away_team_id}>
										<option value="">To be announced</option>
										{#each allTeams.filter((t) => t.id !== g.home_team_id) as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
										{#if g.away_team_id && !allTeams.some((t) => t.id === g.away_team_id)}<option value={g.away_team_id}>{g.away_team}</option>{/if}
									</select>
								</label>
								<label class="field">Status
									<select bind:value={form.status} disabled={g.status === 'cancelled'}>
										{#each Object.entries(statusLabel) as [s, label] (s)}<option value={s}>{label}</option>{/each}
									</select>
								</label>
								<label class="field">{g.home_team} score <input inputmode="numeric" bind:value={form.home_score} /></label>
								<label class="field">Opponent score <input inputmode="numeric" bind:value={form.away_score} /></label>
							</div>
							<p class="sub">
								Moving, postponing or cancelling emails both teams’ players, parents of players under 18, and ticket buyers.
								Cancelling refunds every ticket and can’t be undone. Once a game is scored basket by basket, fix its score in the Scores tab.
							</p>
							<div class="form-actions">
								<button class="btn btn-action small" onclick={() => save(g.id)}>Save game</button>
								<button class="btn btn-quiet small" onclick={() => copy(g)}>Copy to a new date</button>
							</div>
						{:else if g.status === 'scheduled' || g.status === 'postponed'}
							<h3>Ask the league for a change</h3>
							<p class="sub">Only the league moves, postpones or cancels games. Your request goes to them; their answer shows in the Requests tab.</p>
							<div class="grid">
								<label class="field">What you’d like
									<select bind:value={ask.kind}>
										<option value="move">Move it</option>
										<option value="postpone">Postpone it</option>
										<option value="cancel">Cancel it</option>
									</select>
								</label>
								{#if ask.kind === 'move'}
									<label class="field">New date and time <input type="datetime-local" bind:value={ask.new_starts_at} /></label>
									<label class="field">New place (if different) <input bind:value={ask.new_venue} maxlength="120" /></label>
								{/if}
							</div>
							<label class="field">Why? (required) <input bind:value={ask.note} maxlength="500" placeholder="Our gym is booked that night" /></label>
							<div class="form-actions"><button class="btn btn-action small" disabled={ask.note.trim().length < 3} onclick={() => sendRequest(g)}>Send request</button></div>
						{/if}
						<div class="form-actions">
							<a class="btn btn-gold small" href={scoreHref(g.id)}>Open the scorebook</a>
							{#if g.status === 'live' || g.status === 'final'}<button class="btn btn-quiet small" onclick={() => openScores(g.id)}>Points history</button>{/if}
							<a class="btn btn-quiet small" href={gameHref(g.id)}>Public game page</a>
						</div>
						<h3>Scorekeepers</h3>
						<p class="sub">People you hand this game’s scorebook to. They need a confirmed account. Team admins can always keep score.</p>
						{#if keepers.length}
							<ul class="keepers">
								{#each keepers as k (k.account_id)}
									<li>{k.email} <button class="btn btn-quiet small" onclick={() => removeKeeper(g.id, k)}>Remove</button></li>
								{/each}
							</ul>
						{/if}
						<div class="grid">
							<label class="field">Scorekeeper’s email <input type="email" bind:value={keeperEmail} autocomplete="off" /></label>
						</div>
						<div class="form-actions"><button class="btn btn-gold small" disabled={!keeperEmail} onclick={() => addKeeper(g.id)}>Add scorekeeper</button></div>
						<h3>Ticket cap</h3>
						<div class="grid">
							<label class="field">Most tickets for this game <input inputmode="numeric" bind:value={tickets.capacity} /></label>
							<label class="field">Most per order <input inputmode="numeric" bind:value={tickets.max_per_order} /></label>
							<label class="field">Price per ticket ($) <input inputmode="decimal" bind:value={tickets.price} /></label>
						</div>
						<p class="sub">Tickets already sold are kept: the cap can’t go below them.</p>
						<div class="form-actions"><button class="btn btn-action small" onclick={() => saveTickets(g.id)}>Save ticket cap</button></div>
					</div>
				{/if}
			</li>
		{/each}
	</ul>
{/if}

{#if league}
<form class="add" onsubmit={create} bind:this={addForm}>
	<h3>Add a game</h3>
	<div class="grid">
		<label class="field">Season
			<select bind:value={add.program_id} required>
				<option value="" disabled>Choose</option>
				{#each overview.programs as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
			</select>
		</label>
		<label class="field">Home team
			<select bind:value={add.home_team_id} required>
				<option value="" disabled>Choose</option>
				{#each allTeams as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
			</select>
		</label>
		<label class="field">Opponent
			<select bind:value={add.away_team_id}>
				<option value="">To be announced</option>
				{#each allTeams.filter((t) => t.id !== add.home_team_id) as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
			</select>
		</label>
		<label class="field">When <input type="datetime-local" bind:value={add.starts_at} required /></label>
		<label class="field">Where <input bind:value={add.venue} maxlength="120" required /></label>
	</div>
	<div class="form-actions"><button class="btn btn-action small">Add game</button></div>
</form>
{:else if overview.teams.length}
<form class="add" onsubmit={sendProposal}>
	<h3>Propose a game</h3>
	<p class="sub">Pick the other team, the time and the gym. It goes on the schedule once a league admin approves it. The other team’s coach is told.</p>
	<div class="grid">
		{#if overview.teams.length > 1}
			<label class="field">Your team
				<select bind:value={propose.team_id} required>
					{#each overview.teams as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
				</select>
			</label>
		{/if}
		<label class="field">Season
			<select bind:value={propose.program_id} required>
				{#each overview.programs as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
			</select>
		</label>
		<label class="field">Play against
			<select bind:value={propose.opponent_team_id} required>
				<option value="" disabled>Choose a team</option>
				{#each allTeams.filter((t) => t.id !== propose.team_id) as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
			</select>
		</label>
		<label class="field">Home or away
			<select bind:value={propose.home}>
				<option value="home">We’re at home</option>
				<option value="away">We’re away</option>
			</select>
		</label>
		<label class="field">When <input type="datetime-local" bind:value={propose.starts_at} required /></label>
		<label class="field">Where <input bind:value={propose.venue} maxlength="120" required placeholder="Macomb Sports Center" /></label>
	</div>
	<label class="field">Note to the league (optional) <input bind:value={propose.note} maxlength="500" placeholder="Both teams are free that night" /></label>
	<div class="form-actions"><button class="btn btn-action small">Send to the league</button></div>
</form>
{/if}

<script lang="ts">
	// Schedule change requests. Team admins ask (from the Schedule tab) and
	// follow their requests here; league admins approve or decline.
	import { api } from '#lib/http.ts';
	import type { ApiError } from '#lib/http.ts';
	import { explain, when } from './shared.svelte.ts';
	import { onMount } from 'svelte';

	type Req = {
		id: string;
		game_id: string;
		team: string;
		home_team: string;
		away_team: string | null;
		starts_at: string;
		venue: string;
		game_status: string;
		kind: 'move' | 'postpone' | 'cancel';
		new_starts_at: string | null;
		new_venue: string | null;
		note: string;
		status: 'pending' | 'approved' | 'declined';
		answer: string | null;
		created_at: string;
	};

	let list = $state<Req[]>([]);
	let league = $state(false);
	let loading = $state(true);
	let answers = $state<Record<string, string>>({});
	let message = $state('');
	let error = $state<ApiError | null>(null);

	async function load() {
		try {
			const r = await api<{ requests: Req[]; is_league_admin: boolean }>('GET', '/api/v1/admin/schedule/requests');
			list = r.requests;
			league = r.is_league_admin;
		} catch (e) {
			error = explain(e);
		}
		loading = false;
	}
	onMount(load);

	async function decide(r: Req, approve: boolean) {
		error = null;
		message = '';
		try {
			await api('POST', `/api/v1/admin/schedule/requests/${r.id}`, { approve, answer: answers[r.id] || null });
			message = approve
				? `Approved. The game is ${r.kind === 'move' ? 'moved' : r.kind === 'postpone' ? 'postponed' : 'cancelled'} and everyone involved is being emailed${r.kind === 'cancel' ? '; tickets are being refunded' : ''}.`
				: 'Declined. The team can see your answer.';
			await load();
		} catch (e) {
			error = explain(e);
		}
	}

	const asked = (r: Req) =>
		r.kind === 'move'
			? `Move to ${when(r.new_starts_at ?? r.starts_at)}${r.new_venue ? `, ${r.new_venue}` : ''}`
			: r.kind === 'postpone'
				? 'Postpone'
				: 'Cancel';
	const statusWord = { pending: 'Waiting for the league', approved: 'Approved', declined: 'Declined' };
	const waiting = $derived(list.filter((r) => r.status === 'pending'));
	const done = $derived(list.filter((r) => r.status !== 'pending'));
</script>

<h2>Change requests</h2>
<p class="sub">
	{league
		? 'Teams ask to move, postpone or cancel their games. Approving makes the change and emails everyone involved.'
		: 'Only the league changes the schedule. Ask for a change from the Schedule tab; answers show up here.'}
</p>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
{#if error}<p class="notice bad" role="alert">{error.fields[0]?.message ?? error.message}</p>{/if}

{#if loading}
	<div class="skeleton" style="height: 6rem"></div>
{:else if !list.length}
	<p>No requests yet.</p>
{:else}
	{#if waiting.length}
		<h3>Waiting ({waiting.length})</h3>
		<ul class="rows">
			{#each waiting as r (r.id)}
				<li class="row">
					<div>
						<strong>{r.home_team} vs {r.away_team ?? 'TBA'}</strong>
						<span class="sub">Now: {when(r.starts_at)}, {r.venue}</span>
						<span><strong>{r.team} asks:</strong> {asked(r)}</span>
						<span class="sub">“{r.note}”</span>
					</div>
					{#if league}
						<div class="edit">
							<label class="field">Answer to the team (optional) <input bind:value={answers[r.id]} maxlength="500" /></label>
							{#if r.kind === 'cancel'}<p class="sub">Approving cancels the game for good and refunds its tickets.</p>{/if}
							<div class="form-actions">
								<button class="btn btn-action small" onclick={() => decide(r, true)}>Approve</button>
								<button class="btn btn-quiet small" onclick={() => decide(r, false)}>Decline</button>
							</div>
						</div>
					{:else}
						<span class="badge">{statusWord[r.status]}</span>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
	{#if done.length}
		<h3>Answered</h3>
		<ul class="rows">
			{#each done as r (r.id)}
				<li class="row">
					<div>
						<strong>{r.home_team} vs {r.away_team ?? 'TBA'}</strong>
						<span>{r.team} asked: {asked(r)}</span>
						{#if r.answer}<span class="sub">League: “{r.answer}”</span>{/if}
					</div>
					<span class={['badge', r.status]}>{statusWord[r.status]}</span>
				</li>
			{/each}
		</ul>
	{/if}
{/if}

<style>
	.badge {
		font-weight: 700;
		font-size: var(--step--1);
		border: 1px solid var(--line);
		border-radius: 999px;
		padding: var(--space-1) var(--space-3);
	}
	.badge.approved {
		background: var(--gold-surface);
		color: var(--ink);
		border-color: transparent;
	}
</style>

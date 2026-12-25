<script lang="ts">
	// Requests to the league: schedule changes and proposed games (from the
	// Schedule tab) and score fixes (from the Scores tab). Coaches follow them
	// here; league admins approve or decline (§13e, §13m).
	import { api } from '#lib/http.ts';
	import type { ApiError } from '#lib/http.ts';
	import { explain, periodLabel, when } from './shared.svelte.ts';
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

	type Proposal = {
		id: string;
		program: string;
		team: string;
		opponent: string;
		proposer_home: boolean;
		starts_at: string;
		venue: string;
		note: string | null;
		status: Req['status'];
		answer: string | null;
	};
	type FixReq = {
		id: string;
		team: string;
		home_team: string;
		away_team: string | null;
		starts_at: string;
		old_event: string | null;
		old_points: number | null;
		old_period: number | null;
		old_team: string | null;
		old_player: string | null;
		remove: boolean;
		new_points: number | null;
		new_period: number | null;
		new_team: string | null;
		new_player: string | null;
		reason: string;
		status: Req['status'];
		answer: string | null;
	};

	let list = $state<Req[]>([]);
	let proposals = $state<Proposal[]>([]);
	let clashes = $state<{ proposal_id: string; kind: 'team_twice' | 'gym_busy' }[]>([]);
	let fixes = $state<FixReq[]>([]);
	let league = $state(false);
	let loading = $state(true);
	let answers = $state<Record<string, string>>({});
	let message = $state('');
	let error = $state<ApiError | null>(null);

	async function load() {
		try {
			const [r, p, f] = await Promise.all([
				api<{ requests: Req[]; is_league_admin: boolean }>('GET', '/api/v1/admin/schedule/requests'),
				api<{ proposals: Proposal[]; clashes: typeof clashes }>('GET', '/api/v1/admin/schedule/proposals'),
				api<{ requests: FixReq[] }>('GET', '/api/v1/admin/scores/fix-requests')
			]);
			list = r.requests;
			league = r.is_league_admin;
			proposals = p.proposals;
			clashes = p.clashes;
			fixes = f.requests;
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

	async function decideProposal(p: Proposal, approve: boolean) {
		error = null;
		message = '';
		try {
			await api('POST', `/api/v1/admin/schedule/proposals/${p.id}`, { approve, answer: answers[p.id] || null });
			message = approve ? 'Approved. The game is on the schedule and both coaches are being emailed.' : 'Declined. Both coaches can see your answer.';
			await load();
		} catch (e) {
			error = explain(e);
		}
	}

	async function decideFix(f: FixReq, approve: boolean) {
		error = null;
		message = '';
		try {
			const r = await api<{ home_score: number; away_score: number }>('POST', `/api/v1/admin/scores/fix-requests/${f.id}`, {
				approve,
				answer: answers[f.id] || null
			});
			message = approve ? `Fixed. The score is now ${r.home_score} to ${r.away_score}. Both coaches are being emailed.` : 'Declined. The score stays the same.';
			await load();
		} catch (e) {
			error = explain(e);
		}
	}

	const matchup = (p: Proposal) => (p.proposer_home ? `${p.team} vs ${p.opponent}` : `${p.opponent} vs ${p.team}`);
	const clashFor = (id: string) => clashes.filter((c) => c.proposal_id === id).map((c) => (c.kind === 'team_twice' ? 'A team already plays that day' : 'The gym is busy then'));
	const basket = (pts: number | null, q: number | null, team: string | null, player: string | null) =>
		`+${pts} in ${periodLabel(q)}, ${player ?? 'Team (no player)'}, ${team ?? ''}`;
	function fixAsked(f: FixReq): string {
		if (!f.old_event) return `Add a missed basket: ${basket(f.new_points, f.new_period, f.new_team, f.new_player)}`;
		const was = basket(f.old_points, f.old_period, f.old_team, f.old_player);
		return f.remove ? `Take off ${was}` : `Change ${was} to ${basket(f.new_points, f.new_period, f.new_team, f.new_player)}`;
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

<h2>Requests</h2>
<p class="sub">
	{league
		? 'Coaches propose new games, ask to move, postpone or cancel games, and ask for score fixes. Approving makes the change and emails everyone involved.'
		: 'Only the league changes the schedule and scores. Ask for a change or propose a game from the Schedule tab, or ask for a score fix from the Scores tab; answers show up here.'}
</p>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
{#if error}<p class="notice bad" role="alert">{error.fields[0]?.message ?? error.message}</p>{/if}

{#if loading}
	<div class="skeleton" style="height: 6rem"></div>
{:else if !list.length && !proposals.length && !fixes.length}
	<p>No requests yet.</p>
{:else}
	{#if proposals.length}
		<h3>Proposed games</h3>
		<ul class="rows">
			{#each proposals as p (p.id)}
				<li class="row">
					<div>
						<strong>{matchup(p)}</strong>
						<span class="sub">{when(p.starts_at)}, {p.venue}. {p.program}</span>
						<span><strong>Proposed by the {p.team}</strong></span>
						{#if p.note}<span class="sub">“{p.note}”</span>{/if}
						{#each p.status === 'pending' ? clashFor(p.id) : [] as c, i (i)}<span class="clash">{c}</span>{/each}
						{#if p.answer}<span class="sub">League: “{p.answer}”</span>{/if}
					</div>
					{#if league && p.status === 'pending'}
						<div class="edit">
							<label class="field">Answer to the coaches (optional) <input bind:value={answers[p.id]} maxlength="500" /></label>
							<div class="form-actions">
								<button class="btn btn-action small" onclick={() => decideProposal(p, true)}>Approve and add the game</button>
								<button class="btn btn-quiet small" onclick={() => decideProposal(p, false)}>Decline</button>
							</div>
						</div>
					{:else}
						<span class={['badge', p.status]}>{statusWord[p.status]}</span>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
	{#if fixes.length}
		<h3>Score fixes</h3>
		<ul class="rows">
			{#each fixes as f (f.id)}
				<li class="row">
					<div>
						<strong>{f.home_team} vs {f.away_team ?? 'TBA'}</strong>
						<span class="sub">{when(f.starts_at)}</span>
						<span><strong>The {f.team} ask:</strong> {fixAsked(f)}</span>
						<span class="sub">“{f.reason}”</span>
						{#if f.answer}<span class="sub">League: “{f.answer}”</span>{/if}
					</div>
					{#if league && f.status === 'pending'}
						<div class="edit">
							<label class="field">Answer to the coaches (optional) <input bind:value={answers[f.id]} maxlength="500" /></label>
							<div class="form-actions">
								<button class="btn btn-action small" onclick={() => decideFix(f, true)}>Approve and fix the score</button>
								<button class="btn btn-quiet small" onclick={() => decideFix(f, false)}>Decline</button>
							</div>
						</div>
					{:else}
						<span class={['badge', f.status]}>{statusWord[f.status]}</span>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
	{#if list.length}<h3>Schedule changes</h3>{/if}
	{#if waiting.length}
		<h4>Waiting ({waiting.length})</h4>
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
		<h4>Answered</h4>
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
	.clash {
		color: var(--gold);
		font-weight: 700;
		font-size: var(--step--1);
	}
	.badge.approved {
		background: var(--gold-surface);
		color: var(--ink);
		border-color: transparent;
	}
</style>

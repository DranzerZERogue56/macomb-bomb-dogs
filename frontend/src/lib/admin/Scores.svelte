<script lang="ts">
	// Scores: every basket of a game, undone ones too, with who and when, and
	// every fix with its reason. League admins fix points here; coaches ask the
	// league for an exact fix (§13m). A reason is always required; every fix is kept.
	import { api } from '#lib/http.ts';
	import type { ApiError } from '#lib/http.ts';
	import { explain, focus, periodLabel, timeAt, when } from './shared.svelte.ts';
	import { onMount } from 'svelte';

	type Game = { id: string; home_team: string; away_team: string | null; starts_at: string; status: string; home_score: number | null; away_score: number | null };
	type Player = { roster_id: string; team_id: string; full_name: string; jersey_number: number | null };
	type Basket = {
		id: string;
		team_id: string;
		roster_id: string | null;
		player: string | null;
		jersey_number: number | null;
		points: number;
		period: number;
		created_by: string;
		created_at: string;
		voided_by: string | null;
		voided_at: string | null;
	};
	type Fix = { id: string; old_event: string | null; new_event: string | null; reason: string; made_by: string; created_at: string };
	type History = {
		game: Game & { period: number | null; home_team_id: string; away_team_id: string | null };
		players: Player[];
		baskets: Basket[];
		corrections: Fix[];
		can_fix: boolean;
		can_ask: boolean;
	};

	let games = $state<Game[]>([]);
	let picked = $state('');
	let h = $state<History | null>(null);
	let fixing = $state<string | null>(null); // a basket ID, or 'new' for a missed basket
	let form = $state({ team_id: '', roster_id: '', points: 2, period: 1, reason: '' });
	let message = $state('');
	let error = $state<ApiError | null>(null);

	onMount(async () => {
		try {
			const all = (await api<{ games: Game[] }>('GET', '/api/v1/admin/games')).games;
			games = all.filter((g) => g.status === 'live' || g.status === 'final').reverse();
			if (focus.game && games.some((g) => g.id === focus.game)) await pick(focus.game);
			focus.game = '';
		} catch (e) {
			error = explain(e);
		}
	});

	async function pick(id: string) {
		picked = id;
		fixing = null;
		message = '';
		error = null;
		h = id ? await api<History>('GET', `/api/v1/admin/games/${id}/history`).catch((e) => ((error = explain(e)), null)) : null;
	}

	function startFix(b: Basket | null) {
		fixing = b ? b.id : 'new';
		form = {
			team_id: b?.team_id ?? h?.game.home_team_id ?? '',
			roster_id: b?.roster_id ?? '',
			points: b?.points ?? 2,
			period: b?.period ?? h?.game.period ?? 1,
			reason: ''
		};
		error = null;
	}

	async function send(remove: boolean) {
		if (!h) return;
		error = null;
		const body = {
			basket_id: fixing === 'new' ? null : fixing,
			remove,
			team_id: remove ? null : form.team_id,
			roster_id: remove || !form.roster_id ? null : form.roster_id,
			points: remove ? null : Number(form.points),
			period: remove ? null : Number(form.period),
			reason: form.reason
		};
		try {
			if (h.can_fix) {
				const r = await api<{ home_score: number; away_score: number }>('POST', `/api/v1/admin/games/${h.game.id}/corrections`, body);
				await pick(h.game.id);
				message = `Fixed. The score is now ${r.home_score} to ${r.away_score}.`;
			} else {
				await api('POST', `/api/v1/admin/games/${h.game.id}/fix-requests`, body);
				fixing = null;
				message = 'Sent to the league. Nothing changes until they approve it. Follow it in the Requests tab.';
			}
		} catch (e) {
			error = explain(e);
		}
	}

	const teamOf = (id: string) => (h && id === h.game.home_team_id ? h.game.home_team : (h?.game.away_team ?? ''));
	const who = (b: Basket) => (b.player ? `${b.jersey_number !== null ? `#${b.jersey_number} ` : ''}${b.player}` : 'Team (no player)');
	const reasonFor = (id: string) => h?.corrections.find((c) => c.old_event === id || c.new_event === id);
	function reasonLine(id: string): string {
		const fix = reasonFor(id);
		return fix ? `${fix.old_event === id ? 'Fixed' : 'Added in a fix'} by ${fix.made_by}: “${fix.reason}”` : '';
	}
	const periods = $derived(Array.from({ length: h?.game.period ?? 4 }, (_, i) => i + 1));
	const live = $derived(h ? h.baskets.filter((b) => !b.voided_at).length : 0);
</script>

<h2>Scores and fixes</h2>
<p class="sub">Every basket stays on record. A fix takes the wrong basket off the score and adds the right one, with a reason. League admins make fixes; coaches ask the league for one here.</p>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
{#if error}<p class="notice bad" role="alert">{error.fields[0]?.message ?? error.message}</p>{/if}

<label class="field">Game
	<select value={picked} onchange={(e) => pick((e.target as HTMLSelectElement).value)}>
		<option value="">Choose a live or finished game</option>
		{#each games as g (g.id)}<option value={g.id}>{when(g.starts_at)}: {g.home_team} {g.home_score ?? 0}, {g.away_team ?? 'TBA'} {g.away_score ?? 0}{g.status === 'live' ? ' (live)' : ''}</option>{/each}
	</select>
</label>

{#if h}
	<div class="head">
		<strong>{h.game.home_team} {h.game.home_score ?? 0}, {h.game.away_team ?? 'TBA'} {h.game.away_score ?? 0}</strong>
		<span class="sub">{h.game.status === 'final' ? 'Final' : `Live, ${periodLabel(h.game.period)}`}. {live} baskets count; {h.baskets.length - live} were taken off.</span>
	</div>
	{#if h.can_fix || h.can_ask}
		<div class="form-actions">
			<button class="btn btn-gold small" onclick={() => startFix(null)}>{h.can_fix ? 'Add a missed basket' : 'Report a missed basket'}</button>
		</div>
	{/if}

	{#snippet fixForm(remove: boolean)}
		<div class="edit fix">
			<div class="grid">
				<label class="field">Team
					<select bind:value={form.team_id} onchange={() => (form.roster_id = '')}>
						<option value={h!.game.home_team_id}>{h!.game.home_team}</option>
						{#if h!.game.away_team_id}<option value={h!.game.away_team_id}>{h!.game.away_team}</option>{/if}
					</select>
				</label>
				<label class="field">Player
					<select bind:value={form.roster_id}>
						<option value="">Team (no player)</option>
						{#each h!.players.filter((p) => p.team_id === form.team_id) as p (p.roster_id)}
							<option value={p.roster_id}>{p.jersey_number !== null ? `#${p.jersey_number} ` : ''}{p.full_name}</option>
						{/each}
					</select>
				</label>
				<label class="field">Points
					<select bind:value={form.points}>
						<option value={1}>1 (free throw)</option><option value={2}>2</option><option value={3}>3</option>
					</select>
				</label>
				<label class="field">Quarter
					<select bind:value={form.period}>{#each periods as p (p)}<option value={p}>{periodLabel(p)}</option>{/each}</select>
				</label>
			</div>
			{#if !h!.can_fix}<p class="sub">Set what the basket should be. The league sees exactly this and approves or declines it.</p>{/if}
			<label class="field">{h!.can_fix ? 'Why are you making this fix?' : 'What went wrong?'} (required)
				<input bind:value={form.reason} maxlength={h!.can_fix ? 300 : 280} placeholder="Riley scored it, not Jordan" />
			</label>
			<div class="form-actions">
				<button class="btn btn-action small" disabled={form.reason.trim().length < 3} onclick={() => send(false)}>{h!.can_fix ? 'Save fix' : 'Ask the league for this fix'}</button>
				{#if remove}<button class="btn btn-quiet small" disabled={form.reason.trim().length < 3} onclick={() => send(true)}>{h!.can_fix ? 'Take this basket off' : 'Ask to take it off'}</button>{/if}
				<button class="btn btn-quiet small" onclick={() => (fixing = null)}>Cancel</button>
			</div>
		</div>
	{/snippet}

	{#if fixing === 'new'}{@render fixForm(false)}{/if}

	<h3>Change history</h3>
	{#if !h.baskets.length}
		<p>No baskets were recorded basket by basket for this game.</p>
	{:else}
		<ol class="history">
			{#each h.baskets as b (b.id)}
				<li class={['b', b.voided_at && 'off']}>
					<div class="line">
						<span class="pts">+{b.points}</span>
						<span><strong>{who(b)}</strong>, {teamOf(b.team_id)}, {periodLabel(b.period)}</span>
						{#if (h.can_fix || h.can_ask) && !b.voided_at}
							<button class="btn btn-quiet small" aria-expanded={fixing === b.id} onclick={() => (fixing === b.id ? (fixing = null) : startFix(b))}>{h.can_fix ? 'Fix' : 'Ask for a fix'}</button>
						{/if}
					</div>
					<span class="sub">Added by {b.created_by} at {timeAt(b.created_at)}{b.voided_at ? `; taken off by ${b.voided_by} at ${timeAt(b.voided_at)}` : ''}</span>
					{#if reasonFor(b.id)}<span class="reason">{reasonLine(b.id)}</span>{/if}
					{#if fixing === b.id}{@render fixForm(true)}{/if}
				</li>
			{/each}
		</ol>
	{/if}
{/if}

<style>
	.head {
		display: grid;
		gap: var(--space-1);
		font-size: var(--step-1);
	}
	.history {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-2);
	}
	.b {
		display: grid;
		gap: var(--space-1);
		padding: var(--space-3);
		border: 1px solid var(--line);
		border-radius: 12px;
		background: rgb(10 10 10 / 0.4);
	}
	.b.off .line {
		text-decoration: line-through;
		opacity: 0.6;
	}
	.line {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-3);
		align-items: center;
	}
	.line > span:nth-child(2) {
		flex: 1 1 12rem;
	}
	.pts {
		font-weight: 800;
		font-variant-numeric: tabular-nums;
		color: var(--gold);
		min-width: 2ch;
	}
	.reason {
		font-size: var(--step--1);
		color: var(--gold);
	}
	.fix {
		border-top: 1px solid var(--line);
		padding-top: var(--space-3);
	}
</style>

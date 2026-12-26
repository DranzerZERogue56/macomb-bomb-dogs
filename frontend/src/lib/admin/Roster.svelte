<script lang="ts">
	// Rosters. From the free agent pool, a coach can send an offer (the player
	// says yes or no) or add the player straight away (players under 18 still
	// need their parent or guardian to approve). A walk-on who never signed up
	// can be added by name. Contact details show once they're on your team.
	// Design §13f, §13k.
	import { api, type ApiError } from '#lib/http.ts';
	import { explain, firstSeason, type Overview } from './shared.svelte.ts';
	import { untrack } from 'svelte';

	let { overview }: { overview: Overview } = $props();

	type Player = {
		id: string;
		full_name: string;
		email: string | null;
		phone: string | null;
		walk_on: boolean;
		jersey_number: number | null;
		position: string | null;
		height_in: number | null;
		weight_lb: number | null;
		adult: boolean;
		highlight_youtube_id: string | null;
		highlight_title: string | null;
	};
	type Agent = { registration_id: string; full_name: string; is_minor: boolean; height_in: number | null; weight_lb: number | null; offered: boolean };
	type Offer = { id: string; full_name: string; jersey_number: number | null; position: string | null; note: string | null; status: string; created_at: string };
	const positions: [string, string][] = [
		['', 'No position'],
		['point_guard', 'Point guard'],
		['shooting_guard', 'Shooting guard'],
		['small_forward', 'Small forward'],
		['power_forward', 'Power forward'],
		['center', 'Center']
	];
	const positionName = (v: string | null) => positions.find(([k]) => k === v)?.[1] ?? '';
	// Coach adds go through an offer with this note (design §13k).
	const coachAdded = (o: Offer) => o.note === 'Added by the coach.';
	const offerStatus = (o: Offer) =>
		coachAdded(o) ? ({ pending: 'Added by you: waiting for their parent or guardian', accepted: 'Added by you', declined: 'Added by you: parent or guardian said no', withdrawn: 'Added by you, then taken back' }[o.status] ?? o.status) : (statusName[o.status] ?? o.status);
	const statusName: Record<string, string> = { pending: 'Waiting for an answer', accepted: 'Said yes', declined: 'Said no', withdrawn: 'Taken back' };

	/** 74 → "6' 2"" */
	function heightLabel(inches: number | null): string {
		return inches === null ? '' : `${Math.floor(inches / 12)}' ${inches % 12}"`;
	}
	function sizeLabel(h: number | null, w: number | null): string {
		return [heightLabel(h), w === null ? '' : `${w} lb`].filter(Boolean).join(', ');
	}

	// Edits for players on the team.
	type Edit = { num: string; pos: string; ft: string; inch: string; lb: string };
	let edit = $state<Record<string, Edit>>({});
	// Offer drafts for free agents.
	type Draft = { num: string; pos: string; note: string };
	let draft = $state<Record<string, Draft>>({});
	let open = $state<string | null>(null);
	// Is the open form an offer or a straight add?
	let mode = $state<'offer' | 'add'>('offer');
	function openForm(a: Agent, m: 'offer' | 'add') {
		open = a.registration_id;
		mode = m;
	}
	// The walk-on form.
	let walk = $state({ name: '', num: '', pos: '', adult: false });
	let walkBusy = $state(false);

	let teamId = $state(untrack(() => overview.teams[0]?.id ?? ''));
	let programId = $state(untrack(() => firstSeason(overview.programs)));
	let players = $state<Player[]>([]);
	let agents = $state<Agent[]>([]);
	let offers = $state<Offer[]>([]);
	// Players asking to leave this team or join it from another (design §13i).
	type Move = {
		id: string;
		player_name: string;
		from_team: string;
		to_team: string | null;
		note: string | null;
		status: string;
		leaving: boolean;
		needs_guardian: boolean;
		from_ok: boolean;
		to_ok: boolean;
		guardian_ok: boolean;
		declined_by: string | null;
		created_at: string;
	};
	let moves = $state<Move[]>([]);
	let loading = $state(false);
	let message = $state('');
	let error = $state<ApiError | null>(null);

	async function load() {
		if (!teamId || !programId) return;
		loading = true;
		const q = `program_id=${programId}`;
		try {
			const [r, f, o, m] = await Promise.all([
				api<{ players: Player[] }>('GET', `/api/v1/admin/teams/${teamId}/roster?${q}`),
				api<{ free_agents: Agent[] }>('GET', `/api/v1/admin/teams/${teamId}/free-agents?${q}`),
				api<{ offers: Offer[] }>('GET', `/api/v1/admin/teams/${teamId}/offers?${q}`),
				api<{ moves: Move[] }>('GET', `/api/v1/admin/teams/${teamId}/moves`).catch(() => ({ moves: [] }))
			]);
			moves = m.moves;
			players = r.players;
			agents = f.free_agents;
			offers = o.offers;
			for (const p of players) {
				edit[p.id] = {
					num: p.jersey_number?.toString() ?? '',
					pos: p.position ?? '',
					ft: p.height_in === null ? '' : String(Math.floor(p.height_in / 12)),
					inch: p.height_in === null ? '' : String(p.height_in % 12),
					lb: p.weight_lb?.toString() ?? ''
				};
				clip[p.id] = { link: p.highlight_youtube_id ? `https://youtu.be/${p.highlight_youtube_id}` : '', title: p.highlight_title ?? '' };
			}
			for (const a of agents) draft[a.registration_id] ??= { num: '', pos: '', note: '' };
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

	function inches(e: Edit): number | null {
		if (!e.ft.trim() && !e.inch.trim()) return null;
		return Number(e.ft || 0) * 12 + Number(e.inch || 0);
	}

	async function saveDetails(p: Player) {
		error = null;
		const e = edit[p.id];
		try {
			await api('PUT', `/api/v1/admin/roster/${p.id}`, {
				jersey_number: e.num.trim() ? Number(e.num) : null,
				position: e.pos || null,
				height_in: inches(e),
				weight_lb: e.lb.trim() ? Number(e.lb) : null
			});
			message = `${p.full_name} saved.`;
			await load();
		} catch (err) {
			error = explain(err);
		}
	}

	// Highlight clip on the player's public card (adults only).
	let clip = $state<Record<string, { link: string; title: string }>>({});
	async function saveClip(p: Player) {
		error = null;
		const c = clip[p.id];
		try {
			await api('PUT', `/api/v1/admin/roster/${p.id}/highlight`, { link: c.link, title: c.title });
			message = `Highlight saved for ${p.full_name}.`;
			await load();
		} catch (err) {
			error = explain(err);
		}
	}
	async function removeClip(p: Player) {
		error = null;
		try {
			await api('DELETE', `/api/v1/admin/roster/${p.id}/highlight`);
			message = `Highlight removed for ${p.full_name}.`;
			await load();
		} catch (err) {
			error = explain(err);
		}
	}

	async function remove(p: Player) {
		if (!confirm(`Remove ${p.full_name} from the roster?`)) return;
		error = null;
		try {
			await api('DELETE', `/api/v1/admin/roster/${p.id}`);
			message = p.walk_on ? `${p.full_name} removed.` : `${p.full_name} removed. They're back in the free agent pool.`;
			await load();
		} catch (e) {
			error = explain(e);
		}
	}

	async function sendOffer(a: Agent) {
		error = null;
		const d = draft[a.registration_id];
		try {
			await api('POST', `/api/v1/admin/teams/${teamId}/offers`, {
				registration_id: a.registration_id,
				jersey_number: d.num.trim() ? Number(d.num) : null,
				position: d.pos || null,
				note: d.note.trim() || null
			});
			open = null;
			await load();
			message = `Offer sent to ${a.full_name}. They'll join once they say yes.`;
		} catch (e) {
			error = explain(e);
		}
	}

	async function addNow(a: Agent) {
		error = null;
		const d = draft[a.registration_id];
		if (!confirm(a.is_minor ? `Add ${a.full_name}? They're under 18, so they join once their parent or guardian approves.` : `Add ${a.full_name} to the team now?`)) return;
		try {
			const r = await api<{ status: string }>('POST', `/api/v1/admin/teams/${teamId}/players`, {
				registration_id: a.registration_id,
				jersey_number: d.num.trim() ? Number(d.num) : null,
				position: d.pos || null
			});
			open = null;
			await load();
			message =
				r.status === 'added'
					? `${a.full_name} is on the team. We've emailed them.`
					: `We've asked ${a.full_name}'s parent or guardian to approve. They join once they say yes.`;
		} catch (e) {
			error = explain(e);
		}
	}

	async function addWalkOn(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		walkBusy = true;
		try {
			await api('POST', `/api/v1/admin/teams/${teamId}/walk-ons`, {
				program_id: programId,
				full_name: walk.name,
				adult: walk.adult,
				jersey_number: walk.num.trim() ? Number(walk.num) : null,
				position: walk.pos || null
			});
			const name = walk.name.trim();
			walk = { name: '', num: '', pos: '', adult: false };
			await load();
			message = `${name} is on the team.`;
		} catch (err) {
			error = explain(err);
		} finally {
			walkBusy = false;
		}
	}

	/** What this request asks, in words. */
	const moveWhat = (m: Move) => (m.to_team ? `move from the ${m.from_team} to the ${m.to_team}` : `leave the ${m.from_team}`);
	/** Has this team already answered? */
	const ours = (m: Move) => (m.leaving ? m.from_ok : m.to_ok);
	/** Who is still to approve, in words. */
	function stillWaiting(m: Move): string {
		const left: string[] = [];
		if (!m.from_ok) left.push(m.from_team);
		if (m.to_team && !m.to_ok) left.push(m.to_team);
		if (m.needs_guardian && !m.guardian_ok) left.push('their parent or guardian');
		return left.length ? `Waiting for ${left.join(' and ')}.` : '';
	}
	const moveDone: Record<string, string> = { approved: 'Approved', declined: 'Turned down', cancelled: 'Cancelled by the player' };

	async function answerMove(m: Move, approve: boolean) {
		const ask = approve ? `Approve ${m.player_name}'s request to ${moveWhat(m)}?` : `Turn down ${m.player_name}'s request to ${moveWhat(m)}?`;
		if (!confirm(ask)) return;
		error = null;
		try {
			const r = await api<{ result: string }>('POST', `/api/v1/admin/teams/${teamId}/moves/${m.id}`, { approve });
			await load();
			message =
				r.result === 'approved'
					? `${m.player_name} has been moved.`
					: r.result === 'declined'
						? `You turned down ${m.player_name}'s request.`
						: `Approved for your team. ${stillWaiting(moves.find((x) => x.id === m.id) ?? m)}`;
		} catch (e) {
			error = explain(e);
		}
	}

	async function withdraw(o: Offer) {
		if (!confirm(`Take back the offer to ${o.full_name}?`)) return;
		error = null;
		try {
			await api('POST', `/api/v1/admin/offers/${o.id}/withdraw`, {});
			await load();
			message = `Offer to ${o.full_name} taken back.`;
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

{#if loading && !players.length && !agents.length}
	<div class="skeleton" style="height: 5rem"></div>
{:else}
	<h3>On the team ({players.length})</h3>
	{#if !players.length}<p>No players yet. Add someone from the free agent pool below, or add a walk-on.</p>{/if}
	<ul class="rows">
		{#each players as p (p.id)}
			{@render playerRow(p, edit[p.id])}
		{/each}
	</ul>

	<details class="walk-on">
		<summary>Add a walk-on</summary>
		<p class="sub">For a player who hasn't signed up on the website. They won't get emails or have an account. Players under 18 need to sign up with a parent or guardian instead.</p>
		<form onsubmit={addWalkOn}>
			<label class="field">Player's full name <input bind:value={walk.name} maxlength="80" autocomplete="off" required /></label>
			<div class="edits">
				<label class="jersey">Jersey <input inputmode="numeric" maxlength="2" bind:value={walk.num} aria-label="Walk-on jersey number" /></label>
				<label class="jersey">Position
					<select bind:value={walk.pos} aria-label="Walk-on position">
						{#each positions as [v, label] (v)}<option value={v}>{label}</option>{/each}
					</select>
				</label>
			</div>
			<label class="check"><input type="checkbox" bind:checked={walk.adult} /> This player is 18 or older</label>
			<div class="buttons">
				<button class="btn btn-action small" type="submit" disabled={walkBusy || !walk.name.trim() || !walk.adult}>{walkBusy ? 'Adding…' : 'Add walk-on'}</button>
			</div>
		</form>
	</details>

	{#if moves.length}
		<h3>Move requests</h3>
		<p class="sub">Players asking to leave this team or join it. They move once every team (and a parent or guardian for players under 18) approves.</p>
		<ul class="rows">
			{#each moves as m (m.id)}
				<li class="row">
					<div>
						<strong>{m.player_name} wants to {moveWhat(m)}</strong>
						{#if m.note}<span class="sub">“{m.note}”</span>{/if}
						<span class="sub">
							{#if m.status === 'pending'}{ours(m) ? 'You approved. ' : ''}{stillWaiting(m)}{:else}{moveDone[m.status] ?? m.status}{/if}
						</span>
					</div>
					{#if m.status === 'pending' && !ours(m)}
						<div class="buttons">
							<button class="btn btn-gold small" onclick={() => answerMove(m, true)}>Approve</button>
							<button class="btn btn-quiet small" onclick={() => answerMove(m, false)}>Turn down</button>
						</div>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}

	{#if offers.length}
		<h3>Offers you've sent</h3>
		<ul class="rows">
			{#each offers as o (o.id)}
				<li class="row">
					<div>
						<strong>{o.full_name}</strong>
						<span class="sub">
							{offerStatus(o)}{o.jersey_number !== null ? `, #${o.jersey_number}` : ''}{o.position ? `, ${positionName(o.position)}` : ''}
						</span>
					</div>
					{#if o.status === 'pending'}<button class="btn btn-quiet small" onclick={() => withdraw(o)}>Take back</button>{/if}
				</li>
			{/each}
		</ul>
	{/if}

	<h3>Free agent pool ({agents.length})</h3>
	<p class="sub">Everyone signed up for this season who isn't on a team. Make an offer and they choose, or add them straight away and we'll email them. Players under 18 join once their parent or guardian approves.</p>
	{#if !agents.length}<p>Everyone who finished signing up is on a team.</p>{/if}
	<ul class="rows">
		{#each agents as a (a.registration_id)}
			<li class="row agent">
				<div>
					<strong>{a.full_name}</strong>
					<span class="sub">
						{[sizeLabel(a.height_in, a.weight_lb), a.is_minor ? 'Under 18: parent or guardian consented' : ''].filter(Boolean).join('. ')}
					</span>
				</div>
				{#if a.offered}
					<span class="tag">Offer sent</span>
				{:else if open === a.registration_id}
					{@render offerForm(a, draft[a.registration_id])}
				{:else}
					<div class="buttons">
						<button class="btn btn-gold small" onclick={() => openForm(a, 'add')}>Add to team</button>
						<button class="btn btn-quiet small" onclick={() => openForm(a, 'offer')}>Make an offer</button>
					</div>
				{/if}
			</li>
		{/each}
	</ul>
{/if}

{#snippet offerForm(a: Agent, d: Draft)}
	<form class="offer" onsubmit={(e) => { e.preventDefault(); if (mode === 'add') addNow(a); else sendOffer(a); }}>
		<label class="jersey">Jersey <input inputmode="numeric" maxlength="2" bind:value={d.num} aria-label="Jersey number to offer {a.full_name}" /></label>
		<label class="jersey">Position
			<select bind:value={d.pos} aria-label="Position to offer {a.full_name}">
				{#each positions as [v, label] (v)}<option value={v}>{label}</option>{/each}
			</select>
		</label>
		{#if mode === 'offer'}
			<label class="field note">A short note (optional)
				<input maxlength="300" bind:value={d.note} placeholder="We'd love you at guard." />
			</label>
		{/if}
		<div class="buttons">
			<button class="btn btn-action small" type="submit">{mode === 'add' ? (a.is_minor ? 'Ask parent to approve' : 'Add now') : 'Send offer'}</button>
			<button class="btn btn-quiet small" type="button" onclick={() => (open = null)}>Cancel</button>
		</div>
	</form>
{/snippet}

{#snippet playerRow(p: Player, e: Edit)}
	<li class="row player">
		<div>
			<strong>{p.jersey_number !== null ? `#${p.jersey_number} ` : ''}{p.full_name}</strong>
			{#if p.walk_on || !p.email}
				<span class="sub">Walk-on, no contact details</span>
			{:else}
				<span class="sub"><a href="mailto:{p.email}">{p.email}</a>, <a href="tel:{p.phone}">{p.phone}</a></span>
			{/if}
			{#if p.height_in !== null || p.weight_lb !== null}<span class="sub">{sizeLabel(p.height_in, p.weight_lb)}</span>{/if}
		</div>
		<div class="edits">
			<label class="jersey">Jersey <input inputmode="numeric" maxlength="2" bind:value={e.num} aria-label="Jersey number for {p.full_name}" /></label>
			<label class="jersey">Position
				<select bind:value={e.pos} aria-label="Position for {p.full_name}">
					{#each positions as [v, label] (v)}<option value={v}>{label}</option>{/each}
				</select>
			</label>
			<span class="jersey" role="group" aria-label="Height for {p.full_name}">Height
				<input inputmode="numeric" maxlength="1" bind:value={e.ft} aria-label="Feet" /> ft
				<input inputmode="numeric" maxlength="2" bind:value={e.inch} aria-label="Inches" /> in
			</span>
			<label class="jersey">Weight <input inputmode="numeric" maxlength="3" bind:value={e.lb} aria-label="Weight in pounds for {p.full_name}" /> lb</label>
		</div>
		<div class="buttons">
			<button class="btn btn-gold small" onclick={() => saveDetails(p)}>Save</button>
			<button class="btn btn-quiet small" onclick={() => remove(p)}>Remove</button>
		</div>
		{#if p.adult && clip[p.id]}
			<details class="clip" open={!!p.highlight_youtube_id}>
				<summary>Highlight clip {p.highlight_youtube_id ? '(set)' : ''}</summary>
				<p class="sub">A YouTube link that plays on {p.full_name}’s player card.</p>
				<div class="edits">
					<label class="field">YouTube link <input type="url" bind:value={clip[p.id].link} placeholder="https://youtu.be/..." /></label>
					<label class="field">Title <input bind:value={clip[p.id].title} maxlength="120" placeholder="Game-winner against Gary" /></label>
				</div>
				<div class="buttons">
					<button class="btn btn-gold small" disabled={!clip[p.id].link.trim() || !clip[p.id].title.trim()} onclick={() => saveClip(p)}>Save clip</button>
					{#if p.highlight_youtube_id}<button class="btn btn-quiet small" onclick={() => removeClip(p)}>Remove clip</button>{/if}
				</div>
			</details>
		{/if}
	</li>
{/snippet}

<style>
	.player,
	.agent {
		flex-wrap: wrap;
	}
	.edits,
	.offer {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-3);
		align-items: center;
	}
	.offer {
		flex-basis: 100%;
	}
	.note {
		flex: 1 1 16rem;
	}
	.buttons {
		display: flex;
		gap: var(--space-2);
	}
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
	.walk-on {
		border: 1px solid var(--line);
		border-radius: var(--radius-panel);
		padding: var(--space-2) var(--space-3);
	}
	.walk-on summary {
		min-height: 44px;
		display: flex;
		align-items: center;
		font-weight: 700;
		color: var(--gold);
		cursor: pointer;
	}
	.walk-on form {
		display: grid;
		gap: var(--space-3);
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
	.tag {
		font-size: var(--step--1);
		font-weight: 700;
	}
	.clip {
		flex-basis: 100%;
		display: grid;
		gap: var(--space-2);
	}
	.clip summary {
		cursor: pointer;
		color: var(--gold);
		font-weight: 700;
		min-height: 44px;
		display: flex;
		align-items: center;
	}
</style>

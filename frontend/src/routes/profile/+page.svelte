<script lang="ts">
	// A player's own profile: only they see it. Their team and record, season
	// stats, games ("are you in?" and results), the manager's team notes,
	// team offers (with history), offers to approve for a child under 18,
	// and height and weight.
	import AddToCalendar from '#lib/AddToCalendar.svelte';
	import { mapHref } from '#lib/calendar.ts';
	import { api, ApiError, botToken, loadMe, logOut } from '#lib/http.ts';
	import { gameHref, perGame, positionName, shortDay, teamHref, timeOf, type Line, type ScheduleGame } from '#lib/games.ts';
	import { ordinal, recordText } from '#lib/standings.ts';
	import { logoFor } from '#lib/teams.ts';
	import { goto } from '$app/navigation';
	import { onMount } from 'svelte';

	type MyTeam = { slug: string; name: string };
	type TeamPage = {
		team: { slug: string; name: string; accent_hex: string | null };
		program: { slug: string; name: string } | null;
		games_played: number;
		standing: { rank: number; of: number; wins: number; losses: number; ties: number } | null;
		roster: Line[];
		games: ScheduleGame[];
	};
	type InsideGame = { id: string; starts_at: string; venue: string; home: boolean; opponent: string | null; mine: 'in' | 'out' | null; my_note: string | null };
	type Note = { id: string; game_id: string | null; body: string; created_at: string };
	type Inside = { role: 'player' | 'manager'; me: string | null; names: { roster_id: string; full_name: string }[]; notes: Note[]; games: InsideGame[] };
	type TeamOffer = {
		id: string;
		team_name: string;
		team_slug: string;
		program_name: string;
		jersey_number: number | null;
		position: string | null;
		note: string | null;
		status: string;
		needs_guardian: boolean;
		waiting_for_guardian: boolean;
	};
	type KidOffer = {
		id: string;
		player_name: string;
		team_name: string;
		program_name: string;
		jersey_number: number | null;
		position: string | null;
		note: string | null;
		status: string;
		player_said_yes: boolean;
	};
	type BodyReply = { player: boolean; height_in: number | null; weight_lb: number | null; phone?: string | null };
	// Personal details shown only to the player.
	let email = $state('');
	let phone = $state<string | null>(null);
	let resetBusy = $state(false);
	let resetMsg = $state('');
	let resetError = $state('');
	/** +13095550141 → (309) 555-0141 */
	const phoneText = (p: string) => (/^\+1\d{10}$/.test(p) ? `(${p.slice(2, 5)}) ${p.slice(5, 8)}-${p.slice(8)}` : p);
	async function sendReset() {
		if (!email) return;
		resetBusy = true;
		resetMsg = '';
		resetError = '';
		try {
			await api('POST', '/api/v1/accounts/password-reset', { email, turnstile_token: botToken() });
			resetMsg = `We've sent a link to ${email}. Open it to choose a new password.`;
		} catch (e) {
			resetError = (e as ApiError).message;
		} finally {
			resetBusy = false;
		}
	}
	// Asking to leave the team or move to another one (design §13i).
	type Move = {
		id: string;
		from_team: string;
		from_slug: string;
		to_team: string | null;
		to_slug: string | null;
		program_name: string;
		note: string | null;
		status: string;
		needs_guardian: boolean;
		from_ok: boolean;
		to_ok: boolean;
		guardian_ok: boolean;
		declined_by: string | null;
		created_at: string;
	};
	type KidMove = { id: string; player_name: string; from_team: string; to_team: string | null; note: string | null; status: string; guardian_ok: boolean; created_at: string };

	let loading = $state(true);
	let page = $state<TeamPage | null>(null);
	let inside = $state<Inside | null>(null);
	let offers = $state<TeamOffer[]>([]);
	let kidOffers = $state<KidOffer[]>([]);
	let msg = $state('');
	let error = $state('');
	let busy = $state('');
	let allGames = $state(false);

	let isPlayer = $state(false);
	let ft = $state('');
	let inch = $state('');
	let lb = $state('');
	let bodyMsg = $state('');
	let bodyError = $state('');

	let moves = $state<Move[]>([]);
	let kidMoves = $state<KidMove[]>([]);
	let allTeams = $state<{ slug: string; name: string }[]>([]);
	let moveTo = $state('');
	let moveNote = $state('');
	let openMove = $derived(moves.find((m) => m.status === 'pending') ?? null);
	let pastMoves = $derived(moves.filter((m) => m.status !== 'pending'));
	let otherTeams = $derived(allTeams.filter((t) => t.slug !== page?.team.slug));
	const moveWhat = (m: { from_team: string; to_team: string | null }) => (m.to_team ? `Move from the ${m.from_team} to the ${m.to_team}` : `Leave the ${m.from_team}`);
	const declinedWho: Record<string, string> = { from_team: 'your team', to_team: 'the new team', guardian: 'your parent or guardian' };
	const moveDone = (m: Move) =>
		m.status === 'approved' ? 'Approved' : m.status === 'cancelled' ? 'You cancelled it' : `Turned down by ${declinedWho[m.declined_by ?? ''] ?? 'a manager'}`;

	let mine = $derived(page?.roster.find((l) => l.roster_id === inside?.me) ?? null);
	let fullName = $derived(inside?.names.find((n) => n.roster_id === inside?.me)?.full_name ?? mine?.name ?? '');
	let results = $derived((page?.games ?? []).filter((g) => g.status === 'final').reverse().slice(0, 5));
	let pending = $derived(offers.filter((o) => o.status === 'pending'));
	let past = $derived(offers.filter((o) => o.status !== 'pending'));
	const answered: Record<string, string> = { accepted: 'You said yes', declined: 'You said no', withdrawn: 'Taken back by the team' };
	const detail = (o: { program_name: string; jersey_number: number | null; position: string | null }) =>
		`${o.program_name}${o.jersey_number !== null ? `, #${o.jersey_number}` : ''}${o.position ? `, ${positionName[o.position] ?? ''}` : ''}`;

	function showBody(b: BodyReply) {
		isPlayer = b.player;
		phone = b.phone ?? null;
		ft = b.height_in === null ? '' : String(Math.floor(b.height_in / 12));
		inch = b.height_in === null ? '' : String(b.height_in % 12);
		lb = b.weight_lb?.toString() ?? '';
	}

	async function loadMoves() {
		const [m, k] = await Promise.all([
			api<{ moves: Move[]; teams: { slug: string; name: string }[] }>('GET', '/api/v1/me/moves', undefined, { noCache: true }).catch(() => ({ moves: [], teams: [] })),
			api<{ moves: KidMove[] }>('GET', '/api/v1/me/guardian-moves', undefined, { noCache: true }).catch(() => ({ moves: [] }))
		]);
		moves = m.moves;
		allTeams = m.teams;
		kidMoves = k.moves;
	}

	async function askMove(e: SubmitEvent) {
		e.preventDefault();
		if (!page) return;
		const target = otherTeams.find((t) => t.slug === moveTo);
		const ask = target
			? `Ask to move from the ${page.team.name} to the ${target.name}? Both teams' managers need to approve.`
			: `Ask to leave the ${page.team.name}? Your manager needs to approve. You'll go back to the free agent pool.`;
		if (!confirm(ask)) return;
		error = '';
		busy = 'move';
		try {
			await api('POST', '/api/v1/me/moves', { to_team: moveTo || null, note: moveNote.trim() || null });
			msg = 'Request sent. We’ve emailed the managers.';
			moveNote = '';
			moveTo = '';
		} catch (err) {
			error = (err as ApiError).fields?.[0]?.message ?? (err as ApiError).message;
		} finally {
			busy = '';
			await loadMoves();
		}
	}

	async function cancelMove(m: Move) {
		if (!confirm('Cancel this request?')) return;
		error = '';
		busy = m.id;
		try {
			await api('POST', `/api/v1/me/moves/${m.id}/cancel`, {});
			msg = 'Request cancelled.';
		} catch (err) {
			error = (err as ApiError).message;
		} finally {
			busy = '';
			await loadMoves();
		}
	}

	async function approveKidMove(m: KidMove, yes: boolean) {
		const what = m.to_team ? `move from the ${m.from_team} to the ${m.to_team}` : `leave the ${m.from_team}`;
		if (!confirm(`${yes ? 'Approve' : 'Turn down'} ${m.player_name}'s request to ${what}?`)) return;
		error = '';
		busy = m.id;
		try {
			const r = await api<{ result: string }>('POST', `/api/v1/me/guardian-moves/${m.id}`, { approve: yes });
			msg = r.result === 'approved' ? `${m.player_name} has been moved.` : r.result === 'declined' ? 'You turned it down.' : 'Approved. Still waiting for the team managers.';
		} catch (err) {
			error = (err as ApiError).message;
		} finally {
			busy = '';
			await loadMoves();
		}
	}

	async function loadOffers() {
		const [r, k] = await Promise.all([
			api<{ offers: TeamOffer[] }>('GET', '/api/v1/me/offers', undefined, { noCache: true }).catch(() => ({ offers: [] })),
			api<{ offers: KidOffer[] }>('GET', '/api/v1/me/guardian-offers', undefined, { noCache: true }).catch(() => ({ offers: [] }))
		]);
		offers = r.offers;
		kidOffers = k.offers;
	}

	/** The team this login plays on (not one it only manages). */
	async function loadTeam() {
		const gd = await api<{ teams: MyTeam[] }>('GET', '/api/v1/me/game-day', undefined, { noCache: true }).catch(() => ({ teams: [] }));
		for (const t of gd.teams) {
			const i = await api<Inside>('GET', `/api/v1/teams/${t.slug}/inside`, undefined, { noCache: true }).catch(() => null);
			if (i?.me) {
				inside = i;
				page = await api<TeamPage>('GET', `/api/v1/teams/${t.slug}`).catch(() => null);
				return;
			}
		}
		inside = null;
		page = null;
	}

	let myFeed = $state('');
	async function makeFeed() {
		try {
			myFeed = (await api<{ path: string }>('POST', '/api/v1/me/calendar', {})).path;
		} catch {
			myFeed = '';
		}
	}

	onMount(async () => {
		const me = await loadMe().catch(() => null);
		if (!me || me.two_step_needed) return goto('/login');
		email = me.email;
		api<{ reminders: boolean; announcements: boolean }>('GET', '/api/v1/me/email-prefs', undefined, { noCache: true })
			.then((p) => (prefs = p))
			.catch(() => undefined);
		const [b] = await Promise.all([
			api<BodyReply>('GET', '/api/v1/me/body', undefined, { noCache: true }).catch(() => ({ player: false, height_in: null, weight_lb: null })),
			loadOffers(),
			loadMoves(),
			loadTeam()
		]);
		showBody(b);
		loading = false;
	});

	let answerNote = $state<Record<string, string>>({});
	// Optional emails (game reminders, announcements). Schedule changes always send.
	let prefs = $state<{ reminders: boolean; announcements: boolean } | null>(null);
	let prefsSaved = $state('');
	async function savePrefs() {
		if (!prefs) return;
		prefsSaved = '';
		try {
			prefs = await api<{ reminders: boolean; announcements: boolean }>('PUT', '/api/v1/me/email-prefs', prefs);
			prefsSaved = 'Saved.';
		} catch (e) {
			error = (e as ApiError).message;
		}
	}
	async function say(g: InsideGame, status: 'in' | 'out') {
		error = '';
		busy = g.id;
		try {
			const r = await api<{ note: string | null }>('PUT', `/api/v1/games/${g.id}/availability`, { status, note: answerNote[g.id] ?? g.my_note ?? '' });
			navigator.vibrate?.(15);
			if (inside) inside.games = inside.games.map((x) => (x.id === g.id ? { ...x, mine: status, my_note: r.note } : x));
		} catch (e) {
			error = (e as ApiError).message;
		}
		busy = '';
	}

	async function answer(o: TeamOffer, accept: boolean) {
		const ask = o.needs_guardian
			? `Say yes to the ${o.team_name}? Your parent or guardian will be asked to approve before you join.`
			: `Join the ${o.team_name} for ${o.program_name}? Your other offers for this season will be turned down.`;
		if (accept && !confirm(ask)) return;
		error = '';
		busy = o.id;
		try {
			const r = await api<{ waiting_for_guardian: boolean }>('POST', `/api/v1/me/offers/${o.id}`, { accept });
			msg = !accept ? `You turned down the ${o.team_name}.` : r.waiting_for_guardian ? `You said yes. We've emailed your parent or guardian to approve.` : `Welcome to the ${o.team_name}!`;
			if (accept) await loadTeam();
		} catch (e) {
			error = (e as ApiError).fields?.[0]?.message ?? (e as ApiError).message;
		} finally {
			busy = '';
			await loadOffers();
		}
	}

	async function approve(o: KidOffer, yes: boolean) {
		if (yes && !confirm(`Let ${o.player_name} join the ${o.team_name} for ${o.program_name}?`)) return;
		error = '';
		busy = o.id;
		try {
			await api('POST', `/api/v1/me/guardian-offers/${o.id}`, { approve: yes });
			msg = yes ? `${o.player_name} is on the ${o.team_name}.` : `You turned down the ${o.team_name} for ${o.player_name}.`;
		} catch (e) {
			error = (e as ApiError).fields?.[0]?.message ?? (e as ApiError).message;
		} finally {
			busy = '';
			await loadOffers();
		}
	}

	async function saveBody(e: SubmitEvent) {
		e.preventDefault();
		bodyMsg = '';
		bodyError = '';
		const height = !ft.trim() && !inch.trim() ? null : Number(ft || 0) * 12 + Number(inch || 0);
		try {
			const b = await api<{ height_in: number | null; weight_lb: number | null }>('PUT', '/api/v1/me/body', {
				height_in: height,
				weight_lb: lb.trim() ? Number(lb) : null
			});
			showBody({ player: true, ...b });
			bodyMsg = 'Saved.';
		} catch (err) {
			const x = err as ApiError;
			bodyError = x.fields?.[0]?.message ?? x.message;
		}
	}

	const us = (g: ScheduleGame) => (g.home_slug === page?.team.slug ? g.home_score : g.away_score) ?? 0;
	const them = (g: ScheduleGame) => (g.home_slug === page?.team.slug ? g.away_score : g.home_score) ?? 0;
	const opp = (g: ScheduleGame) => (g.home_slug === page?.team.slug ? `vs ${g.away_team ?? 'TBA'}` : `at ${g.home_team}`);
</script>

<svelte:head>
	<title>Your profile | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="profile" style:--team={page?.team.accent_hex ?? 'var(--gold)'}>
	{#if loading}
		<div class="skeleton" style="height: 16rem" aria-busy="true"></div>
		<span class="visually-hidden">Loading your profile</span>
	{:else}
		<header class="head glass">
			{#if page && logoFor(page.team.slug)}<img src={logoFor(page.team.slug)} alt="" width="88" height="88" />{/if}
			<div>
				<h1>{fullName || 'Your profile'}</h1>
				{#if page}
					<p class="team-line">
						<a href={teamHref(page.team.slug)}>{page.team.name}</a>{mine?.number !== null && mine?.number !== undefined ? `, #${mine.number}` : ''}{mine?.position ? `, ${positionName[mine.position] ?? ''}` : ''}
					</p>
					{#if page.standing}
						<p class="sub">Team record <strong class="tabular">{recordText(page.standing)}</strong>, {ordinal(page.standing.rank)} of {page.standing.of}. <a href="/teams">Standings</a></p>
					{/if}
				{:else}
					<p class="sub">You’re not on a team yet. When a team sends you an offer, it shows up here.</p>
				{/if}
			</div>
		</header>

		{#if msg}<p class="notice good" role="status">{msg}</p>{/if}
		{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

		{#if pending.length}
			<section class="panel glass" aria-labelledby="offers-now">
				<h2 id="offers-now">Team offers waiting for you</h2>
				<ul class="list">
					{#each pending as o (o.id)}
						<li>
							<span>
								<strong>{o.team_name}</strong><br /><span class="sub">{detail(o)}</span>
								{#if o.note}<br /><span class="note">“{o.note}”</span>{/if}
								{#if o.waiting_for_guardian}<br /><span class="sub">You said yes. Waiting for your parent or guardian to approve.</span>{/if}
							</span>
							{#if o.waiting_for_guardian}
								<button class="btn btn-quiet" disabled={busy === o.id} onclick={() => answer(o, false)}>Decline</button>
							{:else}
								<span class="answer">
									<button class="btn btn-action" disabled={busy === o.id} onclick={() => answer(o, true)}>Accept</button>
									<button class="btn btn-quiet" disabled={busy === o.id} onclick={() => answer(o, false)}>Decline</button>
								</span>
							{/if}
						</li>
					{/each}
				</ul>
			</section>
		{/if}

		{#if kidOffers.length}
			<section class="panel glass" aria-labelledby="kid-offers">
				<h2 id="kid-offers">Approve team offers</h2>
				<p class="sub">Players under 18 join a team only once you approve.</p>
				<ul class="list">
					{#each kidOffers as o (o.id)}
						<li>
							<span>
								<strong>{o.player_name}: {o.team_name}</strong><br /><span class="sub">{detail(o)}</span>
								{#if o.note}<br /><span class="note">“{o.note}”</span>{/if}
							</span>
							{#if o.status === 'pending' && o.player_said_yes}
								<span class="answer">
									<button class="btn btn-action" disabled={busy === o.id} onclick={() => approve(o, true)}>Approve</button>
									<button class="btn btn-quiet" disabled={busy === o.id} onclick={() => approve(o, false)}>Decline</button>
								</span>
							{:else if o.status === 'pending'}
								<span class="sub">Waiting for {o.player_name} to answer</span>
							{:else}
								<span class="sub">{o.status === 'accepted' ? 'Approved' : o.status === 'declined' ? 'Turned down' : (answered[o.status] ?? o.status)}</span>
							{/if}
						</li>
					{/each}
				</ul>
			</section>
		{/if}

		{#if page && mine}
			<article class="gold-card season" aria-labelledby="season">
				<h2 id="season">Your season{page.program ? `: ${page.program.name}` : ''}</h2>
				<dl>
					<div><dt>Points</dt><dd class="tabular">{mine.points}</dd></div>
					<div><dt>Per game</dt><dd class="tabular">{perGame(mine.points, page.games_played)}</dd></div>
					<div><dt>3-pointers</dt><dd class="tabular">{mine.fg3}</dd></div>
					<div><dt>2-pointers</dt><dd class="tabular">{mine.fg2}</dd></div>
					<div><dt>Free throws</dt><dd class="tabular">{mine.ftm}</dd></div>
					<div><dt>Team games</dt><dd class="tabular">{page.games_played}</dd></div>
				</dl>
			</article>
		{/if}

		{#if inside}
			<section class="panel glass" aria-labelledby="coming-up">
				<h2 id="coming-up">Coming up</h2>
				{#if !inside.games.length}<p class="sub">No games coming up.</p>{/if}
				<ul class="list">
					{#each allGames ? inside.games : inside.games.slice(0, 3) as g (g.id)}
						<li>
							<span
								><strong>{shortDay(g.starts_at)}, {timeOf(g.starts_at)}: {g.home ? 'vs' : 'at'} {g.opponent ?? 'TBA'}</strong><br /><span class="sub"
									>{#if mapHref(g.venue)}<a href={mapHref(g.venue)} target="_blank" rel="noopener">{g.venue}</a>{:else}{g.venue}{/if}</span
								></span
							>
							<span class="answer">
								<button class={['btn', g.mine === 'in' ? 'btn-gold' : 'btn-quiet']} aria-pressed={g.mine === 'in'} disabled={busy === g.id} onclick={() => say(g, 'in')}>I’m in</button>
								<button class={['btn', g.mine === 'out' ? 'btn-gold' : 'btn-quiet']} aria-pressed={g.mine === 'out'} disabled={busy === g.id} onclick={() => say(g, 'out')}>I’m out</button>
								<label class="note-in field">
									<span class="visually-hidden">Note with your answer</span>
									<input value={answerNote[g.id] ?? g.my_note ?? ''} oninput={(e) => (answerNote[g.id] = e.currentTarget.value)} maxlength="80" placeholder="Add a note (optional)" />
								</label>
							</span>
						</li>
					{/each}
				</ul>
				<div class="mycal">
					{#if myFeed}
						<AddToCalendar path={myFeed} label="Add my games to my calendar" />
						<button class="btn btn-quiet small" onclick={makeFeed}>Make a new private link</button>
						<p class="sub">This link is private to you and follows you if you change teams. Making a new one stops the old one.</p>
					{:else}
						<button class="btn btn-quiet small" onclick={makeFeed}>Get my games calendar link</button>
					{/if}
				</div>
				{#if inside.games.length > 3}
					<button class="btn btn-quiet more" onclick={() => (allGames = !allGames)} aria-expanded={allGames}>
						{allGames ? 'Show fewer' : `Show all ${inside.games.length} games`}
					</button>
				{/if}
			</section>

			{#if prefs}
				<section class="panel glass" aria-labelledby="emails">
					<h2 id="emails">Emails</h2>
					<label class="switch"><input type="checkbox" bind:checked={prefs.reminders} onchange={savePrefs} /> Game reminders the day before, with one-tap I’m in / I’m out</label>
					<label class="switch"><input type="checkbox" bind:checked={prefs.announcements} onchange={savePrefs} /> News from the league and your team</label>
					<p class="sub">Emails about game changes, cancellations and your orders always come. {#if prefsSaved}<span role="status">{prefsSaved}</span>{/if}</p>
				</section>
			{/if}

			{#if results.length}
				<section class="panel glass" aria-labelledby="results">
					<h2 id="results">Recent results</h2>
					<ul class="results">
						{#each results as g (g.id)}
							<li>
								<a href={gameHref(g.id)}>
									<span>{shortDay(g.starts_at)}</span>
									<span class="opp">{opp(g)}</span>
									<span class={['tabular', 'wl', us(g) > them(g) ? 'won' : 'lost']}>{us(g) > them(g) ? 'W' : us(g) < them(g) ? 'L' : 'T'} {us(g)}–{them(g)}</span>
								</a>
							</li>
						{/each}
					</ul>
				</section>
			{/if}

			<section class="panel glass" aria-labelledby="notes">
				<h2 id="notes">Team messages</h2>
				{#if !inside.notes.length}<p class="sub">No messages from your manager yet.</p>{/if}
				<ul class="notes">
					{#each inside.notes as n (n.id)}
						<li><p class="note-body">{n.body}</p><p class="sub">{shortDay(n.created_at)}</p></li>
					{/each}
				</ul>
			</section>
		{/if}

		{#if kidMoves.length}
			<section class="panel glass" aria-labelledby="kid-moves">
				<h2 id="kid-moves">Approve team changes</h2>
				<ul class="list">
					{#each kidMoves as m (m.id)}
						<li>
							<span>
								<strong>{m.player_name}: {moveWhat(m)}</strong>
								{#if m.note}<br /><span class="note">“{m.note}”</span>{/if}
							</span>
							{#if m.status === 'pending' && !m.guardian_ok}
								<span class="answer">
									<button class="btn btn-action" disabled={busy === m.id} onclick={() => approveKidMove(m, true)}>Approve</button>
									<button class="btn btn-quiet" disabled={busy === m.id} onclick={() => approveKidMove(m, false)}>Decline</button>
								</span>
							{:else if m.status === 'pending'}
								<span class="sub">You approved. Waiting for the managers.</span>
							{:else}
								<span class="sub">{m.status === 'approved' ? 'Done' : m.status === 'cancelled' ? 'Cancelled' : 'Turned down'}</span>
							{/if}
						</li>
					{/each}
				</ul>
			</section>
		{/if}

		{#if page || moves.length}
			<section class="panel glass" aria-labelledby="moves">
				<h2 id="moves">Leave or move teams</h2>
				{#if openMove}
					<div class="move-open">
						<p><strong>{moveWhat(openMove)}</strong>{#if openMove.note}<br /><span class="note">“{openMove.note}”</span>{/if}</p>
						<ul class="steps" aria-label="Who has approved">
							<li class={[openMove.from_ok && 'done']}>{openMove.from_team}: {openMove.from_ok ? 'approved' : 'waiting'}</li>
							{#if openMove.to_team}<li class={[openMove.to_ok && 'done']}>{openMove.to_team}: {openMove.to_ok ? 'approved' : 'waiting'}</li>{/if}
							{#if openMove.needs_guardian}<li class={[openMove.guardian_ok && 'done']}>Your parent or guardian: {openMove.guardian_ok ? 'approved' : 'waiting'}</li>{/if}
						</ul>
						<button class="btn btn-quiet" disabled={busy === openMove.id} onclick={() => openMove && cancelMove(openMove)}>Cancel request</button>
					</div>
				{:else if page}
					<p class="sub">Your manager approves; for a move, the new team’s manager approves too. Points you’ve already scored stay with the {page.team.name}.</p>
					<form class="move-form" onsubmit={askMove}>
						<label class="field">What would you like to do?
							<select bind:value={moveTo}>
								<option value="">Leave the {page.team.name}</option>
								{#each otherTeams as t (t.slug)}<option value={t.slug}>Move to the {t.name}</option>{/each}
							</select>
						</label>
						<label class="field">Reason (optional, your managers see this)
							<input bind:value={moveNote} maxlength="300" />
						</label>
						<button class="btn btn-gold" disabled={busy === 'move'}>{busy === 'move' ? 'Sending…' : 'Send request'}</button>
					</form>
				{/if}
				{#if pastMoves.length}
					<ul class="list">
						{#each pastMoves as m (m.id)}
							<li><span><strong>{moveWhat(m)}</strong><br /><span class="sub">{shortDay(m.created_at)}</span></span><span class="sub">{moveDone(m)}</span></li>
						{/each}
					</ul>
				{/if}
			</section>
		{/if}

		{#if past.length}
			<section class="panel glass" aria-labelledby="offer-history">
				<h2 id="offer-history">Past team offers</h2>
				<ul class="list">
					{#each past as o (o.id)}
						<li><span><strong>{o.team_name}</strong><br /><span class="sub">{detail(o)}</span></span><span class="sub">{answered[o.status] ?? o.status}</span></li>
					{/each}
				</ul>
			</section>
		{/if}

		<section class="panel glass" aria-labelledby="details">
			<h2 id="details">Your details</h2>
			<p class="sub">Only you and your team’s coaches see your email and phone.</p>
			<dl class="details">
				<div><dt>Email</dt><dd>{email}</dd></div>
				<div><dt>Phone</dt><dd>{phone ? phoneText(phone) : 'Not on file'}</dd></div>
				<div><dt>Position</dt><dd>{mine?.position ? (positionName[mine.position] ?? mine.position) : page ? 'Not set yet. Your coach sets this.' : 'Not on a team yet'}</dd></div>
				<div><dt>Jersey</dt><dd>{mine?.number !== null && mine?.number !== undefined ? `#${mine.number}` : page ? 'Not set yet' : 'Not on a team yet'}</dd></div>
			</dl>
			<p class="sub">To change your email or phone, <a href="/contact">contact the league</a>.</p>

			<div class="password">
				<div>
					<h3>Password</h3>
					<p class="sub">We’ll email you a link to choose a new one.</p>
				</div>
				<button type="button" class="btn btn-gold" onclick={sendReset} disabled={resetBusy || !email}>{resetBusy ? 'Sending…' : 'Reset password'}</button>
			</div>
			{#if resetMsg}<p class="notice good" role="status">{resetMsg}</p>{/if}
			{#if resetError}<p class="notice bad" role="alert">{resetError}</p>{/if}
		</section>

		{#if isPlayer}
			<section class="panel glass" aria-labelledby="body">
				<h2 id="body">Your height and weight</h2>
				<p class="sub">Shown on your team page if you’re 18 or over. Your team can update these too.</p>
				<form class="body-form" onsubmit={saveBody}>
					<span class="pair" role="group" aria-label="Height">
						<label>Height <input inputmode="numeric" maxlength="1" bind:value={ft} aria-label="Feet" /></label> ft
						<input inputmode="numeric" maxlength="2" bind:value={inch} aria-label="Inches" /> in
					</span>
					<label class="pair">Weight <input inputmode="numeric" maxlength="3" bind:value={lb} aria-label="Weight in pounds" /> lb</label>
					<button class="btn btn-gold" type="submit">Save</button>
				</form>
				{#if bodyMsg}<p class="notice good" role="status">{bodyMsg}</p>{/if}
				{#if bodyError}<p class="notice bad" role="alert">{bodyError}</p>{/if}
			</section>
		{/if}

		<div class="leave-row">
			<a class="sub" href="/account">Account settings, orders and fees</a>
			<button type="button" class="btn btn-quiet" onclick={async () => { await logOut(); await goto('/'); }}>Log out</button>
		</div>
	{/if}
</section>

<style>
	.mycal {
		display: grid;
		gap: var(--space-2);
		justify-items: start;
		margin-top: var(--space-3);
	}
	.profile {
		margin: var(--space-6) auto 0;
		max-width: 52rem;
		display: grid;
		gap: var(--space-4);
	}
	.head {
		display: flex;
		gap: var(--space-4);
		align-items: center;
		padding: var(--card-pad);
		border-radius: var(--radius-panel);
		border-left: 4px solid var(--team);
	}
	/* Space under the name so its descenders (the "y" in "Your profile") clear the line below. */
	.head > div {
		display: grid;
		gap: var(--space-2);
		min-width: 0;
	}
	.head img {
		border-radius: 50%;
		box-shadow: 0 0 0 3px var(--team);
		flex: none;
	}
	h1 {
		font-size: var(--step-3);
		color: var(--gold);
	}
	.team-line {
		font-weight: 700;
		font-size: var(--step-1);
	}
	.team-line a {
		color: var(--chalk);
	}
	h2 {
		font-size: var(--step-1);
		color: var(--gold);
		margin: 0;
	}
	.sub {
		color: var(--muted);
		font-size: var(--step--1);
	}
	.panel {
		border-radius: var(--radius-panel);
		padding: var(--card-pad);
		display: grid;
		gap: var(--space-3);
	}
	.season {
		display: grid;
		gap: var(--space-3);
	}
	.season h2 {
		color: var(--ink);
	}
	.season dl {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(7rem, 1fr));
		gap: var(--space-2);
	}
	.season dt {
		font-size: var(--step--1);
		color: var(--ink-soft);
	}
	.season dd {
		font-size: var(--step-2);
		font-weight: 800;
		color: var(--ink);
	}
	.list,
	.results,
	.notes {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-2);
	}
	.list li {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		gap: var(--space-3);
		align-items: center;
		padding: var(--space-3);
		border: 1px solid var(--line);
		border-radius: 12px;
		background: rgb(10 10 10 / 0.4);
	}
	.answer {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.answer :global(.btn),
	.list li > :global(.btn) {
		white-space: nowrap;
	}
	.note {
		font-style: italic;
	}
	.more {
		justify-self: start;
	}
	.move-open {
		display: grid;
		gap: var(--space-3);
		justify-items: start;
	}
	.steps {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-1);
	}
	.steps li::before {
		content: '○ ';
		color: var(--muted);
	}
	.steps li.done::before {
		content: '✓ ';
		color: var(--gold);
	}
	.move-form {
		display: grid;
		gap: var(--space-3);
		max-width: 32rem;
	}
	.move-form button {
		justify-self: start;
	}
	.results a {
		display: grid;
		grid-template-columns: 6.5rem 1fr auto;
		gap: var(--space-3);
		align-items: center;
		min-height: 44px;
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--line);
		border-radius: 12px;
		color: var(--chalk);
		text-decoration: none;
	}
	.results a:hover,
	.results a:focus-visible {
		border-color: var(--gold);
	}
	.opp {
		font-weight: 600;
	}
	.wl {
		font-weight: 800;
	}
	.won {
		color: var(--gold);
	}
	.notes li {
		border-left: 3px solid var(--gold);
		padding-left: var(--space-3);
	}
	.note-body {
		white-space: pre-line;
	}
	.body-form {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-3);
		align-items: center;
	}
	.pair {
		display: flex;
		gap: var(--space-2);
		align-items: center;
	}
	.pair input {
		width: 3.5rem;
		min-height: 44px;
	}
	@media (max-width: 480px) {
		.list li {
			grid-template-columns: 1fr;
		}
		.head img {
			width: 64px;
			height: 64px;
		}
	}
	.details {
		display: grid;
		gap: 0;
		margin: 0;
	}
	.details div {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: var(--space-1) var(--space-3);
		padding: var(--space-2) 0;
		border-bottom: 1px solid var(--line);
	}
	.details dt {
		color: var(--muted);
	}
	.details dd {
		margin: 0;
		font-weight: 600;
		overflow-wrap: anywhere;
		text-align: right;
	}
	.password {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		padding-top: var(--space-2);
	}
	.password > div {
		display: grid;
		gap: var(--space-1);
	}
	.password h3 {
		font-size: var(--step-0);
		color: var(--chalk);
	}
	.leave-row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
	}
	.leave-row a {
		color: var(--gold);
	}
	.note-in {
		flex-basis: 100%;
	}
	.note-in input {
		width: 100%;
		min-height: 40px;
	}
	.switch {
		display: flex;
		gap: var(--space-2);
		align-items: flex-start;
		min-height: 44px;
		cursor: pointer;
	}
	.switch input {
		width: 22px;
		height: 22px;
		accent-color: var(--gold);
		flex: none;
		margin-top: 2px;
	}
</style>

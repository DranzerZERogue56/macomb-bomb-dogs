<script lang="ts">
	// A team: roster and stat sheet for everyone; for the team's own players,
	// whole names, the manager's notes, their own season and "are you in?";
	// for managers, posting notes and seeing who's in.
	import AddToCalendar from '#lib/AddToCalendar.svelte';
	import { mapHref, teamFeed } from '#lib/calendar.ts';
	import StatTable from '#lib/StatTable.svelte';
	import { api, ApiError, loadMe } from '#lib/http.ts';
	import { gameHref, isSlug, param, perGame, scoreHref, shortDay, statusWord, timeOf, type Line, type ScheduleGame } from '#lib/games.ts';
	import { logoFor } from '#lib/teams.ts';
	import { ordinal, pctText, recordText } from '#lib/standings.ts';
	import { onMount } from 'svelte';
	import News from '#lib/News.svelte';
	import Files from '#lib/Files.svelte';
	import { loadFiles, type Doc } from '#lib/files.ts';
	import { loadNews, type Post } from '#lib/news.ts';

	type Page = {
		team: { slug: string; name: string; accent_hex: string | null };
		program: { slug: string; name: string } | null;
		games_played: number;
		standing: { rank: number; of: number; wins: number; losses: number; ties: number; pct: number | null; behind_halves: number } | null;
		roster: Line[];
		games: ScheduleGame[];
	};
	type Note = { id: string; game_id: string | null; body: string; created_at: string };
	type InsideGame = {
		id: string;
		starts_at: string;
		venue: string;
		home: boolean;
		opponent: string | null;
		mine: 'in' | 'out' | null;
		my_note: string | null;
		in_count: number;
		out_count: number;
		in?: string[];
		out?: string[];
		/** Coaches: each player's note, by roster entry. */
		answer_notes?: Record<string, string>;
	};
	type Inside = {
		role: 'player' | 'manager';
		me: string | null;
		team_id: string;
		names: { roster_id: string; full_name: string }[];
		notes: Note[];
		games: InsideGame[];
	};

	let slug = $state('');
	let news = $state<Post[]>([]);
	let docs = $state<Doc[]>([]);
	let page = $state<Page | null>(null);
	let inside = $state<Inside | null>(null);
	let missing = $state(false);
	let failed = $state(false);
	let saving = $state('');
	let error = $state('');
	let noteBody = $state('');
	let noteGame = $state('');
	let scoring = $state<Set<string>>(new Set());

	let names = $derived(Object.fromEntries((inside?.names ?? []).map((n) => [n.roster_id, n.full_name])));
	let mine = $derived(page?.roster.find((l) => l.roster_id === inside?.me) ?? null);
	let upcoming = $derived((page?.games ?? []).filter((g) => g.status === 'scheduled' || g.status === 'live' || g.status === 'postponed'));
	let results = $derived((page?.games ?? []).filter((g) => g.status === 'final').reverse());
	let manager = $derived(inside?.role === 'manager');
	const nameOf = (roster: string) => names[roster] ?? page?.roster.find((l) => l.roster_id === roster)?.name ?? 'A player';

	async function loadInside() {
		inside = await api<Inside>('GET', `/api/v1/teams/${slug}/inside`, undefined, { noCache: true }).catch(() => null);
	}

	onMount(async () => {
		slug = param('slug');
		if (!isSlug(slug)) {
			missing = true;
			return;
		}
		try {
			page = await api<Page>('GET', `/api/v1/teams/${slug}`);
		} catch (e) {
			if (e instanceof ApiError && e.status === 404) missing = true;
			else failed = true;
			return;
		}
		loadFiles(slug)
			.then((f) => (docs = f))
			.catch(() => {});
		loadNews(slug)
			.then((p) => (news = p.slice(0, 5)))
			.catch(() => {});
		const who = await loadMe().catch(() => null);
		if (!who || who.two_step_needed) return;
		await loadInside();
		const r = await api<{ scoring: { id: string }[] }>('GET', '/api/v1/me/game-day').catch(() => null);
		scoring = new Set((r?.scoring ?? []).map((g) => g.id));
	});

	// A short note with the answer ("Running 10 minutes late").
	let answerNote = $state<Record<string, string>>({});
	const withNote = (g: InsideGame, id: string) => (g.answer_notes?.[id] ? `${nameOf(id)} (“${g.answer_notes[id]}”)` : nameOf(id));

	async function answer(g: InsideGame, status: 'in' | 'out') {
		error = '';
		saving = g.id;
		try {
			await api('PUT', `/api/v1/games/${g.id}/availability`, { status, note: answerNote[g.id] ?? g.my_note ?? '' });
			navigator.vibrate?.(15);
			await loadInside();
		} catch (e) {
			error = (e as ApiError).message;
		}
		saving = '';
	}

	async function postNote(e: SubmitEvent) {
		e.preventDefault();
		if (!inside) return;
		error = '';
		saving = 'note';
		try {
			await api('POST', `/api/v1/admin/teams/${inside.team_id}/notes`, { body: noteBody, game_id: noteGame || null });
			noteBody = '';
			noteGame = '';
			await loadInside();
		} catch (err) {
			const a = err as ApiError;
			error = a.code === 'two_step_needed' ? 'Log in again with your two-step code to post notes.' : (a.fields[0]?.message ?? a.message);
		}
		saving = '';
	}

	async function deleteNote(n: Note) {
		if (!confirm('Delete this note for the whole team?')) return;
		error = '';
		try {
			await api('DELETE', `/api/v1/admin/notes/${n.id}`);
			await loadInside();
		} catch (err) {
			const a = err as ApiError;
			error = a.code === 'two_step_again' ? 'For safety, log out and log in again with your two-step code, then delete the note.' : a.message;
		}
	}

	const opponentOf = (g: ScheduleGame) => (g.home_slug === slug ? (g.away_team ?? 'TBA') : g.home_team);
	const ourScore = (g: ScheduleGame) => (g.home_slug === slug ? g.home_score : g.away_score);
	const theirScore = (g: ScheduleGame) => (g.home_slug === slug ? g.away_score : g.home_score);
	const noteGameLabel = (id: string | null) => {
		const g = inside?.games.find((x) => x.id === id);
		return g ? `For ${shortDay(g.starts_at)} ${g.home ? 'vs' : 'at'} ${g.opponent ?? 'TBA'}` : '';
	};
</script>

<svelte:head>
	<title>{page?.team.name ?? 'Team'} | LBA</title>
	<meta name="description" content="Roster, stats and schedule for this Liberty Basketball Association team." />
</svelte:head>

<section class="page" style:--team={page?.team.accent_hex ?? 'var(--gold)'}>
	{#if missing}
		<h1>Team not found</h1>
		<p>We don’t have a team at that address. <a href="/schedule">See the schedule</a>.</p>
	{:else if failed}
		<p class="notice bad" role="alert">We couldn’t load this team. Please try again in a moment.</p>
	{:else if !page}
		<div class="skeleton" style="height: 14rem" aria-busy="true"></div>
	{:else}
		<header class="head">
			{#if logoFor(page.team.slug)}<img src={logoFor(page.team.slug)} alt="" width="96" height="96" />{/if}
			<div>
				<h1>{page.team.name}</h1>
				{#if page.standing}
					<p class="record">
						<strong class="tabular">{recordText(page.standing)}</strong>
						<span>{ordinal(page.standing.rank)} of {page.standing.of}</span>
						<span class="sub tabular">{pctText(page.standing.pct)}</span>
						<a href="/teams">Standings</a>
					</p>
				{/if}
				<p class="sub">{page.program?.name ?? 'No season yet'}{page.games_played ? `, ${page.games_played} ${page.games_played === 1 ? 'game' : 'games'} played` : ''}</p>
				{#if manager}<p class="badge">You manage this team</p>{:else if inside}<p class="badge">You play for this team</p>{/if}
			</div>
		</header>

		{#if error}<p class="notice bad" role="alert">{error}</p>{/if}

		{#if mine}
			<article class="gold-card season" aria-labelledby="your-season">
				<h2 id="your-season">Your season</h2>
				<dl>
					<div><dt>Points</dt><dd class="tabular">{mine.points}</dd></div>
					<div><dt>Per game</dt><dd class="tabular">{perGame(mine.points, page.games_played)}</dd></div>
					<div><dt>3-pointers</dt><dd class="tabular">{mine.fg3}</dd></div>
					<div><dt>Free throws</dt><dd class="tabular">{mine.ftm}</dd></div>
				</dl>
			</article>
		{/if}

		{#if inside}
			<section class="panel glass" aria-labelledby="next-up">
				<h2 id="next-up">{manager ? 'Who’s in' : 'Are you in?'}</h2>
				{#if !inside.games.length}<p class="sub">No upcoming games.</p>{/if}
				<ul class="rows">
					{#each inside.games as g (g.id)}
						<li class="row">
							<div>
								<strong>{shortDay(g.starts_at)}, {timeOf(g.starts_at)}: {g.home ? 'vs' : 'at'} {g.opponent ?? 'TBA'}</strong>
								<span class="sub">
									{#if mapHref(g.venue)}<a href={mapHref(g.venue)} target="_blank" rel="noopener">{g.venue}</a>{:else}{g.venue}{/if}. {g.in_count} in, {g.out_count} out.
								</span>
								{#if manager && (g.in?.length || g.out?.length)}
									<span class="sub">In: {g.in?.map((id) => withNote(g, id)).join(', ') || 'nobody yet'}</span>
									<span class="sub">Out: {g.out?.map((id) => withNote(g, id)).join(', ') || 'nobody'}</span>
								{/if}
							</div>
							<div class="actions">
								{#if inside.me}
									<button class={['btn', 'small', g.mine === 'in' ? 'btn-gold' : 'btn-quiet']} aria-pressed={g.mine === 'in'} disabled={saving === g.id} onclick={() => answer(g, 'in')}>I’m in</button>
									<button class={['btn', 'small', g.mine === 'out' ? 'btn-gold' : 'btn-quiet']} aria-pressed={g.mine === 'out'} disabled={saving === g.id} onclick={() => answer(g, 'out')}>I’m out</button>
									<label class="note-in field">
										<span class="visually-hidden">Note with your answer</span>
										<input value={answerNote[g.id] ?? g.my_note ?? ''} oninput={(e) => (answerNote[g.id] = e.currentTarget.value)} maxlength="80" placeholder="Add a note (optional)" />
									</label>
								{/if}
								{#if scoring.has(g.id)}<a class="btn btn-action small" href={scoreHref(g.id)}>Scorebook</a>{/if}
							</div>
						</li>
					{/each}
				</ul>
			</section>

			<section class="panel glass" aria-labelledby="notes">
				<h2 id="notes">Team notes</h2>
				{#if manager}
					<form class="note-form" onsubmit={postNote}>
						<label class="field">Note for the team (only the team sees this)
							<textarea bind:value={noteBody} maxlength="1000" rows="3" required></textarea>
						</label>
						<label class="field">About a game (optional)
							<select bind:value={noteGame}>
								<option value="">The whole season</option>
								{#each inside.games as g (g.id)}<option value={g.id}>{shortDay(g.starts_at)} {g.home ? 'vs' : 'at'} {g.opponent ?? 'TBA'}</option>{/each}
							</select>
						</label>
						<button class="btn btn-action small" disabled={saving === 'note'}>{saving === 'note' ? 'Posting…' : 'Post note'}</button>
					</form>
				{/if}
				{#if !inside.notes.length}<p class="sub">No notes from the manager yet.</p>{/if}
				<ul class="notes">
					{#each inside.notes as n (n.id)}
						<li>
							<p class="note-body">{n.body}</p>
							<p class="sub">{shortDay(n.created_at)}{n.game_id ? `. ${noteGameLabel(n.game_id)}` : ''}</p>
							{#if manager}<button class="btn btn-quiet small" onclick={() => deleteNote(n)}>Delete</button>{/if}
						</li>
					{/each}
				</ul>
			</section>
		{/if}

		{#if news.length}
			<section class="panel glass" aria-labelledby="announcements">
				<h2 id="announcements">Announcements</h2>
				<News posts={news} />
			</section>
		{/if}

		{#if docs.length}
			<section class="panel glass" aria-labelledby="documents">
				<h2 id="documents">Documents</h2>
				<Files files={docs} showTeam />
			</section>
		{/if}

		<h2>Roster and stats</h2>
		<StatTable caption="{page.program?.name ?? 'Season'} stats" lines={page.roster} games={page.games_played} {names} me={inside?.me ?? null} />
		{#if manager}<p class="sub"><a href="/admin">Change numbers, positions and the roster in the admin area</a>.</p>{/if}

		<h2>Games</h2>
		<AddToCalendar path={teamFeed(slug)} label={`Add ${page.team.name} games to your calendar`} />
		{#if !page.games.length}<p class="sub">No games scheduled yet.</p>{/if}
		<ul class="rows">
			{#each upcoming as g (g.id)}
				<li>
					<a class="game-row" href={gameHref(g.id)}>
						<span>{shortDay(g.starts_at)}</span>
						<span class="opp">{g.home_slug === slug ? 'vs' : 'at'} {opponentOf(g)}</span>
						<span>{#if g.status === 'live'}<span class="live">Live</span> {ourScore(g)}–{theirScore(g)}{:else if statusWord[g.status]}{statusWord[g.status]}{:else}{timeOf(g.starts_at)}{/if}</span>
					</a>
				</li>
			{/each}
			{#each results as g (g.id)}
				<li>
					<a class="game-row" href={gameHref(g.id)}>
						<span>{shortDay(g.starts_at)}</span>
						<span class="opp">{g.home_slug === slug ? 'vs' : 'at'} {opponentOf(g)}</span>
						<span class="tabular">{(ourScore(g) ?? 0) > (theirScore(g) ?? 0) ? 'W' : (ourScore(g) ?? 0) < (theirScore(g) ?? 0) ? 'L' : 'T'} {ourScore(g)}–{theirScore(g)}</span>
					</a>
				</li>
			{/each}
		</ul>
		<p><a href="/schedule?team={slug}">Full schedule</a></p>
	{/if}
</section>

<style>
	.page {
		margin-top: var(--space-6);
		display: grid;
		gap: var(--space-4);
	}
	.head {
		display: flex;
		gap: var(--space-4);
		align-items: center;
	}
	.head img {
		border-radius: 50%;
		box-shadow: 0 0 0 3px var(--team);
	}
	h1 {
		font-size: var(--step-3);
		color: var(--gold);
	}
	h2 {
		font-size: var(--step-2);
		color: var(--gold);
		margin-top: var(--space-2);
	}
	.sub {
		color: var(--muted);
		font-size: var(--step--1);
	}
	.record {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1) var(--space-3);
		align-items: baseline;
		margin-top: var(--space-1);
	}
	.record strong {
		color: var(--chalk);
		font-size: var(--step-2);
		font-weight: 800;
	}
	.record a {
		font-size: var(--step--1);
	}
	.badge {
		display: inline-block;
		margin-top: var(--space-2);
		padding: 2px 10px;
		border-radius: 999px;
		border: 1px solid var(--gold);
		color: var(--gold);
		font-size: var(--step--1);
	}
	.season h2 {
		color: var(--ink);
		margin: 0;
	}
	.season {
		display: grid;
		gap: var(--space-3);
	}
	.season dl {
		display: grid;
		grid-template-columns: repeat(4, 1fr);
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
	.panel {
		border-radius: var(--radius-panel);
		padding: var(--card-pad);
		display: grid;
		gap: var(--space-3);
	}
	.panel h2 {
		margin: 0;
	}
	.rows {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-2);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: var(--space-3);
		align-items: center;
		padding: var(--space-3) 0;
		border-top: 1px solid var(--line);
	}
	.row > div:first-child {
		display: grid;
		gap: var(--space-1);
		flex: 1 1 16rem;
	}
	.actions {
		display: flex;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.note-form {
		display: grid;
		gap: var(--space-3);
	}
	.note-form button {
		justify-self: start;
	}
	.notes {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-3);
	}
	.notes li {
		border-left: 3px solid var(--gold);
		padding-left: var(--space-3);
		display: grid;
		gap: var(--space-1);
		justify-items: start;
	}
	.note-body {
		white-space: pre-line;
	}
	.game-row {
		display: grid;
		grid-template-columns: 6.5rem 1fr auto;
		gap: var(--space-3);
		padding: var(--space-3) var(--space-4);
		border-radius: var(--radius-btn);
		background: var(--panel);
		border: 1px solid var(--line);
		color: var(--chalk);
		text-decoration: none;
		min-height: 44px;
		align-items: center;
	}
	.game-row:hover,
	.game-row:focus-visible {
		border-color: var(--gold);
	}
	.opp {
		font-weight: 600;
	}
	.live {
		background: var(--red);
		color: #fff;
		border-radius: 6px;
		padding: 1px 6px;
		font-size: var(--step--1);
		font-weight: 700;
	}
	@media (max-width: 420px) {
		.season dl {
			grid-template-columns: repeat(2, 1fr);
		}
	}
	.note-in {
		flex-basis: 100%;
	}
	.note-in input {
		width: 100%;
		min-height: 40px;
	}
</style>

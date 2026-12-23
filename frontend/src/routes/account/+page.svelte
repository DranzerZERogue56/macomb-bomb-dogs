<script lang="ts">
	import OrderSummary, { statusLabel, type Order } from '#lib/OrderSummary.svelte';
	import { pay } from '#lib/cart.svelte.ts';
	import { api, ApiError, dollars, loadMe, newKey, type Me } from '#lib/http.ts';
	import { goto } from '$app/navigation';
	import { scoreHref, shortDay, teamHref, timeOf } from '#lib/games.ts';
	import { onMount } from 'svelte';

	type MyTeam = { slug: string; name: string };
	type ScoringGame = { id: string; starts_at: string; status: string; home_team: string; away_team: string | null };
	let myTeams = $state<MyTeam[]>([]);
	let scoring = $state<ScoringGame[]>([]);
	type Fee = { registration_id: string; program_name: string; player_name: string; fee_cents: number };
	let me = $state<Me | null>(null);
	let loading = $state(true);
	let fees = $state<Fee[]>([]);
	let orders = $state<Order[]>([]);
	let payError = $state('');
	let paying = $state('');
	const keys: Record<string, string> = {};

	// Team offers: the player decides. Nobody joins a team until they say yes.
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
	// Offers to a player under 18, for their parent or guardian to approve.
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
	let kidOffers = $state<KidOffer[]>([]);
	let kidMsg = $state('');
	let kidError = $state('');
	const positionName: Record<string, string> = {
		point_guard: 'Point guard',
		shooting_guard: 'Shooting guard',
		small_forward: 'Small forward',
		power_forward: 'Power forward',
		center: 'Center'
	};
	const answered: Record<string, string> = { accepted: 'You said yes', declined: 'You said no', withdrawn: 'Taken back' };
	let offers = $state<TeamOffer[]>([]);
	let offerMsg = $state('');
	let offerError = $state('');
	let answering = $state('');

	// Height and weight: shown on team pages for players 18 and over.
	let isPlayer = $state(false);
	let ft = $state('');
	let inch = $state('');
	let lb = $state('');
	let bodyMsg = $state('');
	let bodyError = $state('');
	type BodyReply = { player: boolean; height_in: number | null; weight_lb: number | null };
	function showBody(b: BodyReply) {
		isPlayer = b.player;
		ft = b.height_in === null ? '' : String(Math.floor(b.height_in / 12));
		inch = b.height_in === null ? '' : String(b.height_in % 12);
		lb = b.weight_lb?.toString() ?? '';
	}

	async function loadOffers() {
		const [r, k] = await Promise.all([
			api<{ offers: TeamOffer[] }>('GET', '/api/v1/me/offers', undefined, { noCache: true }).catch(() => ({ offers: [] })),
			api<{ offers: KidOffer[] }>('GET', '/api/v1/me/guardian-offers', undefined, { noCache: true }).catch(() => ({ offers: [] }))
		]);
		offers = r.offers;
		kidOffers = k.offers;
	}

	async function approve(o: KidOffer, yes: boolean) {
		if (yes && !confirm(`Let ${o.player_name} join the ${o.team_name} for ${o.program_name}?`)) return;
		kidError = '';
		answering = o.id;
		try {
			await api('POST', `/api/v1/me/guardian-offers/${o.id}`, { approve: yes });
			kidMsg = yes ? `${o.player_name} is on the ${o.team_name}.` : `You turned down the ${o.team_name} for ${o.player_name}.`;
		} catch (e) {
			kidError = (e as ApiError).fields?.[0]?.message ?? (e as ApiError).message;
		} finally {
			answering = '';
			await loadOffers();
		}
	}

	async function answer(o: TeamOffer, accept: boolean) {
		const ask = o.needs_guardian
			? `Say yes to the ${o.team_name}? Your parent or guardian will be asked to approve before you join.`
			: `Join the ${o.team_name} for ${o.program_name}? Your other offers for this season will be turned down.`;
		if (accept && !confirm(ask)) return;
		offerError = '';
		answering = o.id;
		try {
			const r = await api<{ waiting_for_guardian: boolean }>('POST', `/api/v1/me/offers/${o.id}`, { accept });
			offerMsg = !accept
				? `You turned down the ${o.team_name}.`
				: r.waiting_for_guardian
					? `You said yes. We've emailed your parent or guardian to approve.`
					: `Welcome to the ${o.team_name}!`;
			await loadOffers();
			if (accept) {
				const gd = await api<{ teams: MyTeam[]; scoring: ScoringGame[] }>('GET', '/api/v1/me/game-day', undefined, { noCache: true }).catch(() => null);
				if (gd) myTeams = gd.teams;
			}
		} catch (e) {
			offerError = (e as ApiError).fields?.[0]?.message ?? (e as ApiError).message;
			await loadOffers();
		} finally {
			answering = '';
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
	const placed = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', year: 'numeric', timeZone: 'America/Detroit' });

	onMount(async () => {
		me = await loadMe().catch(() => null);
		loading = false;
		if (!me) await goto('/login');
		else if (me.two_step_needed) await goto('/login');
		else {
			const [f, o, gd, b] = await Promise.all([
				api<{ fees: Fee[] }>('GET', '/api/v1/me/fees').catch(() => ({ fees: [] })),
				api<{ orders: Order[] }>('GET', '/api/v1/orders', undefined, { noCache: true }).catch(() => ({ orders: [] })),
				api<{ teams: MyTeam[]; scoring: ScoringGame[] }>('GET', '/api/v1/me/game-day').catch(() => ({ teams: [], scoring: [] })),
				api<BodyReply>('GET', '/api/v1/me/body', undefined, { noCache: true }).catch(() => ({ player: false, height_in: null, weight_lb: null })),
				loadOffers()
			]);
			showBody(b);
			myTeams = gd.teams;
			scoring = gd.scoring;
			fees = f.fees;
			orders = o.orders.filter((x) => x.status !== 'expired');
		}
	});

	async function payFee(f: Fee) {
		payError = '';
		paying = f.registration_id;
		keys[f.registration_id] ??= newKey();
		try {
			await pay([{ kind: 'registration_fee', registration_id: f.registration_id }], keys[f.registration_id]);
		} catch (e) {
			payError = (e as ApiError).fields?.[0]?.message ?? (e as ApiError).message;
			delete keys[f.registration_id];
		} finally {
			paying = '';
		}
	}

	async function logOut() {
		await api('POST', '/api/v1/session/end').catch(() => undefined);
		await goto('/');
	}
</script>

<svelte:head>
	<title>Your account | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page wide">
	<div class="form-panel glass">
		<h1>Your account</h1>
		{#if loading || !me}
			<div class="skeleton" style="height: 6rem"></div>
		{:else}
			<p>Logged in as <strong>{me.email}</strong>.</p>
			{#if me.two_step_enabled}
				<p class="notice good">Two-step login is on. You have {me.recovery_codes_left} recovery codes left.</p>
			{:else if me.is_admin}
				<p class="notice bad">Admins must turn on two-step login before using the admin area.</p>
			{/if}
			{#if offers.length}
				<h2>Team offers</h2>
				{#if offerMsg}<p class="notice good" role="status">{offerMsg}</p>{/if}
				{#if offerError}<p class="notice bad" role="alert">{offerError}</p>{/if}
				<ul class="list">
					{#each offers as o (o.id)}
						<li>
							<span>
								<strong>{o.team_name}</strong><br />
								<span class="sub">
									{o.program_name}{o.jersey_number !== null ? `, #${o.jersey_number}` : ''}{o.position ? `, ${positionName[o.position] ?? ''}` : ''}
								</span>
								{#if o.note}<br /><span class="note">“{o.note}”</span>{/if}
								{#if o.waiting_for_guardian}<br /><span class="sub">You said yes. Waiting for your parent or guardian to approve.</span>{/if}
							</span>
							{#if o.waiting_for_guardian}
								<button class="btn btn-quiet" disabled={answering === o.id} onclick={() => answer(o, false)}>Decline</button>
							{:else if o.status === 'pending'}
								<span class="answer">
									<button class="btn btn-action" disabled={answering === o.id} onclick={() => answer(o, true)}>Accept</button>
									<button class="btn btn-quiet" disabled={answering === o.id} onclick={() => answer(o, false)}>Decline</button>
								</span>
							{:else}
								<span class="sub">{answered[o.status] ?? o.status}</span>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
			{#if kidOffers.length}
				<h2>Approve team offers</h2>
				<p class="sub">Players under 18 join a team only once you approve.</p>
				{#if kidMsg}<p class="notice good" role="status">{kidMsg}</p>{/if}
				{#if kidError}<p class="notice bad" role="alert">{kidError}</p>{/if}
				<ul class="list">
					{#each kidOffers as o (o.id)}
						<li>
							<span>
								<strong>{o.player_name}: {o.team_name}</strong><br />
								<span class="sub">
									{o.program_name}{o.jersey_number !== null ? `, #${o.jersey_number}` : ''}{o.position ? `, ${positionName[o.position] ?? ''}` : ''}
								</span>
								{#if o.note}<br /><span class="note">“{o.note}”</span>{/if}
							</span>
							{#if o.status === 'pending' && o.player_said_yes}
								<span class="answer">
									<button class="btn btn-action" disabled={answering === o.id} onclick={() => approve(o, true)}>Approve</button>
									<button class="btn btn-quiet" disabled={answering === o.id} onclick={() => approve(o, false)}>Decline</button>
								</span>
							{:else if o.status === 'pending'}
								<span class="sub">Waiting for {o.player_name} to answer</span>
							{:else}
								<span class="sub">{o.status === 'accepted' ? 'Approved' : (answered[o.status] ?? o.status).replace('You said no', 'Turned down')}</span>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
			{#if myTeams.length}
				<h2>Your teams</h2>
				<ul class="list">
					{#each myTeams as t (t.slug)}
						<li><span><strong>{t.name}</strong></span><a class="btn btn-gold" href={teamHref(t.slug)}>Team page</a></li>
					{/each}
				</ul>
			{/if}
			{#if scoring.length}
				<h2>Games you keep score for</h2>
				<ul class="list">
					{#each scoring as g (g.id)}
						<li>
							<span><strong>{g.home_team} vs {g.away_team ?? 'TBA'}</strong><br /><span class="sub">{shortDay(g.starts_at)}, {timeOf(g.starts_at)}{g.status === 'live' ? ': live now' : ''}</span></span>
							<a class="btn btn-action" href={scoreHref(g.id)}>Scorebook</a>
						</li>
					{/each}
				</ul>
			{/if}
			{#if isPlayer}
				<h2>Your height and weight</h2>
				<p class="sub">Shown on your team page if you're 18 or over. Your team can update these too.</p>
				<form class="body" onsubmit={saveBody}>
					<span class="pair" role="group" aria-label="Height">
						<label>Height <input inputmode="numeric" maxlength="1" bind:value={ft} aria-label="Feet" /></label> ft
						<input inputmode="numeric" maxlength="2" bind:value={inch} aria-label="Inches" /> in
					</span>
					<label class="pair">Weight <input inputmode="numeric" maxlength="3" bind:value={lb} aria-label="Weight in pounds" /> lb</label>
					<button class="btn btn-gold" type="submit">Save</button>
				</form>
				{#if bodyMsg}<p class="notice good" role="status">{bodyMsg}</p>{/if}
				{#if bodyError}<p class="notice bad" role="alert">{bodyError}</p>{/if}
			{/if}
			{#if fees.length}
				<h2>Sign-up fees to pay</h2>
				<ul class="list">
					{#each fees as f (f.registration_id)}
						<li>
							<span><strong>{f.program_name}</strong><br /><span class="sub">for {f.player_name}</span></span>
							<button class="btn btn-action" disabled={paying === f.registration_id} onclick={() => payFee(f)}>
								{paying === f.registration_id ? 'Opening checkout…' : `Pay ${dollars(f.fee_cents)}`}
							</button>
						</li>
					{/each}
				</ul>
				{#if payError}<p class="notice bad" role="alert">{payError}</p>{/if}
			{/if}
			{#if orders.length}
				<h2>Your orders</h2>
				<ul class="orders">
					{#each orders as o (o.id)}
						<li>
							<details>
								<summary><span>{placed.format(new Date(o.created_at))}: {statusLabel[o.status]}</span><span class="tabular">{dollars(o.total_cents)}</span></summary>
								<OrderSummary order={o} />
							</details>
						</li>
					{/each}
				</ul>
			{/if}
			<div class="form-actions">
				{#if me.is_admin && me.two_step_enabled}<a class="btn btn-action" href="/admin">Open the admin area</a>{/if}
				<a class="btn btn-quiet" href="/account/two-step">{me.two_step_enabled ? 'Two-step login' : 'Turn on two-step login'}</a>
				<button class="btn btn-quiet" onclick={logOut}>Log out</button>
			</div>
		{/if}
	</div>
</section>

<style>
	.list,
	.orders {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-2);
	}
	/* Words on the left, the button(s) in a right-hand column, so every
	   button lines up and never drops under the text. */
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
		gap: var(--space-2);
	}
	.list li > :global(.btn),
	.answer :global(.btn) {
		white-space: nowrap;
		justify-self: end;
	}
	.note {
		font-style: italic;
	}
	.body {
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
	.sub {
		color: var(--muted);
		font-size: var(--step--1);
	}
	details {
		border: 1px solid var(--line);
		border-radius: 12px;
		background: rgb(10 10 10 / 0.4);
		padding: 0 var(--space-3);
	}
	details[open] {
		padding-bottom: var(--space-3);
	}
	summary {
		display: flex;
		justify-content: space-between;
		gap: var(--space-3);
		min-height: 48px;
		align-items: center;
		cursor: pointer;
		font-weight: 700;
	}
	summary:focus-visible {
		outline: 2px solid var(--gold);
		outline-offset: 2px;
	}
</style>

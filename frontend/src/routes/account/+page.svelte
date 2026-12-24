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

	const placed = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', year: 'numeric', timeZone: 'America/Detroit' });

	onMount(async () => {
		me = await loadMe().catch(() => null);
		loading = false;
		if (!me) await goto('/login');
		else if (me.two_step_needed) await goto('/login');
		else {
			const [f, o, gd] = await Promise.all([
				api<{ fees: Fee[] }>('GET', '/api/v1/me/fees').catch(() => ({ fees: [] })),
				api<{ orders: Order[] }>('GET', '/api/v1/orders', undefined, { noCache: true }).catch(() => ({ orders: [] })),
				api<{ teams: MyTeam[]; scoring: ScoringGame[] }>('GET', '/api/v1/me/game-day').catch(() => ({ teams: [], scoring: [] }))
			]);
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
		localStorage.removeItem('lba:signed-in');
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
			<p class="profile-link"><a class="btn btn-gold" href="/profile">Your profile</a> <span class="sub">Stats, games, team offers and team messages</span></p>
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
	.list li > :global(.btn) {
		white-space: nowrap;
		justify-self: end;
	}
	.profile-link {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2) var(--space-3);
		align-items: center;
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

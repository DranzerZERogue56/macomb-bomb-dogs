<script lang="ts">
	// Events: tryouts, camps and clinics that are open for sign-ups (design §13j).
	// Seasons sign up on /signup; each event links there with itself picked.
	import { api, dollars } from '#lib/http.ts';
	import { dayOf } from '#lib/games.ts';
	import { onMount } from 'svelte';

	type Kind = 'tryout' | 'camp' | 'clinic';
	type Program = {
		id: string;
		kind: string;
		name: string;
		starts_on: string;
		registration_closes_at: string;
		fee_cents: number;
		spots_left: number | null;
		capacity: number | null;
		venue: string | null;
		details: string | null;
	};

	const groups: { kind: Kind; title: string; blurb: string }[] = [
		{ kind: 'tryout', title: 'Tryouts', blurb: 'Earn a spot on a team.' },
		{ kind: 'camp', title: 'Camps', blurb: 'A few days of coaching and games.' },
		{ kind: 'clinic', title: 'Clinics', blurb: 'One session on one skill.' }
	];

	let events = $state<Program[] | null>(null);
	let failed = $state(false);
	let shown = $state<Kind | 'all'>('all');

	onMount(async () => {
		try {
			const r = await api<{ programs: Program[] }>('GET', '/api/v1/programs');
			events = r.programs.filter((p) => p.kind !== 'season').sort((a, b) => a.starts_on.localeCompare(b.starts_on));
		} catch {
			failed = true;
		}
	});

	// starts_on is a plain date ("2027-03-13"); read it at noon UTC so it never slips a day.
	const startDay = new Intl.DateTimeFormat('en-US', { weekday: 'long', month: 'long', day: 'numeric', year: 'numeric', timeZone: 'UTC' });
	const startText = (d: string) => startDay.format(new Date(`${d}T12:00:00Z`));
	const of = (kind: Kind) => (events ?? []).filter((e) => e.kind === kind);
	const spotsText = (n: number | null) => (n === null ? 'Open spots' : n === 0 ? 'Full' : `${n} spot${n === 1 ? '' : 's'} left`);
</script>

<svelte:head>
	<title>Tryouts, camps and clinics | LBA</title>
	<meta name="description" content="Upcoming Liberty Basketball Association tryouts, camps and clinics, with dates, prices and sign-up." />
</svelte:head>

<section class="page">
	<header>
		<h1>Events</h1>
		<p class="sub">Tryouts, camps and clinics open for sign-up. Looking for the season? <a href="/signup">Sign up for the season</a>.</p>
	</header>

	{#if failed}
		<p class="notice bad" role="alert">We couldn’t load the events. Please try again in a moment.</p>
	{:else if !events}
		<div class="skeleton" style="height: 16rem" aria-busy="true"></div>
		<span class="visually-hidden">Loading events</span>
	{:else if !events.length}
		<div class="empty glass">
			<h2>No events open right now</h2>
			<p class="sub">New tryouts, camps and clinics show up here as soon as sign-ups open.</p>
		</div>
	{:else}
		<div class="chips" role="group" aria-label="Show">
			<button type="button" aria-pressed={shown === 'all'} onclick={() => (shown = 'all')}>All</button>
			{#each groups as g (g.kind)}
				{#if of(g.kind).length}
					<button type="button" aria-pressed={shown === g.kind} onclick={() => (shown = g.kind)}>{g.title}</button>
				{/if}
			{/each}
		</div>

		<div class="groups">
		{#each groups as g (g.kind)}
			{#if of(g.kind).length && (shown === 'all' || shown === g.kind)}
				<section class="group" aria-labelledby="h-{g.kind}">
					<h2 id="h-{g.kind}">{g.title}</h2>
					<p class="sub">{g.blurb}</p>
					<ul class="cards">
						{#each of(g.kind) as e (e.id)}
							<li class="card glass">{@render card(e)}</li>
						{/each}
					</ul>
				</section>
			{/if}
		{/each}
		</div>
	{/if}
</section>

{#snippet bar(capacity: number, left: number)}
	<div class="fill" role="meter" aria-valuemin="0" aria-valuemax={capacity} aria-valuenow={capacity - left} aria-label="{capacity - left} of {capacity} spots taken">
		<span style:width="{Math.min(100, Math.round(((capacity - left) / capacity) * 100))}%"></span>
	</div>
{/snippet}

{#snippet card(e: Program)}
	<h3>{e.name}</h3>
	<p class="when">{startText(e.starts_on)}</p>
	{#if e.venue}<p class="where">Where: {e.venue}</p>{/if}
	{#if e.details}<p class="details">{e.details}</p>{/if}
	<dl>
		<div><dt>Price</dt><dd class="price tabular">{e.fee_cents === 0 ? 'Free' : dollars(e.fee_cents)}</dd></div>
		<div><dt>Spots</dt><dd class="tabular">{spotsText(e.spots_left)}</dd></div>
		<div><dt>Sign up by</dt><dd>{dayOf(e.registration_closes_at)}</dd></div>
	</dl>
	{#if e.capacity && e.spots_left !== null}
		{@render bar(e.capacity, e.spots_left)}
	{/if}
	{#if e.spots_left === 0}
		<p class="sub">This one is full.</p>
	{:else}
		<a class="btn btn-action" href="/signup?program={encodeURIComponent(e.id)}">Book a spot</a>
	{/if}
{/snippet}

<style>
	.fill {
		height: 8px;
		border-radius: 4px;
		background: rgb(255 255 255 / 0.12);
		overflow: hidden;
		margin-bottom: var(--space-2);
	}
	.fill span {
		display: block;
		height: 100%;
		background: var(--gold);
		border-radius: inherit;
		transform-origin: left;
		animation: grow 700ms cubic-bezier(0.2, 0.7, 0.2, 1) both;
	}
	@keyframes grow {
		from {
			transform: scaleX(0);
		}
	}
	.page {
		margin-top: var(--space-6);
		display: grid;
		gap: var(--space-4);
	}
	header {
		display: grid;
		gap: var(--space-1);
	}
	h1 {
		font-size: var(--step-3);
		color: var(--gold);
	}
	h2 {
		font-size: var(--step-2);
		color: var(--gold);
	}
	.sub {
		color: var(--muted);
		font-size: var(--step--1);
	}
	.sub a {
		color: var(--gold);
	}
	.empty {
		border-radius: var(--radius-panel);
		padding: var(--card-pad);
		display: grid;
		gap: var(--space-1);
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1);
	}
	.chips button {
		min-height: 44px;
		padding: 0 var(--space-3);
		border-radius: 999px;
		border: 1px solid var(--line);
		background: transparent;
		color: var(--chalk);
		font: inherit;
		font-weight: 600;
		cursor: pointer;
	}
	.chips button[aria-pressed='true'] {
		background: var(--gold);
		border-color: var(--gold);
		color: #000;
	}
	.groups {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 20rem), 1fr));
		gap: var(--space-4) var(--space-3);
		align-items: start;
	}
	.group {
		display: grid;
		align-content: start;
		gap: var(--space-2);
	}
	.cards {
		list-style: none;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 20rem), 1fr));
		gap: var(--space-3);
	}
	.card {
		padding: var(--card-pad);
		border-radius: var(--radius-panel);
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	h3 {
		font-size: var(--step-1);
		color: var(--chalk);
	}
	.when {
		color: var(--gold);
		font-weight: 700;
	}
	.where,
	.details {
		color: var(--muted);
	}
	dl {
		display: grid;
		gap: var(--space-1);
		margin: 0;
	}
	dl div {
		display: flex;
		justify-content: space-between;
		gap: var(--space-2);
		border-bottom: 1px solid var(--line);
		padding-bottom: var(--space-1);
	}
	dt {
		color: var(--muted);
	}
	dd {
		margin: 0;
		font-weight: 600;
		text-align: right;
	}
	.price {
		color: var(--gold);
		font-size: var(--step-1);
		font-weight: 800;
	}
	.card .btn {
		margin-top: auto;
		align-self: start;
	}
</style>

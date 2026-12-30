<script lang="ts">
	// Calendar: a month or a week of games. Clashes (a team twice in a day, or
	// one gym double-booked) are worked out by the server and flagged in red.
	import type { ApiError } from '#lib/http.ts';
	import { gameHref } from '#lib/games.ts';
	import { addDays, clashWords, explain, loadCalendar, startOfDay, timeAt, ymdOf, type CalGame, type Clash } from './shared.svelte.ts';
	import { onMount } from 'svelte';

	let view = $state<'month' | 'week'>('month');
	let anchor = $state(new Date());
	let games = $state<CalGame[]>([]);
	let clashes = $state<Clash[]>([]);
	let loading = $state(true);
	let error = $state<ApiError | null>(null);
	let open = $state<string | null>(null);

	/** The days shown: whole weeks, Sunday first. */
	const days = $derived.by(() => {
		let first: Date;
		let count: number;
		if (view === 'week') {
			first = addDays(startOfDay(ymdOf(anchor)), -anchor.getDay());
			count = 7;
		} else {
			const start = new Date(anchor.getFullYear(), anchor.getMonth(), 1);
			first = addDays(start, -start.getDay());
			const end = new Date(anchor.getFullYear(), anchor.getMonth() + 1, 0);
			const last = addDays(end, 6 - end.getDay());
			count = Math.round((last.getTime() - first.getTime()) / 86400000) + 1;
		}
		return Array.from({ length: count }, (_, i) => ymdOf(addDays(first, i)));
	});

	const clashing = $derived(new Set(clashes.flatMap((c) => [c.first, c.second])));
	const byDay = $derived.by(() => {
		const m = new Map<string, CalGame[]>();
		for (const g of games) m.set(g.day, [...(m.get(g.day) ?? []), g]);
		return m;
	});
	const named = (id: string) => {
		const g = games.find((x) => x.id === id);
		return g ? `${g.home_team} vs ${g.away_team ?? 'TBA'} (${timeAt(g.starts_at)}, ${g.venue})` : 'a game';
	};
	const title = $derived(
		view === 'month'
			? anchor.toLocaleDateString('en-US', { month: 'long', year: 'numeric' })
			: `Week of ${startOfDay(days[0]).toLocaleDateString('en-US', { month: 'long', day: 'numeric' })}`
	);
	const thisMonth = (ymd: string) => view === 'week' || Number(ymd.slice(5, 7)) === anchor.getMonth() + 1;
	const today = ymdOf(new Date());

	async function load() {
		loading = true;
		error = null;
		try {
			// A day either side, since the server sorts games into days by league time.
			const r = await loadCalendar(addDays(startOfDay(days[0]), -1), addDays(startOfDay(days[days.length - 1]), 2));
			games = r.games;
			clashes = r.clashes;
		} catch (e) {
			error = explain(e);
		}
		loading = false;
	}
	onMount(load);

	function move(n: number) {
		anchor = view === 'week' ? addDays(anchor, 7 * n) : new Date(anchor.getFullYear(), anchor.getMonth() + n, 1);
		open = null;
		load();
	}
	function setView(v: 'month' | 'week') {
		view = v;
		load();
	}
</script>

<h2>Calendar</h2>
<div class="bar">
	<div class="form-actions">
		<button class="btn btn-quiet small" onclick={() => move(-1)}>Back</button>
		<button class="btn btn-quiet small" onclick={() => { anchor = new Date(); load(); }}>Today</button>
		<button class="btn btn-quiet small" onclick={() => move(1)}>Next</button>
	</div>
	<div class="switch" role="group" aria-label="Show">
		<button class={['btn small', view === 'month' ? 'btn-gold' : 'btn-quiet']} aria-pressed={view === 'month'} onclick={() => setView('month')}>Month</button>
		<button class={['btn small', view === 'week' ? 'btn-gold' : 'btn-quiet']} aria-pressed={view === 'week'} onclick={() => setView('week')}>Week</button>
	</div>
</div>
<h3>{title}</h3>
{#if error}<p class="notice bad" role="alert">{error.message}</p>{/if}

{#if clashes.length}
	<div class="clashes" role="status">
		<strong>{clashes.length === 1 ? '1 clash' : `${clashes.length} clashes`} to sort out</strong>
		<ul>
			{#each clashes as c, i (i)}
				<li>{clashWords[c.kind]}: {named(c.first)} and {named(c.second)}.</li>
			{/each}
		</ul>
	</div>
{/if}

<div class={['cal', view, loading && 'dim']}>
	{#each ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'] as d (d)}<div class="dow" aria-hidden="true">{d}</div>{/each}
	{#each days as ymd (ymd)}
		<div class={['day', !thisMonth(ymd) && 'other', ymd === today && 'today', !byDay.has(ymd) && 'empty']}>
			<span class="date">{startOfDay(ymd).toLocaleDateString('en-US', { weekday: 'short', month: 'short', day: 'numeric' })}</span>
			{#each byDay.get(ymd) ?? [] as g (g.id)}
				<button
					class={['game', g.status, clashing.has(g.id) && 'clash']}
					aria-expanded={open === g.id}
					onclick={() => (open = open === g.id ? null : g.id)}
				>
					<span class="t">{timeAt(g.starts_at)}</span>
					<span>{g.home_team} vs {g.away_team ?? 'TBA'}</span>
					{#if clashing.has(g.id)}<span class="flag">Clash</span>{/if}
					{#if g.status === 'postponed' || g.status === 'cancelled'}<span class="flag quiet">{g.status === 'postponed' ? 'Postponed' : 'Cancelled'}</span>{/if}
				</button>
				{#if open === g.id}
					<div class="more">
						<span>{g.venue}</span>
						{#if g.home_score !== null}<span>{g.home_score} to {g.away_score ?? 0}{g.status === 'final' ? ', final' : ''}</span>{/if}
						<a href={gameHref(g.id)}>Game page</a>
					</div>
				{/if}
			{/each}
		</div>
	{/each}
</div>

<style>
	.bar {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: var(--space-2);
	}
	.switch {
		display: flex;
		gap: var(--space-2);
	}
	.clashes {
		border: 1px solid var(--red);
		border-radius: 12px;
		padding: var(--space-3);
		background: rgb(94 3 3 / 0.35);
	}
	.clashes ul {
		margin: var(--space-2) 0 0;
		padding-left: var(--space-4);
		display: grid;
		gap: var(--space-1);
	}
	.cal {
		display: grid;
		grid-template-columns: repeat(7, minmax(0, 1fr));
		gap: 4px;
	}
	.dim {
		opacity: 0.6;
	}
	.dow {
		font-size: var(--step--1);
		color: var(--muted);
		text-align: center;
	}
	.day {
		min-height: 6rem;
		padding: var(--space-1);
		border: 1px solid var(--line);
		border-radius: 8px;
		background: rgb(10 10 10 / 0.4);
		display: flex;
		flex-direction: column;
		gap: 4px;
		min-width: 0;
	}
	.day.other {
		opacity: 0.45;
	}
	.day.today {
		border-color: var(--gold);
	}
	.date {
		font-size: var(--step--1);
		color: var(--muted);
	}
	.date {
		/* Only the number on wide screens; the full date on phones (one column). */
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.game {
		font: inherit;
		font-size: var(--step--1);
		text-align: left;
		color: var(--chalk);
		background: rgb(220 160 78 / 0.15);
		border: 1px solid transparent;
		border-radius: 6px;
		padding: 4px 6px;
		display: grid;
		gap: 2px;
		cursor: pointer;
		min-height: 44px;
		overflow-wrap: anywhere;
	}
	.game.live {
		background: rgb(194 10 11 / 0.35);
	}
	.game.postponed,
	.game.cancelled {
		text-decoration: line-through;
		opacity: 0.7;
	}
	.game.clash {
		border-color: var(--red);
		box-shadow: inset 0 0 0 1px var(--red);
	}
	.game:focus-visible {
		outline: 2px solid var(--gold);
		outline-offset: 1px;
	}
	.t {
		font-weight: 800;
		font-variant-numeric: tabular-nums;
	}
	.flag {
		justify-self: start;
		font-size: 0.75em;
		font-weight: 800;
		color: #fff;
		background: var(--red);
		border-radius: 999px;
		padding: 0 6px;
		text-decoration: none;
	}
	.flag.quiet {
		background: var(--line);
	}
	.more {
		display: grid;
		gap: 2px;
		font-size: var(--step--1);
		padding: 0 6px 4px;
	}
	.more a {
		color: var(--gold);
	}
	/* Phones: one day per row, and empty days hidden, so it reads like a list. */
	@media (max-width: 40rem) {
		.cal {
			grid-template-columns: 1fr;
		}
		.dow,
		.day.empty,
		.day.other {
			display: none;
		}
		.day {
			min-height: 0;
		}
	}
</style>

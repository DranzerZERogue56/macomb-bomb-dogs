<script lang="ts">
	import CartBar from '#lib/CartBar.svelte';
	import Qty from '#lib/Qty.svelte';
	import { add } from '#lib/cart.svelte.ts';
	import { api, dollars } from '#lib/http.ts';
	import { onMount } from 'svelte';

	type TicketGame = {
		game_id: string;
		starts_at: string;
		venue: string;
		home_team: string;
		away_team: string | null;
		price_cents: number;
		max_per_order: number;
		sold_out: boolean;
	};
	let games = $state<TicketGame[] | null>(null);
	let failed = $state(false);
	let qty = $state<Record<string, number>>({});
	let added = $state('');

	const when = new Intl.DateTimeFormat('en-US', {
		weekday: 'long',
		month: 'long',
		day: 'numeric',
		hour: 'numeric',
		minute: '2-digit',
		timeZone: 'America/Detroit'
	});
	const title = (g: TicketGame) => `${g.home_team} vs ${g.away_team ?? 'opponent to be announced'}`;

	onMount(async () => {
		try {
			games = (await api<{ games: TicketGame[] }>('GET', '/api/v1/tickets')).games;
			for (const g of games) qty[g.game_id] = 1;
		} catch {
			failed = true;
		}
	});

	function addToCart(g: TicketGame) {
		const n = qty[g.game_id] ?? 1;
		add({
			kind: 'ticket',
			id: g.game_id,
			name: `Ticket: ${title(g)}, ${when.format(new Date(g.starts_at))}`,
			unit_cents: g.price_cents,
			qty: n,
			max: g.max_per_order
		});
		added = `${n} ${n === 1 ? 'ticket' : 'tickets'} for ${title(g)} added to your cart.`;
	}
</script>

<svelte:head>
	<title>Tickets | LBA</title>
	<meta name="description" content="Buy tickets for Liberty Basketball Association games." />
</svelte:head>

<section class="store">
	<h1>Tickets</h1>
	<p class="lede">Your tickets are tied to your player account. Show your receipt email at the door.</p>
	<p class="visually-hidden" role="status">{added}</p>

	{#if failed}
		<p class="notice bad" role="alert">We couldn’t load tickets. Please try again in a moment.</p>
	{:else if !games}
		<div class="skeleton" style="height: 9rem" aria-busy="true"></div>
	{:else if games.length === 0}
		<p class="notice">No games have tickets on sale right now.</p>
	{:else}
		<ul class="games">
			{#each games as g (g.game_id)}
				<li class="game glass">
					<div class="info">
						<time datetime={g.starts_at}>{when.format(new Date(g.starts_at))}</time>
						<h2>{title(g)}</h2>
						<p class="sub">{g.venue}. Up to {g.max_per_order} per order.</p>
					</div>
					{#if g.sold_out}
						<p class="sold">Sold out</p>
					{:else}
						<div class="buy">
							<p class="price"><strong class="tabular">{dollars(g.price_cents)}</strong> each</p>
							<Qty bind:value={qty[g.game_id]} max={g.max_per_order} label="How many tickets for {title(g)}" />
							<button class="btn btn-gold" onclick={() => addToCart(g)}>Add to cart</button>
						</div>
					{/if}
				</li>
			{/each}
		</ul>
		{#if added}<p class="notice good" aria-hidden="true">{added}</p>{/if}
	{/if}
	<CartBar />
</section>

<style>
	.store {
		margin-top: var(--space-6);
		display: grid;
		gap: var(--space-4);
	}
	h1 {
		font-size: var(--step-3);
		color: var(--gold);
	}
	.lede {
		color: var(--muted);
		max-width: 60ch;
	}
	.games {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--card-gap);
	}
	.game {
		border-radius: var(--radius-panel);
		padding: var(--card-pad);
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-4);
		align-items: center;
		justify-content: space-between;
	}
	.info {
		display: grid;
		gap: var(--space-1);
		flex: 1 1 18rem;
	}
	time {
		color: var(--gold);
		font-weight: 700;
	}
	h2 {
		font-size: var(--step-1);
		color: var(--chalk);
	}
	.sub {
		color: var(--muted);
		font-size: var(--step--1);
	}
	.sold {
		font-weight: 700;
		color: var(--muted);
	}
	.buy {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2) var(--space-3);
		align-items: center;
	}
	/* The price sits on its own line, above the amount and Add to cart. */
	.price {
		flex-basis: 100%;
		color: var(--muted);
	}
	.price strong {
		font-size: var(--step-2);
		font-weight: 800;
		color: var(--chalk);
		margin-right: 4px;
	}
</style>

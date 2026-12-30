<!--
	A box score or season stat sheet. Guests see "Jordan S."; the team's own
	players and managers pass `names` with whole names, and `me` to mark their row.
-->
<script lang="ts">
	import { perGame, playerHref, positionName, type Line } from './games.ts';

	let {
		lines,
		caption,
		names = {},
		me = null,
		games = null,
		teamPoints = 0
	}: {
		lines: Line[];
		caption: string;
		names?: Record<string, string>;
		me?: string | null;
		/** Season sheets: games played, for points per game. */
		games?: number | null;
		/** Box scores: points the scorekeeper didn't credit to a player. */
		teamPoints?: number;
	} = $props();

	let total = $derived(lines.reduce((n, l) => n + l.points, 0) + teamPoints);
	// Height and weight columns on season sheets, when any adult player has them.
	let sizes = $derived(games !== null && lines.some((l) => l.height || l.weight_lb));
	let cols = $derived(7 + (games !== null ? 1 : 0) + (sizes ? 2 : 0));
</script>

<div class="wrap" role="region" aria-label={caption} tabindex="-1">
	<table>
		<caption>{caption}</caption>
		<thead>
			<tr>
				<th scope="col" class="num">#</th>
				<th scope="col" class="player">Player</th>
				<th scope="col"><abbr title="Points">PTS</abbr></th>
				<th scope="col"><abbr title="Position">Pos</abbr></th>
				{#if sizes}<th scope="col"><abbr title="Height">Ht</abbr></th><th scope="col"><abbr title="Weight in pounds">Wt</abbr></th>{/if}
				{#if games !== null}<th scope="col"><abbr title="Points per game">PPG</abbr></th>{/if}
				<th scope="col"><abbr title="Free throws made">FT</abbr></th>
				<th scope="col"><abbr title="2-point baskets">2PT</abbr></th>
				<th scope="col" class="last"><abbr title="3-pointers">3PT</abbr></th>
			</tr>
		</thead>
		<tbody>
			{#each lines as l (l.roster_id)}
				<tr class={[me === l.roster_id && 'me']}>
					<td class="num tabular">{l.number ?? ''}</td>
					<th scope="row" class="player">
						{#if l.adult}<a href={playerHref(l.roster_id)}>{names[l.roster_id] ?? l.name}</a>{:else}{names[l.roster_id] ?? l.name}{/if}{#if me === l.roster_id}<span class="you">&nbsp;(you)</span>{/if}
					</th>
					<td class="tabular pts">{l.points}</td>
					<td>{#if l.position}<abbr title={positionName[l.position]}>{l.position}</abbr>{/if}</td>
					{#if sizes}<td class="tabular">{l.height ?? ''}</td><td class="tabular">{l.weight_lb ?? ''}</td>{/if}
					{#if games !== null}<td class="tabular">{perGame(l.points, games)}</td>{/if}
					<td class="tabular">{l.ftm}</td>
					<td class="tabular">{l.fg2}</td>
					<td class="tabular last">{l.fg3}</td>
				</tr>
			{:else}
				<tr><td colspan={cols} class="empty">No players on the roster yet.</td></tr>
			{/each}
		</tbody>
		{#if games === null}
			<tfoot>
				{#if teamPoints > 0}
					<tr>
						<td></td>
						<th scope="row" class="player">Team (not credited to a player)</th>
						<td class="tabular pts">{teamPoints}</td>
						<td colspan="4"></td>
					</tr>
				{/if}
				<tr class="total">
					<td></td>
					<th scope="row" class="player">Total</th>
					<td class="tabular pts">{total}</td>
					<td colspan="4"></td>
				</tr>
			</tfoot>
		{/if}
	</table>
</div>

<style>
	.wrap {
		overflow-x: auto;
		border-radius: var(--radius-panel);
		background: var(--panel);
		border: 1px solid var(--line);
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: var(--step--1);
	}
	caption {
		text-align: left;
		padding: var(--space-3) var(--space-4);
		font-weight: 700;
		color: var(--gold);
		font-size: var(--step-0);
	}
	th,
	td {
		padding: var(--space-2) var(--space-2);
		text-align: right;
		white-space: nowrap;
	}
	thead th {
		color: var(--muted);
		font-weight: 600;
		border-bottom: 1px solid var(--line);
	}
	abbr {
		text-decoration: none;
	}
	.num {
		text-align: right;
		padding-left: var(--space-4);
		color: var(--muted);
	}
	.player {
		text-align: left;
		font-weight: 600;
		width: 100%;
		white-space: normal;
	}
	tbody tr + tr {
		border-top: 1px solid rgb(220 160 78 / 0.1);
	}
	.pts {
		font-weight: 800;
		color: var(--chalk);
	}
	.last {
		padding-right: var(--space-4);
	}
	@media (max-width: 480px) {
		th,
		td {
			padding: var(--space-2) var(--space-1);
		}
		.num {
			padding-left: var(--space-3);
		}
	}
	.me {
		background: rgb(220 160 78 / 0.14);
	}
	.you {
		color: var(--gold);
		font-weight: 400;
	}
	tfoot tr {
		border-top: 1px solid var(--line);
	}
	.total th,
	.total td {
		color: var(--gold);
	}
	.empty {
		text-align: left;
		padding: var(--space-4);
		color: var(--muted);
	}
	.player a {
		color: inherit;
		text-decoration-color: var(--gold);
		text-underline-offset: 3px;
	}
</style>

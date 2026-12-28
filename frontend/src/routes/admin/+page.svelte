<script lang="ts">
	// The admin area. Every change is checked by the server and again by the
	// database; this page only shows what the server says this admin may do.
	import Admins from '#lib/admin/Admins.svelte';
	import Announcements from '#lib/admin/Announcements.svelte';
	import Builder from '#lib/admin/Builder.svelte';
	import Calendar from '#lib/admin/Calendar.svelte';
	import Desk from '#lib/admin/Desk.svelte';
	import Documents from '#lib/admin/Documents.svelte';
	import Requests from '#lib/admin/Requests.svelte';
	import Scores from '#lib/admin/Scores.svelte';
	import Forms from '#lib/admin/Forms.svelte';
	import Games from '#lib/admin/Games.svelte';
	import Orders from '#lib/admin/Orders.svelte';
	import Photos from '#lib/admin/Photos.svelte';
	import Videos from '#lib/admin/Videos.svelte';
	import Products from '#lib/admin/Products.svelte';
	import Programs from '#lib/admin/Programs.svelte';
	import Roster from '#lib/admin/Roster.svelte';
	import Teams from '#lib/admin/Teams.svelte';
	import { focus, fresh, type Overview } from '#lib/admin/shared.svelte.ts';
	import { api, ApiError, loadMe } from '#lib/http.ts';
	import { goto } from '$app/navigation';
	import { onMount } from 'svelte';

	let overview = $state<Overview | null>(null);
	let blocked = $state('');
	let tab = $state('desk');
	let code = $state('');
	let codeError = $state('');
	let codeDone = $state(false);

	const tabs = $derived([
		{ id: 'desk', label: 'Game day' },
		{ id: 'calendar', label: 'Calendar' },
		{ id: 'schedule', label: 'Schedule' },
		{ id: 'scores', label: 'Scores' },
		{ id: 'requests', label: 'Requests' },
		{ id: 'news', label: 'Announcements' },
		...(overview?.is_league_admin ? [{ id: 'builder', label: 'Season builder' }] : []),
		{ id: 'roster', label: 'Roster' },
		{ id: 'teams', label: 'Teams' },
		{ id: 'photos', label: 'Photos' },
		{ id: 'videos', label: 'Videos' },
		{ id: 'documents', label: 'Documents' },
		...(overview?.is_league_admin
			? [
					{ id: 'seasons', label: 'Seasons' },
					{ id: 'shop', label: 'Shop' },
					{ id: 'orders', label: 'Orders' },
					{ id: 'forms', label: 'Forms' },
					{ id: 'admins', label: 'Admins' }
				]
			: [])
	]);

	async function reload() {
		try {
			overview = await api<Overview>('GET', '/api/v1/admin/overview');
		} catch (e) {
			const err = e as ApiError;
			if (err.code === 'signed_out' || err.code === 'two_step_required') await goto('/login');
			else if (err.code === 'two_step_setup_required') await goto('/account/two-step');
			else blocked = err.status === 404 ? 'This page is only for team and league admins.' : err.message;
		}
	}

	onMount(async () => {
		await loadMe().catch(() => null); // fetches the form token for saves
		await reload();
		const fromHash = location.hash.slice(1);
		if (fromHash) tab = fromHash;
	});

	// Another tab asked to open this one (Schedule -> Scores on a game).
	$effect(() => {
		if (focus.tab) {
			pick(focus.tab);
			focus.tab = '';
		}
	});

	function pick(id: string) {
		tab = id;
		history.replaceState(null, '', `#${id}`);
	}

	async function sendCode(e: SubmitEvent) {
		e.preventDefault();
		codeError = '';
		try {
			await api('POST', '/api/v1/session/two-step', { code: code.replace(/\s/g, '') });
			fresh.needed = false;
			codeDone = true;
			code = '';
		} catch (err) {
			codeError = (err as ApiError).fields[0]?.message ?? (err as ApiError).message;
		}
	}

	function onKey(e: KeyboardEvent) {
		const i = tabs.findIndex((t) => t.id === tab);
		if (e.key === 'ArrowRight') pick(tabs[(i + 1) % tabs.length].id);
		else if (e.key === 'ArrowLeft') pick(tabs[(i - 1 + tabs.length) % tabs.length].id);
		else return;
		e.preventDefault();
		document.getElementById(`tab-${tab}`)?.focus();
	}
</script>

<svelte:head>
	<title>Admin | LBA</title>
	<meta name="robots" content="noindex, nofollow" />
</svelte:head>

<section class="admin">
	<h1>Admin</h1>
	{#if blocked}
		<p class="notice bad" role="alert">{blocked}</p>
	{:else if !overview}
		<div class="skeleton" style="height: 10rem"></div>
	{:else}
		<p class="level">You're signed in as {overview.is_it_admin ? 'the IT admin: full control, and nobody here can remove it' : overview.is_league_admin ? 'a league admin: full control of the league' : `team admin for ${overview.teams.map((t) => t.name).join(' and ')}`}.</p>
		<div class="tabs" role="tablist" aria-label="Admin sections" tabindex="-1" onkeydown={onKey}>
			{#each tabs as t (t.id)}
				<button id="tab-{t.id}" role="tab" aria-selected={tab === t.id} aria-controls="panel" tabindex={tab === t.id ? 0 : -1} onclick={() => pick(t.id)}>{t.label}</button>
			{/each}
		</div>

		{#if fresh.needed}
			<form class="fresh glass" onsubmit={sendCode}>
				<p><strong>For safety, enter a fresh code from your authenticator app.</strong> Then press the button again.</p>
				<label class="field">6-digit code <input bind:value={code} inputmode="numeric" autocomplete="one-time-code" maxlength="7" /></label>
				{#if codeError}<span class="field-error">{codeError}</span>{/if}
				<div class="form-actions"><button class="btn btn-action small">Confirm</button></div>
			</form>
		{:else if codeDone}
			<p class="notice good" role="status">Code accepted. You can finish what you were doing for the next 15 minutes.</p>
		{/if}

		<div id="panel" class="panel glass" role="tabpanel" aria-labelledby="tab-{tab}">
			{#key tab}
				{#if tab === 'desk'}<Desk />
				{:else if tab === 'calendar'}<Calendar />
				{:else if tab === 'schedule'}<Games {overview} />
				{:else if tab === 'scores'}<Scores />
				{:else if tab === 'requests'}<Requests />
				{:else if tab === 'news'}<Announcements {overview} />
				{:else if tab === 'builder'}<Builder {overview} />
				{:else if tab === 'roster'}<Roster {overview} />
				{:else if tab === 'teams'}<Teams {overview} {reload} />
				{:else if tab === 'photos'}<Photos {overview} />
				{:else if tab === 'videos'}<Videos {overview} />
				{:else if tab === 'documents'}<Documents {overview} />
				{:else if tab === 'seasons'}<Programs {overview} {reload} />
				{:else if tab === 'shop'}<Products />
				{:else if tab === 'orders'}<Orders />
				{:else if tab === 'forms'}<Forms />
				{:else if tab === 'admins'}<Admins {overview} />
				{/if}
			{/key}
		</div>
	{/if}
</section>

<style>
	.admin {
		margin-top: var(--space-6);
		display: grid;
		gap: var(--space-4);
	}
	h1 {
		font-size: var(--step-3);
		color: var(--gold);
	}
	.tabs {
		display: flex;
		gap: var(--space-2);
		overflow-x: auto;
		padding-bottom: var(--space-1);
	}
	.tabs button {
		font: inherit;
		font-weight: 700;
		color: var(--chalk);
		background: rgb(10 10 10 / 0.55);
		border: 1px solid var(--line);
		border-radius: 999px;
		min-height: 44px;
		padding: 0 var(--space-4);
		white-space: nowrap;
		cursor: pointer;
	}
	.tabs button[aria-selected='true'] {
		background: var(--gold-surface);
		color: var(--ink);
		border-color: transparent;
	}
	.tabs button:focus-visible {
		outline: 2px solid var(--gold);
		outline-offset: 2px;
	}
	.panel,
	.fresh {
		border-radius: var(--radius-panel);
		padding: var(--card-pad);
		display: grid;
		gap: var(--space-4);
	}
	.panel :global(h2) {
		font-size: var(--step-2);
		color: var(--gold);
	}
	.panel :global(h3) {
		font-size: var(--step-1);
		color: var(--chalk);
		margin-top: var(--space-2);
	}
	.panel :global(.rows) {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-2);
	}
	.panel :global(.row) {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-3);
		align-items: center;
		justify-content: space-between;
		padding: var(--space-3);
		border: 1px solid var(--line);
		border-radius: 12px;
		background: rgb(10 10 10 / 0.4);
	}
	.panel :global(.row > div:first-child) {
		display: grid;
		gap: var(--space-1);
		flex: 1 1 16rem;
	}
	.panel :global(.sub) {
		color: var(--muted);
		font-size: var(--step--1);
	}
	.panel :global(.sub a) {
		color: var(--gold);
	}
	.panel :global(.edit),
	.panel :global(.add) {
		flex-basis: 100%;
		display: grid;
		gap: var(--space-3);
	}
	.panel :global(.add) {
		border-top: 1px solid var(--line);
		padding-top: var(--space-4);
	}
	.panel :global(.grid),
	.fresh :global(.grid) {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(14rem, 1fr));
		gap: var(--space-3);
	}
	:global(.btn.small) {
		min-height: 44px;
		padding: 0 var(--space-4);
		font-size: var(--step--1);
	}
	.panel :global(fieldset) {
		border: 0;
		padding: 0;
	}
	.level {
		margin: 0 0 var(--s2, 16px);
		color: var(--muted, #c9c2b6);
		font-size: 0.95rem;
	}
</style>

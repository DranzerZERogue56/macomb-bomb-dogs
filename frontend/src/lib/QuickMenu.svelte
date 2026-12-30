<!--
	Menu: a side panel that slides in from the right, under the Menu button.
	- "Teams" opens a second list with each team (open already when you're on a team page).
	- Typing in "Find a page" shows every matching page, teams included.
	- Ctrl K / ⌘ K opens it. Clicking or tapping anywhere outside the panel, Esc,
	  the close button and the phone's back gesture all close it (opening pushes
	  a history entry, so "back" closes the menu instead of leaving the page).
-->
<script lang="ts">
	import { goto, pushState } from '$app/navigation';
	import { page } from '$app/state';
	import { tick } from 'svelte';
	import { fallbackTeams } from './teams.ts';

	type Item = { label: string; href: string; keywords?: string; logo?: string };
	const before: Item[] = [
		{ label: 'Home', href: '/' },
		{ label: 'Schedule and scores', href: '/schedule', keywords: 'games results live standings' }
	];
	const teams: Item[] = [
		{ label: 'All teams and standings', href: '/teams', keywords: 'standings records table wins losses' },
		...fallbackTeams.map((t) => ({ label: t.name, href: t.href, keywords: 'team roster stats', logo: t.logo }))
	];
	const after: Item[] = [
		{ label: 'Tryouts, camps and clinics', href: '/events', keywords: 'events tryout camp clinic training book' },
		{ label: 'Gallery', href: '/photos', keywords: 'photos pictures images' },
		{ label: 'Shop', href: '/shop', keywords: 'merch jerseys shirts gear store' },
		{ label: 'Tickets', href: '/tickets', keywords: 'games buy' },
		{ label: 'Donate', href: '/donate', keywords: 'give support' },
		{ label: 'Your cart', href: '/cart', keywords: 'basket checkout pay' },
		{ label: 'Your profile', href: '/profile', keywords: 'stats games offers notes messages me' },
		{ label: 'Your account and orders', href: '/account', keywords: 'receipts fees pay two-step' },
		{ label: 'Contact', href: '/contact', keywords: 'email phone help' }
	];
	const account: Item[] = [
		{ label: 'Player log-in', href: '/login', keywords: 'sign in account' },
		{ label: 'Create a player account', href: '/signup', keywords: 'register sign up join' }
	];
	const all = [...before, ...teams, ...after, ...account];

	let dialog: HTMLDialogElement | undefined = $state();
	let panel: HTMLElement | undefined = $state();
	let input: HTMLInputElement | undefined = $state();
	let query = $state('');
	let teamsOpen = $state(false);
	let isMac = $state(false);

	const open = $derived(page.state.menuOpen === true);
	const results = $derived.by(() => {
		const q = query.trim().toLowerCase();
		return q ? all.filter((i) => `${i.label} ${i.keywords ?? ''}`.toLowerCase().includes(q)) : [];
	});
	// The page you're on, read when the menu opens (pages are pre-built, so not before).
	let current = $state('');
	const here = (href: string) => current === href;

	// Keep the dialog in step with history, so Back (and predictive back) closes it.
	$effect(() => {
		if (!dialog) return;
		if (open && !dialog.open) {
			query = '';
			current = `${location.pathname}${location.search}`;
			teamsOpen = location.pathname === '/team';
			dialog.showModal();
			tick().then(() => {
				if (matchMedia('(hover: hover) and (pointer: fine)').matches) input?.focus();
				else panel?.focus();
			});
		} else if (!open && dialog.open) {
			dialog.close();
		}
	});

	$effect(() => {
		isMac = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
	});

	export function show() {
		if (!open) pushState('', { menuOpen: true });
	}
	function hide() {
		if (open) history.back();
	}
	function go(href: string) {
		// Replace the menu's history entry with the new page, so Back goes to
		// where they were before opening the menu, not back into the menu.
		goto(href, { replaceState: true }).catch(() => location.replace(href));
	}

	function onGlobalKey(e: KeyboardEvent) {
		if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
			e.preventDefault();
			if (open) hide();
			else show();
		}
	}
	function onSearchKey(e: KeyboardEvent) {
		// One Esc closes the menu (a search box would otherwise just clear itself first).
		if (e.key === 'Escape') {
			e.preventDefault();
			hide();
		} else if (e.key === 'Enter' && results[0]) {
			e.preventDefault();
			go(results[0].href);
		}
	}
	// Anything outside the panel (the dimmed page, the header) closes the menu.
	function onDialogClick(e: MouseEvent) {
		if (panel && !panel.contains(e.target as Node)) hide();
	}
</script>

<svelte:window onkeydown={onGlobalKey} />

<button class="trigger" type="button" onclick={() => (open ? hide() : show())} aria-haspopup="dialog" aria-expanded={open}>
	<svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true">
		<path d="M4 7h16M4 12h16M4 17h16" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
	</svg>
	<span>Menu</span>
	<span class="shortcut-hint"><kbd>{isMac ? '⌘' : 'Ctrl'}</kbd> <kbd>K</kbd></span>
</button>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<dialog
	bind:this={dialog}
	class="menu"
	aria-label="Menu"
	oncancel={(e) => {
		e.preventDefault();
		hide();
	}}
	onclick={onDialogClick}
>
	<nav bind:this={panel} class="panel" aria-label="All pages" tabindex="-1">
		<div class="head">
			<span class="title">Menu</span>
			<button class="close" type="button" onclick={hide} aria-label="Close the menu">
				<svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
					<path d="M6 6l12 12M18 6L6 18" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
				</svg>
			</button>
		</div>

		<label class="search">
			<span class="visually-hidden">Find a page</span>
			<input bind:this={input} bind:value={query} onkeydown={onSearchKey} type="search" placeholder="Find a page…" autocomplete="off" />
		</label>

		{#if query.trim()}
			<ul class="list" aria-label="Matching pages">
				{#each results as item (item.href)}
					<li>{@render link(item)}</li>
				{:else}
					<li class="empty">No page matches “{query}”. Try “schedule” or “shop”.</li>
				{/each}
			</ul>
		{:else}
			<ul class="list">
				{#each before as item (item.href)}<li>{@render link(item)}</li>{/each}
				<li>
					<button class="group" type="button" aria-expanded={teamsOpen} aria-controls="menu-teams" onclick={() => (teamsOpen = !teamsOpen)}>
						<span>Teams</span>
						<svg class="chev" viewBox="0 0 24 24" width="20" height="20" aria-hidden="true">
							<path d="M6 9l6 6 6-6" stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round" stroke-linejoin="round" />
						</svg>
					</button>
					<div class={['drawer', teamsOpen && 'shown']} id="menu-teams">
						<ul class="teams" inert={!teamsOpen}>
							{#each teams as item (item.href)}<li>{@render link(item)}</li>{/each}
						</ul>
					</div>
				</li>
				{#each after as item (item.href)}<li>{@render link(item)}</li>{/each}
			</ul>
			<ul class="list account">
				{#each account as item (item.href)}<li>{@render link(item)}</li>{/each}
			</ul>
		{/if}
	</nav>
</dialog>

{#snippet link(item: Item)}
	<a
		href={item.href}
		class={[here(item.href) && 'current']}
		aria-current={here(item.href) ? 'page' : undefined}
		onclick={(e) => {
			e.preventDefault();
			go(item.href);
		}}
	>
		{#if item.logo}<img src={item.logo} alt="" width="28" height="28" loading="lazy" decoding="async" />{/if}
		<span class="clamp" style:--lines="1">{item.label}</span>
	</a>
{/snippet}

<style>
	.trigger {
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
		min-height: 44px;
		padding: 0 0.75rem;
		border-radius: 10px;
		border: 1px solid rgb(220 160 78 / 0.45);
		background: rgb(10 10 10 / 0.5);
		color: var(--chalk);
		font: inherit;
		font-weight: 600;
		cursor: pointer;
	}
	.trigger:hover {
		border-color: var(--gold);
	}

	/* The dialog fills the screen so a click anywhere outside the panel lands on it. */
	.menu {
		padding: 0;
		border: 0;
		background: transparent;
		color: inherit;
		max-width: none;
		max-height: none;
		width: 100%;
		height: 100%;
		margin: 0;
		display: flex;
		justify-content: flex-end;
	}
	.menu:not([open]) {
		display: none;
	}
	.menu::backdrop {
		background: rgb(0 0 0 / 0.55);
	}
	.panel {
		width: min(22rem, 88vw);
		height: 100%;
		overflow: auto;
		overscroll-behavior: contain;
		padding: calc(0.75rem + var(--safe-top, 0px)) calc(1rem + var(--safe-right, 0px)) calc(1.5rem + var(--safe-bottom, 0px)) 1rem;
		background: rgb(16 13 10); /* solid: menu text must not mix with the page behind */
		border-left: 1px solid rgb(220 160 78 / 0.45);
		box-shadow: -12px 0 40px rgb(0 0 0 / 0.5);
		/* Slides right to left from two-thirds of the way in: a short, even glide, no jump. */
		transition:
			transform 280ms cubic-bezier(0.33, 1, 0.68, 1),
			opacity 200ms ease-out;
	}
	.panel:focus {
		outline: none; /* focus parks here on phones so the keyboard doesn't pop up */
	}
	@starting-style {
		.menu[open] .panel {
			transform: translateX(33%);
			opacity: 0;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.panel {
			transition: none;
		}
	}

	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		min-height: 48px;
		margin-bottom: 0.5rem;
	}
	.title {
		font-weight: 800;
		font-size: var(--step-1);
		color: var(--gold);
	}
	.close {
		display: grid;
		place-items: center;
		width: 44px;
		height: 44px;
		border-radius: 10px;
		border: 1px solid rgb(220 160 78 / 0.45);
		background: transparent;
		color: var(--chalk);
		cursor: pointer;
	}

	.search input {
		width: 100%;
		min-height: 48px;
		padding: 0 1rem;
		border-radius: 10px;
		border: 1px solid rgb(220 160 78 / 0.5);
		background: rgb(10 10 10 / 0.6);
		color: var(--chalk);
		font: inherit;
		font-size: max(16px, var(--step-0)); /* 16px+ stops iPhones zooming in */
	}
	.search input::placeholder {
		color: var(--muted);
	}

	ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.list {
		margin-top: 0.75rem;
	}
	.account {
		margin-top: 0.75rem;
		padding-top: 0.75rem;
		border-top: 1px solid var(--line);
	}
	a,
	.group {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		width: 100%;
		min-height: 48px;
		padding: 0 0.875rem;
		border-radius: 10px;
		border: 0;
		background: transparent;
		color: var(--chalk);
		font: inherit;
		font-weight: 600;
		text-decoration: none;
		text-align: left;
		cursor: pointer;
	}
	a:hover,
	.group:hover {
		background: rgb(220 160 78 / 0.12);
	}
	a.current {
		color: var(--gold);
		background: rgb(220 160 78 / 0.16);
	}
	.group {
		justify-content: space-between;
	}
	.chev {
		transition: transform 200ms ease;
	}
	.group[aria-expanded='true'] .chev {
		transform: rotate(180deg);
	}

	/* The team list opens and closes smoothly (grid rows grow to its real height). */
	.drawer {
		display: grid;
		grid-template-rows: 0fr;
		transition: grid-template-rows 220ms ease;
	}
	.drawer.shown {
		grid-template-rows: 1fr;
	}
	.drawer > .teams {
		overflow: hidden;
		min-height: 0;
		margin-left: 0.875rem;
		padding-left: 0.5rem;
		border-left: 2px solid rgb(220 160 78 / 0.35);
	}
	@media (prefers-reduced-motion: reduce) {
		.drawer,
		.chev {
			transition: none;
		}
	}
	.teams a {
		font-weight: 500;
	}
	.teams img {
		width: 28px;
		height: 28px;
		object-fit: contain;
		flex: none;
	}
	.empty {
		padding: 1rem 0.875rem;
		color: var(--muted);
	}
</style>

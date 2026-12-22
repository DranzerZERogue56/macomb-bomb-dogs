<!--
	Quick menu: one menu, two shapes.
	- Keyboard + mouse: a command menu (Ctrl K / ⌘ K). Type to filter, arrows to move, Enter to go.
	- Phones/tablets: a bottom sheet. Swipe it down to close; the back gesture/button also closes it
	  (predictive back: opening pushes a history entry, so "back" closes the menu instead of leaving).
	Drag and close animations are interruptible: grab the sheet mid-animation and it follows your finger
	from where it is.
-->
<script lang="ts">
	import { goto, pushState } from '$app/navigation';
	import { page } from '$app/state';
	import { tick } from 'svelte';

	type Item = { label: string; href: string; hint?: string; keywords?: string };
	const items: Item[] = [
		{ label: 'Home', href: '/' },
		{ label: 'Schedule and scores', href: '/schedule', keywords: 'games results live standings' },
		{ label: 'Macomb Bomb Dogs', href: '/team?slug=macomb-bomb-dogs', hint: 'Team', keywords: 'bomb dogs roster stats' },
		{ label: 'Midwest Falcons', href: '/team?slug=midwest-falcons', hint: 'Team', keywords: 'roster stats' },
		{ label: 'Gary Bulldogs', href: '/team?slug=gary-bulldogs', hint: 'Team', keywords: 'roster stats' },
		{ label: 'Quad City Showtime', href: '/team?slug=quad-city-showtime', hint: 'Team', keywords: 'roster stats' },
		{ label: 'Remember The Game', href: '/team?slug=remember-the-game', hint: 'Team', keywords: 'roster stats' },
		{ label: 'Illinois Gold Bulls', href: '/team?slug=illinois-gold-bulls', hint: 'Team', keywords: 'roster stats' },
		{ label: 'Shop', href: '/shop', keywords: 'merch jerseys shirts gear store' },
		{ label: 'Tickets', href: '/tickets', keywords: 'games buy' },
		{ label: 'Donate', href: '/donate', keywords: 'give support' },
		{ label: 'Your cart', href: '/cart', keywords: 'basket checkout pay' },
		{ label: 'Your account and orders', href: '/account', keywords: 'receipts fees pay' },
		{ label: 'Contact', href: '/contact', keywords: 'email phone help' },
		{ label: 'Player log-in', href: '/login', keywords: 'sign in account' },
		{ label: 'Create a player account', href: '/signup', keywords: 'register sign up join' }
	];

	let dialog: HTMLDialogElement | undefined = $state();
	let sheet: HTMLDivElement | undefined = $state();
	let input: HTMLInputElement | undefined = $state();
	let query = $state('');
	let active = $state(0);
	let isMac = $state(false);

	const open = $derived(page.state.menuOpen === true);
	const results = $derived.by(() => {
		const q = query.trim().toLowerCase();
		if (!q) return items;
		return items.filter((i) => `${i.label} ${i.keywords ?? ''}`.toLowerCase().includes(q));
	});

	// Keep the dialog in step with history, so Back (and predictive back) closes it.
	$effect(() => {
		if (!dialog) return;
		if (open && !dialog.open) {
			query = '';
			active = 0;
			dialog.showModal();
			tick().then(() => {
				if (matchMedia('(hover: hover) and (pointer: fine)').matches) input?.focus();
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
	function choose(item: Item) {
		// Replace the menu's history entry with the new page, so Back goes to
		// where they were before opening the menu, not back into the menu.
		// Pages not built yet aren't in the app's route list: load them normally.
		goto(item.href, { replaceState: true }).catch(() => location.replace(item.href));
	}

	function onGlobalKey(e: KeyboardEvent) {
		if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
			e.preventDefault();
			open ? hide() : show();
		}
	}
	function onListKey(e: KeyboardEvent) {
		if (e.key === 'ArrowDown') {
			e.preventDefault();
			active = (active + 1) % Math.max(results.length, 1);
		} else if (e.key === 'ArrowUp') {
			e.preventDefault();
			active = (active - 1 + results.length) % Math.max(results.length, 1);
		} else if (e.key === 'Enter' && results[active]) {
			e.preventDefault();
			choose(results[active]);
		}
	}

	// ---- Swipe-to-dismiss (interruptible) ----
	let startY = 0;
	let startOffset = 0;
	let lastY = 0;
	let lastT = 0;
	let velocity = 0;
	let dragging = $state(false);
	let offset = $state(0);

	function currentOffset(): number {
		if (!sheet) return 0;
		const m = new DOMMatrixReadOnly(getComputedStyle(sheet).transform);
		return m.m42; // where the sheet is right now, even mid-animation
	}
	function onPointerDown(e: PointerEvent) {
		if (!sheet || e.button !== 0) return;
		startOffset = currentOffset();
		offset = startOffset;
		dragging = true;
		startY = lastY = e.clientY;
		lastT = e.timeStamp;
		velocity = 0;
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
	}
	function onPointerMove(e: PointerEvent) {
		if (!dragging) return;
		const dy = e.clientY - startY;
		// Pulling up past the top meets resistance; pulling down follows the finger.
		const next = startOffset + dy;
		offset = next < 0 ? next / 4 : next;
		const dt = e.timeStamp - lastT || 1;
		velocity = (e.clientY - lastY) / dt;
		lastY = e.clientY;
		lastT = e.timeStamp;
	}
	function onPointerUp() {
		if (!dragging || !sheet) return;
		dragging = false;
		const h = sheet.getBoundingClientRect().height;
		if (offset > h * 0.3 || velocity > 0.6) {
			offset = h; // animate off-screen, then close
			setTimeout(() => {
				hide();
				offset = 0;
			}, 200);
		} else {
			offset = 0; // spring back
		}
	}
</script>

<svelte:window onkeydown={onGlobalKey} />

<button class="trigger" type="button" onclick={show} aria-haspopup="dialog" aria-expanded={open}>
	<svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true">
		<path d="M4 7h16M4 12h16M4 17h16" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
	</svg>
	<span>Menu</span>
	<span class="shortcut-hint"><kbd>{isMac ? '⌘' : 'Ctrl'}</kbd> <kbd>K</kbd></span>
</button>

<dialog
	bind:this={dialog}
	class="menu"
	aria-label="Quick menu"
	oncancel={(e) => {
		e.preventDefault();
		hide();
	}}
	onclick={(e) => {
		if (e.target === dialog) hide();
	}}
>
	<div
		bind:this={sheet}
		class={['sheet', 'glass', { dragging }]}
		tabindex="-1"
		autofocus
		style:transform={offset ? `translateY(${offset}px)` : undefined}
	>
		<div
			class="grab"
			onpointerdown={onPointerDown}
			onpointermove={onPointerMove}
			onpointerup={onPointerUp}
			onpointercancel={onPointerUp}
			aria-hidden="true"
		>
			<span class="handle"></span>
		</div>

		<label class="search">
			<span class="visually-hidden">Find a page</span>
			<input
				bind:this={input}
				bind:value={query}
				oninput={() => (active = 0)}
				onkeydown={onListKey}
				type="search"
				placeholder="Find a page…"
				autocomplete="off"
				role="combobox"
				aria-expanded="true"
				aria-controls="quick-menu-list"
				aria-activedescendant={results[active] ? `qm-${active}` : undefined}
			/>
		</label>

		<ul id="quick-menu-list" role="listbox" aria-label="Pages">
			{#each results as item, i (item.href)}
				<li id="qm-{i}" role="option" aria-selected={i === active}>
					<a
						href={item.href}
						class={{ active: i === active }}
						onmouseenter={() => (active = i)}
						onclick={(e) => {
							e.preventDefault();
							choose(item);
						}}
					>
						<span class="clamp" style:--lines="1" title={item.label}>{item.label}</span>
						{#if item.hint}<span class="hint">{item.hint}</span>{/if}
					</a>
				</li>
			{:else}
				<li class="empty">No page matches “{query}”. Try “schedule” or “shop”.</li>
			{/each}
		</ul>

		<p class="foot">
			<span><kbd>↑</kbd> <kbd>↓</kbd> move</span>
			<span><kbd>Enter</kbd> open</span>
			<span><kbd>Esc</kbd> close</span>
		</p>
	</div>
</dialog>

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
		display: grid;
		align-items: end;
		justify-items: center;
		pointer-events: none;
	}
	.menu:not([open]) {
		display: none;
	}
	.menu::backdrop {
		background: rgb(0 0 0 / 0.55);
		transition: opacity 200ms ease;
	}
	.sheet {
		pointer-events: auto;
		width: 100%;
		max-height: min(80svh, 40rem);
		overflow: auto;
		overscroll-behavior: contain;
		border-radius: 20px 20px 0 0;
		padding: 0 1rem calc(1rem + var(--safe-bottom)) 1rem;
		padding-inline: calc(1rem + var(--safe-left)) calc(1rem + var(--safe-right));
		background: rgb(16 13 10 / 0.95); /* nearly solid: menu text must not mix with the page behind */
		/* transitions (not keyframes) so a new drag can interrupt them */
		transition: transform 220ms cubic-bezier(0.2, 0.8, 0.2, 1);
	}
	.sheet:focus {
		outline: none; /* focus parks here on phones so the keyboard doesn't pop up */
	}
	.sheet.dragging {
		transition: none;
	}
	@starting-style {
		.menu[open] .sheet {
			transform: translateY(100%);
		}
	}
	.grab {
		display: grid;
		place-items: center;
		height: 28px;
		touch-action: none;
		cursor: grab;
	}
	.handle {
		width: 44px;
		height: 5px;
		border-radius: 99px;
		background: rgb(242 236 225 / 0.4);
	}

	/* Keyboard + mouse: centred command menu instead of a sheet */
	@media (hover: hover) and (pointer: fine) and (min-width: 40rem) {
		.menu {
			align-items: start;
			padding-top: 12vh;
		}
		.sheet {
			width: min(36rem, 92vw);
			border-radius: 16px;
			padding: 0.75rem;
		}
		.grab {
			display: none;
		}
		.foot {
			display: flex;
		}
		@starting-style {
			.menu[open] .sheet {
				transform: translateY(-8px);
				opacity: 0;
			}
		}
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
		margin: 0.5rem 0 0;
		padding: 0;
	}
	li a {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 1rem;
		min-height: 48px;
		padding: 0 0.875rem;
		border-radius: 10px;
		text-decoration: none;
		font-weight: 600;
	}
	li a.active {
		background: rgb(220 160 78 / 0.16);
		color: var(--gold);
	}
	.hint {
		color: var(--muted);
		font-size: var(--step--1);
		font-weight: 500;
	}
	.empty {
		padding: 1rem 0.875rem;
		color: var(--muted);
	}
	.foot {
		display: none; /* keyboard hints: only for keyboard + mouse (see media query) */
		gap: 1.25rem;
		margin-top: 0.5rem;
		padding: 0.5rem 0.875rem 0.25rem;
		color: var(--muted);
		font-size: var(--step--1);
		border-top: 1px solid var(--line);
	}
</style>

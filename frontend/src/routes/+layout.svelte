<script lang="ts">
	import '@fontsource-variable/archivo/wdth.css';
	import '../app.css';
	import favicon from '#lib/assets/favicon.svg';
	import Court from '#lib/Court.svelte';
	import Logo from '#lib/Logo.svelte';
	import { brand } from '#lib/brand.ts';
	import QuickMenu from '#lib/QuickMenu.svelte';
	import { loadMe } from '#lib/http.ts';
	import { readHint, session } from '#lib/session.svelte.ts';
	import { onNavigate } from '$app/navigation';
	import { onMount } from 'svelte';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	const mainLinks = [
		{ label: 'Schedule', href: '/schedule' },
		{ label: 'Teams', href: '/teams' },
		{ label: 'Shop', href: '/shop' }
	];

	// Profile button: the saved hint first, then ask the server once per visit.
	onMount(() => {
		readHint();
		loadMe().catch(() => undefined);
	});

	// View transitions: cross-fade between pages where the browser supports it.
	onNavigate((navigation) => {
		if (!document.startViewTransition) return;
		if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
		return new Promise((resolve) => {
			document.startViewTransition(async () => {
				resolve();
				await navigation.complete;
			});
		});
	});
</script>

<svelte:head>
	<link rel="icon" href={favicon} />
	<link rel="apple-touch-icon" href="/apple-touch-icon.png" />
	<meta name="theme-color" content="#0a0a0a" />
</svelte:head>

<Court />

<a class="skip" href="#main">Skip to content</a>

<header class="top">
	<a class="mark" href="/" aria-label="{brand.name}, home"><Logo size="mark" decorative /></a>
	<div class="top-right">
		<nav aria-label="Main">
			{#each mainLinks as link (link.href)}
				<a href={link.href} class="reserve-bold" data-text={link.label}>{link.label}</a>
			{/each}
		</nav>
		<QuickMenu />
		<a class="btn btn-action header-cta" href="/signup">Register</a>
		<a
			class={['me-btn', session.signedIn && 'in']}
			href={session.signedIn ? '/profile' : '/login'}
			aria-label={session.signedIn ? 'Your profile' : 'Log in'}
		>
			<svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true"
				><path fill="currentColor" d="M12 12a4.5 4.5 0 1 0 0-9 4.5 4.5 0 0 0 0 9Zm0 2c-4.4 0-8 2.2-8 5v2h16v-2c0-2.8-3.6-5-8-5Z" /></svg
			>
			<span class="me-text">{session.signedIn ? 'Profile' : 'Log in'}</span>
		</a>
	</div>
</header>

<main id="main">
	{@render children()}
</main>

<div class="foot-band">
<footer class="foot">
	<p>{brand.name}</p>
	<nav aria-label="Footer" class="foot-nav">
		<a href="/contact" class="foot-btn">Contact</a>
		<a href="/donate" class="chip-action">Donate</a>
	</nav>
</footer>
</div>

<style>
	/* The court is positioned from the top of the page. The page is a column so
	   the footer sits at the bottom of the screen even on short pages. */
	:global(body) {
		position: relative;
		display: flex;
		flex-direction: column;
	}
	.top,
	main {
		width: 100%;
		box-sizing: border-box;
	}
	main {
		flex: 1 0 auto;
	}
	.me-btn {
		display: inline-flex;
		align-items: center;
		gap: var(--space-1);
		min-height: 44px;
		min-width: 44px;
		justify-content: center;
		padding: 0 var(--space-3);
		border-radius: 999px;
		border: 1px solid rgb(220 160 78 / 0.55);
		background: rgb(20 16 12 / 0.7);
		color: var(--gold);
		font-weight: 700;
		text-decoration: none;
	}
	.me-btn.in {
		background: var(--gold-surface);
		border-color: var(--gold);
		color: var(--ink);
	}
	.me-btn:hover {
		filter: brightness(1.15);
	}
	@media (max-width: 40rem) {
		.me-text {
			position: absolute;
			width: 1px;
			height: 1px;
			overflow: hidden;
			clip-path: inset(50%);
		}
		.me-btn {
			padding: 0;
		}
	}
	.skip {
		position: absolute;
		left: calc(1rem + var(--safe-left));
		top: -4rem;
		background: var(--gold);
		color: var(--floor);
		padding: 0.6rem 1rem;
		border-radius: 8px;
		font-weight: 700;
		z-index: 10;
	}
	.skip:focus {
		top: calc(1rem + var(--safe-top));
	}
	.top,
	.foot {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-4);
		max-width: 72rem;
		margin: 0 auto;
		padding-block: var(--space-4);
		padding-inline: calc(var(--page-edge) + var(--safe-left)) calc(var(--page-edge) + var(--safe-right));
	}
	.top {
		padding-top: calc(var(--space-4) + var(--safe-top));
		view-transition-name: site-header; /* header stays still while pages cross-fade */
	}
	.top-right {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.header-cta {
		min-height: 44px;
		padding: 0 var(--space-5);
	}
	/* Big screens: gold footer band (the "30" in 60-30-10 needs more gold there) */
	@media (min-width: 64rem) {
		.foot-band {
			background: var(--gold-surface);
			color: var(--ink);
		}
		.foot-band .foot {
			color: var(--ink);
			border-top: 0;
			padding-block: var(--space-3) calc(var(--space-3) + var(--safe-bottom)); /* slim band */
		}
		/* On gold: Contact becomes dark glass so it stands out from the band */
		.foot-band .foot-btn {
			color: var(--gold);
			background:
				linear-gradient(180deg, rgb(255 255 255 / 0.1) 0%, transparent 50%),
				linear-gradient(180deg, #2a2118, #0f0c09);
			border-color: rgb(10 10 10 / 0.6);
		}
	}
	/* Phones/tablets use the sticky Register bar instead */
	@media (max-width: 63.99rem) {
		.header-cta {
			display: none;
		}
	}
	.mark {
		text-decoration: none;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		min-height: 44px;
		min-width: 44px;
	}
	nav {
		display: flex;
		gap: var(--space-2); /* 8px between tap targets */
	}
	.top nav a {
		color: var(--chalk);
		text-decoration: none;
		font-weight: 600;
		padding: 0 var(--space-3);
		min-height: 44px;
		align-content: center;
		border-radius: 8px;
	}
	.top nav a:hover {
		color: var(--gold);
		font-weight: 800; /* width reserved by .reserve-bold, so nothing shifts */
	}
	main {
		max-width: 72rem;
		margin: 0 auto;
		padding-block: 0 var(--space-7);
		padding-inline: calc(var(--page-edge) + var(--safe-left)) calc(var(--page-edge) + var(--safe-right));
	}
	.foot {
		color: var(--muted);
		font-size: var(--step--1);
		border-top: 1px solid var(--line);
		padding-block: var(--space-5) calc(var(--space-6) + var(--safe-bottom));
	}
	.foot-nav {
		gap: var(--space-3);
	}
	/* Footer buttons: Contact = quiet glass outline, Donate = red glass (an action) */
	.foot-nav a {
		min-height: 44px;
		padding: 0 var(--space-4);
		border-radius: 10px;
		font-weight: 700;
		font-size: var(--step--1);
	}
	.foot-btn {
		display: inline-flex;
		align-items: center;
		color: var(--gold);
		text-decoration: none;
		border: 1px solid rgb(220 160 78 / 0.55);
		background:
			linear-gradient(180deg, rgb(255 255 255 / 0.08) 0%, transparent 50%),
			rgb(20 16 12 / 0.7);
		box-shadow: inset 0 1px 0 rgb(255 230 190 / 0.15);
		transition: filter 160ms ease;
	}
	.foot-btn:hover {
		filter: brightness(1.2);
	}
	/* Phones: the Menu button holds all the links */
	@media (max-width: 40rem) {
		.top nav {
			display: none;
		}
	}
</style>

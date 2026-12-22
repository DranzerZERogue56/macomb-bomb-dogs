<script lang="ts">
	import '@fontsource-variable/archivo/wdth.css';
	import '../app.css';
	import favicon from '#lib/assets/favicon.svg';
	import Court from '#lib/Court.svelte';
	import Logo from '#lib/Logo.svelte';
	import { brand } from '#lib/brand.ts';
	import QuickMenu from '#lib/QuickMenu.svelte';
	import { onNavigate } from '$app/navigation';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	const mainLinks = [
		{ label: 'Schedule', href: '/schedule' },
		{ label: 'Teams', href: '/teams' },
		{ label: 'Shop', href: '/shop' }
	];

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
	</div>
</header>

<main id="main">
	{@render children()}
</main>

<footer class="foot">
	<p>{brand.name}</p>
	<nav aria-label="Footer">
		<a href="/contact" class="reserve-bold" data-text="Contact">Contact</a>
		<a href="/donate" class="reserve-bold" data-text="Donate">Donate</a>
	</nav>
</footer>

<style>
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
		gap: 1rem;
		max-width: 72rem;
		margin: 0 auto;
		padding-block: 1rem;
		padding-inline: calc(1.25rem + var(--safe-left)) calc(1.25rem + var(--safe-right));
	}
	.top {
		padding-top: calc(1rem + var(--safe-top));
		view-transition-name: site-header; /* header stays still while pages cross-fade */
	}
	.top-right {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}
	.mark {
		text-decoration: none;
		display: inline-flex;
		align-items: center;
		min-height: 44px;
	}
	nav {
		display: flex;
		gap: 0.25rem;
	}
	nav a {
		color: var(--chalk);
		text-decoration: none;
		font-weight: 600;
		padding: 0.6rem 0.7rem;
		min-height: 44px;
		align-content: center;
		border-radius: 8px;
	}
	nav a:hover {
		color: var(--gold);
		font-weight: 800; /* width reserved by .reserve-bold, so nothing shifts */
	}
	main {
		max-width: 72rem;
		margin: 0 auto;
		padding-block: 0 3rem;
		padding-inline: calc(1.25rem + var(--safe-left)) calc(1.25rem + var(--safe-right));
	}
	.foot {
		color: var(--muted);
		font-size: var(--step--1);
		border-top: 1px solid var(--line);
		padding-block: 1.5rem calc(2.5rem + var(--safe-bottom));
	}
	/* Phones: the Menu button holds all the links */
	@media (max-width: 40rem) {
		.top nav {
			display: none;
		}
	}
</style>

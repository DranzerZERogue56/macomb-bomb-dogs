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
		<a class="btn btn-action header-cta" href="/signup">Register</a>
	</div>
</header>

<main id="main">
	{@render children()}
</main>

<div class="foot-band">
<footer class="foot">
	<p>{brand.name}</p>
	<nav aria-label="Footer">
		<a href="/contact" class="reserve-bold" data-text="Contact">Contact</a>
		<a href="/donate" class="reserve-bold" data-text="Donate">Donate</a>
	</nav>
</footer>
</div>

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
		}
		.foot-band nav a {
			color: var(--ink);
		}
		.foot-band nav a:hover {
			color: var(--ink);
			text-decoration: underline;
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
	nav a {
		color: var(--chalk);
		text-decoration: none;
		font-weight: 600;
		padding: 0 var(--space-3);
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
		padding-block: 0 var(--space-7);
		padding-inline: calc(var(--page-edge) + var(--safe-left)) calc(var(--page-edge) + var(--safe-right));
	}
	.foot {
		color: var(--muted);
		font-size: var(--step--1);
		border-top: 1px solid var(--line);
		padding-block: var(--space-5) calc(var(--space-7) + var(--safe-bottom));
	}
	/* Phones: the Menu button holds all the links */
	@media (max-width: 40rem) {
		.top nav {
			display: none;
		}
	}
</style>

<script lang="ts">
	import '@fontsource-variable/archivo/wdth.css';
	import '../app.css';
	import favicon from '#lib/assets/favicon.svg';
	import Court from '#lib/Court.svelte';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();
</script>

<svelte:head>
	<link rel="icon" href={favicon} />
	<meta name="theme-color" content="#0f0c09" />
</svelte:head>

<Court />

<a class="skip" href="#main">Skip to content</a>

<header class="top">
	<a class="mark" href="/" aria-label="Liberty Basketball Association, home">LBA</a>
	<nav aria-label="Main">
		<a href="/schedule">Schedule</a>
		<a href="/teams">Teams</a>
		<a href="/shop">Shop</a>
	</nav>
</header>

<main id="main">
	{@render children()}
</main>

<footer class="foot">
	<p>Liberty Basketball Association</p>
	<nav aria-label="Footer">
		<a href="/contact">Contact</a>
		<a href="/donate">Donate</a>
	</nav>
</footer>

<style>
	.skip {
		position: absolute;
		left: 1rem;
		top: -4rem;
		background: var(--gold);
		color: var(--floor);
		padding: 0.6rem 1rem;
		border-radius: 8px;
		font-weight: 700;
		z-index: 10;
	}
	.skip:focus {
		top: 1rem;
	}
	.top,
	.foot {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 1rem;
		max-width: 72rem;
		margin: 0 auto;
		padding: 1rem 1.25rem;
	}
	.mark {
		font-weight: 900;
		font-stretch: 125%;
		font-size: 1.375rem;
		letter-spacing: 0.04em;
		color: var(--gold);
		text-decoration: none;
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
		display: inline-flex;
		align-items: center;
		border-radius: 8px;
	}
	nav a:hover {
		color: var(--gold);
	}
	main {
		max-width: 72rem;
		margin: 0 auto;
		padding: 0 1.25rem 3rem;
	}
	.foot {
		color: var(--muted);
		font-size: 0.9375rem;
		border-top: 1px solid var(--line);
		padding-block: 1.5rem 2.5rem;
	}
	@media (max-width: 30rem) {
		.top nav a:not(:first-child) {
			display: none;
		}
	}
</style>

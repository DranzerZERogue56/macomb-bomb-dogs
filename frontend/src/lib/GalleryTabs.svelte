<script lang="ts">
	// Switches between the gallery's three pages.
	let { current }: { current: 'photos' | 'videos' | 'film' } = $props();
	const pages = [
		{ id: 'photos', href: '/photos', label: 'Photos' },
		{ id: 'videos', href: '/videos', label: 'Videos' },
		{ id: 'film', href: '/film', label: 'Game film' }
	] as const;
</script>

<nav aria-label="Gallery">
	{#each pages as p (p.id)}
		<a href={p.href} aria-current={current === p.id ? 'page' : undefined}>{p.label}</a>
	{/each}
</nav>

<style>
	nav {
		display: inline-flex;
		gap: var(--space-1);
		padding: var(--space-1);
		border: 1px solid var(--line);
		border-radius: 999px;
		background: rgb(10 10 10 / 0.5);
		justify-self: start;
	}
	a {
		display: inline-flex;
		align-items: center;
		min-height: 40px;
		padding: 0 var(--space-3);
		border-radius: 999px;
		color: var(--chalk);
		font-weight: 700;
		text-decoration: none;
	}
	a:hover {
		color: var(--gold);
	}
	a[aria-current='page'] {
		background: var(--gold);
		color: #000;
	}
	a:focus-visible {
		outline: 3px solid var(--gold);
		outline-offset: 2px;
	}
</style>

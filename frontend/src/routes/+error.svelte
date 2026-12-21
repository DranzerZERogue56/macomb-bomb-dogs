<script lang="ts">
	import { page } from '$app/state';
</script>

<svelte:head>
	<title>On its way | LBA</title>
</svelte:head>

<section class="panel">
	{#if page.status === 404}
		<h1>This page is on its way</h1>
		<p>We're still building this part of the site. Head back to the home page to see what's ready.</p>
	{:else}
		<h1>Something went wrong</h1>
		<p>The page didn't load. Try again, or go back to the home page.</p>
	{/if}
	<a class="btn btn-quiet" href="/">Back to home</a>
</section>

<style>
	.panel {
		max-width: 34rem;
		margin: 4rem auto;
		padding: 2rem;
		text-align: center;
		background: var(--panel);
		border: 1px solid var(--line);
		border-radius: var(--radius-panel);
		box-shadow: 0 0 40px var(--gold-glow);
	}
	h1 {
		font-size: 1.75rem;
		margin-bottom: 0.75rem;
	}
	p {
		color: var(--muted);
		margin-bottom: 1.5rem;
	}
</style>

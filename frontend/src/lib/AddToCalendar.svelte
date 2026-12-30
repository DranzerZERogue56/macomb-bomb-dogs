<script lang="ts">
	// "Add to calendar" for a feed: phones subscribe once and changes show up on
	// their own (design §13n).
	import { feedUrl, googleUrl, webcalUrl } from '#lib/calendar.ts';

	let { path, label = 'Add these games to your calendar' }: { path: string; label?: string } = $props();
	let open = $state(false);
	let copied = $state(false);

	async function copy() {
		try {
			await navigator.clipboard.writeText(feedUrl(path));
			copied = true;
			setTimeout(() => (copied = false), 2500);
		} catch {
			copied = false;
		}
	}
</script>

<div class="cal">
	<button type="button" class="btn btn-quiet small" aria-expanded={open} onclick={() => (open = !open)}>
		<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"
			><path fill="currentColor" d="M7 2h2v2h6V2h2v2h3a1 1 0 0 1 1 1v15a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1h3V2Zm12 8H5v9h14v-9Z" /></svg
		>
		{label}
	</button>
	{#if open}
		<div class="opts">
			<a class="btn btn-gold small" href={webcalUrl(path)}>iPhone, iPad or Mac</a>
			<a class="btn btn-gold small" href={googleUrl(path)} target="_blank" rel="noopener">Google Calendar</a>
			<button type="button" class="btn btn-quiet small" onclick={copy}>{copied ? 'Link copied' : 'Copy link (Outlook and others)'}</button>
			<p class="sub">Subscribe once. New games and changes show up by themselves within about an hour.</p>
		</div>
	{/if}
</div>

<style>
	.cal {
		display: grid;
		gap: var(--space-2);
		justify-items: start;
	}
	.cal > button {
		display: inline-flex;
		align-items: center;
		gap: var(--space-1);
	}
	.opts {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1);
		align-items: center;
	}
	.opts .sub {
		flex-basis: 100%;
		color: var(--muted);
		font-size: var(--step--1);
		margin: 0;
	}
</style>

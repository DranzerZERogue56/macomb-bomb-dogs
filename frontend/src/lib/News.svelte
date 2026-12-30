<script lang="ts">
	// A short list of announcements. Long posts fold to three lines until tapped.
	import { postedOn, type Post } from '#lib/news.ts';

	let { posts, showTeam = false, tagLeague = true }: { posts: Post[]; showTeam?: boolean; tagLeague?: boolean } = $props();
	let open = $state<Record<string, boolean>>({});
</script>

<ul class="news">
	{#each posts as p (p.id)}
		<li>
			<p class="meta">
				<time datetime={p.created_at}>{postedOn(p.created_at)}</time>
				{#if showTeam || (tagLeague && !p.team_id)}<span class={["from", { league: !p.team_id }]}>{p.team_name ?? 'League news'}</span>{/if}
			</p>
			<h3>{p.title}</h3>
			<p class={['body', { open: open[p.id] }]}>{p.body}</p>
			{#if p.body.length > 180}
				<button class="more" aria-expanded={!!open[p.id]} onclick={() => (open[p.id] = !open[p.id])}>{open[p.id] ? 'Show less' : 'Read more'}</button>
			{/if}
		</li>
	{/each}
</ul>

<style>
	.news {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: var(--space-2);
	}
	li {
		border-left: 3px solid var(--gold);
		padding: var(--space-1) 0 var(--space-1) var(--space-2);
	}
	.meta {
		margin: 0;
		display: flex;
		gap: var(--space-1);
		font-size: 0.85rem;
		opacity: 0.8;
	}
	.from {
		font-weight: 600;
	}
	.from.league {
		color: var(--gold);
	}
	h3 {
		margin: 0.15rem 0;
		font-size: 1.05rem;
	}
	.body {
		margin: 0;
		white-space: pre-line;
		display: -webkit-box;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 3;
		line-clamp: 3;
		overflow: hidden;
	}
	.body.open {
		display: block;
	}
	.more {
		background: none;
		border: 0;
		padding: var(--space-1) 0;
		color: var(--gold);
		text-decoration: underline;
		cursor: pointer;
		min-height: 44px;
	}
</style>

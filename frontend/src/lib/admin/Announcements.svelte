<script lang="ts">
	// Announcements (design §13s). League admins post to everyone or one team;
	// coaches post to their own team. Ticking "Email it" sends it to players
	// (and guardians of under-18s) who haven't turned news emails off.
	import { api, ApiError } from '#lib/http.ts';
	import News from '#lib/News.svelte';
	import type { Post } from '#lib/news.ts';
	import { explain, type Overview } from './shared.svelte.ts';
	import { onMount, untrack } from 'svelte';

	let { overview }: { overview: Overview } = $props();

	const LEAGUE = 'league';
	let posts = $state<Post[]>([]);
	let form = $state({
		to: untrack(() => (overview.is_league_admin ? LEAGUE : (overview.teams[0]?.id ?? ''))),
		title: '',
		body: '',
		email: true
	});
	let busy = $state(false);
	let message = $state('');
	let error = $state<ApiError | null>(null);
	const fieldError = (name: string) => error?.fields.find((f) => f.field === name)?.message;
	let teams = $derived(overview.is_league_admin ? overview.all_teams : overview.teams);

	async function load() {
		try {
			posts = (await api<{ announcements: Post[] }>('GET', '/api/v1/admin/announcements')).announcements;
		} catch (e) {
			error = explain(e);
		}
	}
	onMount(load);

	async function post(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		message = '';
		busy = true;
		try {
			await api('POST', '/api/v1/admin/announcements', {
				team_id: form.to === LEAGUE ? null : form.to,
				title: form.title,
				body: form.body,
				email: form.email
			});
			message = form.email ? 'Posted. The emails are on their way.' : 'Posted.';
			form = { ...form, title: '', body: '' };
			await load();
		} catch (e) {
			error = explain(e);
		}
		busy = false;
	}

	async function takeDown(p: Post) {
		if (!confirm(`Take “${p.title}” down? Emails already sent can’t be called back.`)) return;
		error = null;
		try {
			await api('DELETE', `/api/v1/admin/announcements/${p.id}`);
			message = 'Taken down.';
			await load();
		} catch (e) {
			error = explain(e);
		}
	}
</script>

<h2>Announcements</h2>
<p class="sub">Posts show on the {overview.is_league_admin ? 'home page (league-wide posts) and team pages' : 'team page'}. Tick “Email it too” to send it by email as well.</p>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
{#if error}<p class="notice bad" role="alert">{error.fields[0]?.message ?? error.message}</p>{/if}

<form class="add" onsubmit={post}>
	<h3>New announcement</h3>
	<div class="grid">
		<label class="field">Who is it for?
			<select bind:value={form.to}>
				{#if overview.is_league_admin}<option value={LEAGUE}>Everyone in the league</option>{/if}
				{#each teams as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
			</select>
		</label>
		<label class="field">Title
			<input bind:value={form.title} required maxlength="120" placeholder="Practice moved to Thursday" aria-invalid={!!fieldError('title')} />
		</label>
	</div>
	<label class="field">Message
		<textarea bind:value={form.body} required maxlength="2000" rows="5" aria-invalid={!!fieldError('body')}></textarea>
		<span class="sub">{form.body.length} / 2000</span>
	</label>
	<label class="check"><input type="checkbox" bind:checked={form.email} /> Email it too</label>
	<div class="form-actions"><button class="btn btn-action small" disabled={busy}>{busy ? 'Posting…' : 'Post'}</button></div>
</form>

<h3>On the site ({posts.length})</h3>
{#if !posts.length}
	<p class="sub">Nothing posted yet.</p>
{:else}
	<ul class="posted">
		{#each posts as p (p.id)}
			<li>
				<News posts={[p]} showTeam />
				<button class="btn btn-quiet small" onclick={() => takeDown(p)}>Take down</button>
			</li>
		{/each}
	</ul>
{/if}

<style>
	.posted {
		list-style: none;
		padding: 0;
		display: grid;
		gap: var(--space-3);
	}
	.posted li {
		display: grid;
		gap: var(--space-1);
		justify-items: start;
	}
	.posted li > :global(.news) {
		justify-self: stretch;
	}
	.check {
		display: flex;
		gap: var(--space-1);
		align-items: center;
		min-height: 44px;
	}
</style>

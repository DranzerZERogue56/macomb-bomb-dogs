<script lang="ts">
	import Field from '#lib/Field.svelte';
	import { api, ApiError, botToken, newKey } from '#lib/http.ts';
	import { gyms, leagueEmail, safeUrl, socials } from '#lib/links.ts';

	let m = $state({ full_name: '', email: '', subject: '', message: '' });
	let busy = $state(false);
	let done = $state(false);
	let error = $state<ApiError | null>(null);
	let key = newKey();

	async function send(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			await api('POST', '/api/v1/contact', { ...m, turnstile_token: botToken() }, { idempotencyKey: key });
			done = true;
		} catch (err) {
			error = err as ApiError;
			if (error.status === 422) key = newKey();
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>Contact | LBA</title>
	<meta name="description" content="Send the Liberty Basketball Association a message, follow the league, and find the gyms we play in." />
</svelte:head>

<section class="form-page contact">
	<div class="form-panel glass">
		<h1>Contact the league</h1>
		<p>Questions about sign-ups, games or tickets? Send a message below and we’ll reply by email.</p>
		{#if leagueEmail}<p>Or email <a href="mailto:{leagueEmail}">{leagueEmail}</a>.</p>{/if}

		<h2>Follow us</h2>
		<ul class="socials">
			{#each socials as s (s.name)}
				<li>
					{#if safeUrl(s.url)}
						<a class="btn" href={safeUrl(s.url)} target="_blank" rel="noopener noreferrer">{s.name}</a>
					{:else}
						<span class="soon">{s.name} <small>coming soon</small></span>
					{/if}
				</li>
			{/each}
		</ul>

		<h2>Where we play</h2>
		{#if gyms.length}
			<ul class="gyms">
				{#each gyms as g (g.name)}
					<li>
						<strong>{g.name}</strong>
						<span>{g.address}</span>
						{#if safeUrl(g.mapUrl)}<a href={safeUrl(g.mapUrl)} target="_blank" rel="noopener noreferrer">Open in Maps</a>{/if}
					</li>
				{/each}
			</ul>
		{:else}
			<p>Gym addresses are coming soon. Each game’s place is on the <a href="/schedule">schedule</a>.</p>
		{/if}
	</div>

	{#if done}
		<div class="form-panel glass" role="status">
			<h2>Message sent</h2>
			<p>Thanks, {m.full_name.split(' ')[0]}. We’ll reply to {m.email}.</p>
		</div>
	{:else}
		<form class="form-panel glass" onsubmit={send} novalidate>
			<h2>Send a message</h2>
			<Field label="Your name" name="full_name" bind:value={m.full_name} autocomplete="name" maxlength={80} error={error?.field('full_name')} />
			<Field label="Your email" name="email" type="email" bind:value={m.email} autocomplete="email" error={error?.field('email')} />
			<Field label="Subject" name="subject" bind:value={m.subject} maxlength={120} error={error?.field('subject')} />
			<Field label="Message" name="message" bind:value={m.message} multiline maxlength={2000} error={error?.field('message')} />
			{#if error && !error.fields.length}<p class="notice bad" role="alert">{error.message}</p>{/if}
			<div class="form-actions">
				<button class="btn btn-action" disabled={busy}>{busy ? 'Sending…' : 'Send message'}</button>
			</div>
		</form>
	{/if}
</section>

<style>
	.contact {
		display: grid;
		gap: var(--space-4);
	}
	.contact a:not(.btn) {
		color: var(--gold);
	}
	.socials {
		list-style: none;
		padding: 0;
		margin: 0;
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.soon {
		display: inline-flex;
		align-items: center;
		gap: var(--space-1);
		min-height: 44px;
		padding: 0 var(--space-3);
		border: 1px dashed var(--line);
		border-radius: 999px;
		color: var(--muted);
	}
	.gyms {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		gap: var(--space-2);
	}
	.gyms li {
		display: grid;
		gap: 2px;
	}
</style>

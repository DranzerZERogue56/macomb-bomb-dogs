<script lang="ts">
	import Field from '#lib/Field.svelte';
	import { api, ApiError, botToken } from '#lib/http.ts';

	let email = $state('');
	let busy = $state(false);
	let done = $state('');
	let error = $state<ApiError | null>(null);

	async function send(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			const r = await api<{ message: string }>('POST', '/api/v1/accounts/password-reset', { email, turnstile_token: botToken() });
			done = r.message;
		} catch (err) {
			error = err as ApiError;
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>Reset your password | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page">
	{#if done}
		<div class="form-panel glass" role="status">
			<h1>Check your email</h1>
			<p>{done} The link works for 1 hour.</p>
		</div>
	{:else}
		<form class="form-panel glass" onsubmit={send} novalidate>
			<h1>Reset your password</h1>
			<p>We’ll email you a link to set a new one.</p>
			<Field label="Email" name="email" type="email" bind:value={email} autocomplete="email" error={error?.field('email')} />
			{#if error && !error.fields.length}<p class="notice bad" role="alert">{error.message}</p>{/if}
			<div class="form-actions">
				<button class="btn btn-action" disabled={busy}>{busy ? 'Sending…' : 'Send reset link'}</button>
			</div>
		</form>
	{/if}
</section>

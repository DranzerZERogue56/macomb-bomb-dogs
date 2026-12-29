<script lang="ts">
	import Field from '#lib/Field.svelte';
	import { api, ApiError, takeHashToken } from '#lib/http.ts';
	import { onMount } from 'svelte';

	let phase = $state<'ask' | 'done' | 'failed'>('ask');
	let message = $state('');
	let password = $state('');
	let error = $state('');
	let busy = $state(false);
	let token = '';

	onMount(() => {
		token = takeHashToken();
	});

	async function confirmEmail(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = '';
		try {
			const r = await api<{ message: string }>('POST', '/api/v1/accounts/verify', { token, password });
			message = r.message;
			phase = 'done';
		} catch (err) {
			const a = err as ApiError;
			if (a.code === 'not_found') {
				message = a.message;
				phase = 'failed';
			} else error = a.fields[0]?.message ?? a.message;
		}
		busy = false;
	}
</script>

<svelte:head>
	<title>Confirm your email | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page">
	{#if phase === 'ask'}
		<form class="form-panel glass" onsubmit={confirmEmail} novalidate>
			<h1>Confirm your email</h1>
			<p>Enter the password you chose when you made the account.</p>
			<Field label="Password" name="password" type="password" autocomplete="current-password" maxlength={128} bind:value={password} error={error || undefined} />
			<div class="form-actions">
				<button class="btn btn-action" type="submit" disabled={busy}>Confirm email</button>
				<a class="btn btn-quiet" href="/account/forgot">Forgot password</a>
			</div>
		</form>
	{:else}
		<div class="form-panel glass" role="status" aria-live="polite">
			{#if phase === 'done'}
				<h1>Email confirmed</h1>
				<p>{message}</p>
				<div class="form-actions"><a class="btn btn-action" href="/login">Log in</a></div>
			{:else}
				<h1>That link didn’t work</h1>
				<p>{message} Logging in sends a fresh link if your email isn’t confirmed yet.</p>
				<div class="form-actions"><a class="btn btn-quiet" href="/login">Go to log in</a></div>
			{/if}
		</div>
	{/if}
</section>

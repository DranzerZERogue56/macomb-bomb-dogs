<script lang="ts">
	import Field from '#lib/Field.svelte';
	import { api, ApiError, takeHashToken } from '#lib/http.ts';
	import { onMount } from 'svelte';

	let token = $state('');
	let password = $state('');
	let busy = $state(false);
	let done = $state(false);
	let error = $state<ApiError | null>(null);

	onMount(() => {
		token = takeHashToken();
	});

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			await api('POST', '/api/v1/accounts/password-reset/confirm', { token, password });
			done = true;
			password = '';
		} catch (err) {
			error = err as ApiError;
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>Set a new password | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page">
	{#if done}
		<div class="form-panel glass" role="status">
			<h1>Password changed</h1>
			<p>You’ve been logged out everywhere. Log in with your new password.</p>
			<div class="form-actions"><a class="btn btn-action" href="/login">Log in</a></div>
		</div>
	{:else}
		<form class="form-panel glass" onsubmit={save} novalidate>
			<h1>Set a new password</h1>
			<Field
				label="New password"
				name="password"
				type="password"
				bind:value={password}
				autocomplete="new-password"
				maxlength={128}
				hint="At least 12 characters. A short sentence works well."
				error={error?.field('password')}
			/>
			{#if error && !error.fields.length}<p class="notice bad" role="alert">{error.message}</p>{/if}
			<div class="form-actions">
				<button class="btn btn-action" disabled={busy || !token}>{busy ? 'Saving…' : 'Save new password'}</button>
			</div>
			{#if !token}<p class="notice bad">This page needs the link from your email.</p>{/if}
		</form>
	{/if}
</section>

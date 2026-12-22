<script lang="ts">
	import Field from '#lib/Field.svelte';
	import { api, ApiError, botToken } from '#lib/http.ts';

	let email = $state('');
	let password = $state('');
	let busy = $state(false);
	let done = $state('');
	let error = $state<ApiError | null>(null);

	async function create(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			const r = await api<{ message: string }>('POST', '/api/v1/accounts', { email, password, turnstile_token: botToken() });
			done = r.message;
			password = '';
		} catch (err) {
			error = err as ApiError;
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>Create an account | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page">
	{#if done}
		<div class="form-panel glass" role="status">
			<h1>Check your email</h1>
			<p>{done} The link works for 24 hours.</p>
		</div>
	{:else}
		<form class="form-panel glass" onsubmit={create} novalidate>
			<h1>Create an account</h1>
			<p>An account lets team admins manage their team. Players don’t need one to sign up for a season.</p>
			<Field label="Email" name="email" type="email" bind:value={email} autocomplete="email" error={error?.field('email')} />
			<Field
				label="Password"
				name="password"
				type="password"
				bind:value={password}
				autocomplete="new-password"
				maxlength={128}
				hint="At least 12 characters. A short sentence is easy to remember and hard to guess."
				error={error?.field('password')}
			/>
			{#if error && !error.fields.length}<p class="notice bad" role="alert">{error.message}</p>{/if}
			<div class="form-actions">
				<button class="btn btn-action" disabled={busy}>{busy ? 'Creating…' : 'Create account'}</button>
			</div>
			<p class="form-links"><a href="/login">Already have an account? Log in</a></p>
		</form>
	{/if}
</section>

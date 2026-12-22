<script lang="ts">
	import Field from '#lib/Field.svelte';
	import { api, ApiError } from '#lib/http.ts';
	import { goto } from '$app/navigation';

	let email = $state('');
	let password = $state('');
	let code = $state('');
	let step = $state<'password' | 'code'>('password');
	let useRecovery = $state(false);
	let busy = $state(false);
	let error = $state<ApiError | null>(null);

	async function logIn(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			const r = await api<{ two_step: 'none' | 'required' | 'setup_required' }>('POST', '/api/v1/session', { email, password });
			password = '';
			if (r.two_step === 'required') step = 'code';
			else if (r.two_step === 'setup_required') await goto('/account/two-step');
			else await goto('/account');
		} catch (err) {
			error = err as ApiError;
		} finally {
			busy = false;
		}
	}

	async function sendCode(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			const body = useRecovery ? { recovery_code: code } : { code: code.replace(/\s/g, '') };
			await api('POST', '/api/v1/session/two-step', body);
			await goto('/account');
		} catch (err) {
			error = err as ApiError;
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>Log in | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page">
	{#if step === 'password'}
		<form class="form-panel glass" onsubmit={logIn} novalidate>
			<h1>Log in</h1>
			<Field label="Email" name="email" type="email" bind:value={email} autocomplete="email" />
			<Field label="Password" name="password" type="password" bind:value={password} autocomplete="current-password" maxlength={128} />
			{#if error}<p class="notice bad" role="alert">{error.message}</p>{/if}
			<div class="form-actions">
				<button class="btn btn-action" disabled={busy}>{busy ? 'Logging in…' : 'Log in'}</button>
			</div>
			<p class="form-links">
				<a href="/account/forgot">Forgot your password?</a>
				<a href="/account/create">Create an account</a>
			</p>
		</form>
	{:else}
		<form class="form-panel glass" onsubmit={sendCode} novalidate>
			<h1>Enter your code</h1>
			{#if useRecovery}
				<Field label="Recovery code" name="recovery_code" bind:value={code} autocomplete="off" hint="One of the 10 codes you saved, like k7q2-m9xp-4hza. Each works once." error={error?.field('recovery_code')} />
			{:else}
				<Field label="6-digit code from your authenticator app" name="code" bind:value={code} inputmode="numeric" autocomplete="one-time-code" maxlength={7} error={error?.field('code')} />
			{/if}
			{#if error && !error.fields.length}<p class="notice bad" role="alert">{error.message}</p>{/if}
			<div class="form-actions">
				<button class="btn btn-action" disabled={busy}>{busy ? 'Checking…' : 'Continue'}</button>
				<button type="button" class="btn btn-quiet" onclick={() => ((useRecovery = !useRecovery), (code = ''), (error = null))}>
					{useRecovery ? 'Use the app instead' : 'Use a recovery code'}
				</button>
			</div>
		</form>
	{/if}
</section>

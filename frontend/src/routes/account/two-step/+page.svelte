<script lang="ts">
	// Two-step login with an authenticator app (design §9). Admins must have it.
	import Field from '#lib/Field.svelte';
	import { api, ApiError, loadMe, type Me } from '#lib/http.ts';
	import { goto } from '$app/navigation';
	import { onMount } from 'svelte';

	let me = $state<Me | null>(null);
	let setup = $state<{ qr_svg: string; secret: string } | null>(null);
	let code = $state('');
	let codes = $state<string[]>([]);
	let busy = $state(false);
	let error = $state<ApiError | null>(null);

	onMount(async () => {
		me = await loadMe().catch(() => null);
		if (!me || me.two_step_needed) await goto('/login');
	});

	async function start() {
		busy = true;
		error = null;
		try {
			setup = await api('POST', '/api/v1/me/two-step/setup');
		} catch (err) {
			error = err as ApiError;
		} finally {
			busy = false;
		}
	}

	async function enable(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			const r = await api<{ recovery_codes: string[] }>('POST', '/api/v1/me/two-step/enable', { code: code.replace(/\s/g, '') });
			codes = r.recovery_codes;
			setup = null;
			me = await loadMe();
		} catch (err) {
			error = err as ApiError;
		} finally {
			busy = false;
		}
	}

	async function newCodes() {
		busy = true;
		error = null;
		try {
			const r = await api<{ recovery_codes: string[] }>('POST', '/api/v1/me/two-step/recovery-codes');
			codes = r.recovery_codes;
		} catch (err) {
			error = err as ApiError;
		} finally {
			busy = false;
		}
	}

	function download() {
		const blob = new Blob([`LBA recovery codes for ${me?.email}\nEach code works once.\n\n${codes.join('\n')}\n`], { type: 'text/plain' });
		const a = document.createElement('a');
		a.href = URL.createObjectURL(blob);
		a.download = 'lba-recovery-codes.txt';
		a.click();
		URL.revokeObjectURL(a.href);
	}
</script>

<svelte:head>
	<title>Two-step login | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page">
	<div class="form-panel glass">
		<h1>Two-step login</h1>
		{#if codes.length}
			<p class="notice good" role="status">Two-step login is on. Save these recovery codes somewhere safe. They’re shown only now, and each works once if you lose your phone.</p>
			<ol class="codes tabular">
				{#each codes as c (c)}<li>{c}</li>{/each}
			</ol>
			<div class="form-actions">
				<button class="btn btn-quiet" onclick={download}>Download codes</button>
				<a class="btn btn-action" href={me?.is_admin ? '/admin' : '/account'}>I’ve saved them</a>
			</div>
		{:else if me?.two_step_enabled}
			<p>Two-step login is on for {me.email}. You have {me.recovery_codes_left} recovery codes left.</p>
			{#if error?.code === 'two_step_again'}
				<p class="notice bad" role="alert">For safety, log out and back in with a fresh code, then try again.</p>
			{:else if error}
				<p class="notice bad" role="alert">{error.message}</p>
			{/if}
			<div class="form-actions">
				<button class="btn btn-quiet" onclick={newCodes} disabled={busy}>Make new recovery codes</button>
				<a class="btn btn-quiet" href="/account">Back to your account</a>
			</div>
		{:else if setup}
			<p>1. Open an authenticator app (Google Authenticator, Microsoft Authenticator, 1Password and others work) and scan this code.</p>
			<div class="qr">{@html setup.qr_svg}</div>
			<p>Can’t scan it? Type this key into the app instead:</p>
			<p class="secret tabular">{setup.secret.match(/.{1,4}/g)?.join(' ')}</p>
			<form onsubmit={enable} novalidate>
				<Field label="2. Enter the 6-digit code the app shows" name="code" bind:value={code} inputmode="numeric" autocomplete="one-time-code" maxlength={7} error={error?.field('code')} />
				{#if error && !error.fields.length}<p class="notice bad" role="alert">{error.message}</p>{/if}
				<div class="form-actions" style="margin-top: var(--space-4)">
					<button class="btn btn-action" disabled={busy}>{busy ? 'Checking…' : 'Turn on two-step login'}</button>
				</div>
			</form>
		{:else}
			<p>Each time you log in, you’ll also enter a 6-digit code from an app on your phone. Someone who learns your password still can’t get in.</p>
			{#if me?.is_admin}<p class="notice">Admins must turn this on before using the admin area.</p>{/if}
			{#if error}<p class="notice bad" role="alert">{error.message}</p>{/if}
			<div class="form-actions">
				<button class="btn btn-action" onclick={start} disabled={busy || !me}>Set up two-step login</button>
			</div>
		{/if}
	</div>
</section>

<style>
	.qr {
		background: #fff;
		border-radius: 12px;
		padding: var(--space-3);
		width: min(100%, 240px);
	}
	.qr :global(svg) {
		display: block;
		width: 100%;
		height: auto;
	}
	.secret {
		font-size: var(--step-1);
		color: var(--chalk);
		letter-spacing: 0.06em;
		word-break: break-all;
	}
	.codes {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(10rem, 1fr));
		gap: var(--space-2) var(--space-5);
		padding-left: 1.5rem;
		font-size: var(--step-1);
		color: var(--chalk);
	}
</style>

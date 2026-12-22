<script lang="ts">
	// A parent or guardian consents and signs for a player under 18 (design §6b).
	import Field from '#lib/Field.svelte';
	import { api, ApiError, newKey, takeHashToken } from '#lib/http.ts';
	import { onMount } from 'svelte';

	type View = { player_name: string; date_of_birth: string; program_name: string; guardian_name: string; documents: { id: string; title: string; body_text: string; version: number }[] };

	let token = '';
	let view = $state<View | null>(null);
	let loadError = $state('');
	let consent = $state(false);
	let esign = $state(false);
	let typedName = $state('');
	let busy = $state(false);
	let done = $state(false);
	let error = $state<ApiError | null>(null);
	let key = newKey();

	onMount(async () => {
		token = takeHashToken();
		try {
			view = await api<View>('POST', '/api/v1/guardian/view', { token });
		} catch (err) {
			loadError = (err as ApiError).message;
		}
	});

	async function sign(e: SubmitEvent) {
		e.preventDefault();
		if (!view) return;
		busy = true;
		error = null;
		try {
			await api(
				'POST',
				'/api/v1/guardian/consent',
				{ token, consent, signature: { typed_name: typedName, consent_to_esign: esign, document_ids: view.documents.map((d) => d.id) } },
				{ idempotencyKey: key }
			);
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
	<title>Parent or guardian consent | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page wide">
	{#if done}
		<div class="form-panel glass" role="status">
			<h1>Thank you</h1>
			<p>{view?.player_name}’s sign-up is complete. Keep this email for your records.</p>
		</div>
	{:else if loadError}
		<div class="form-panel glass">
			<h1>That link didn’t work</h1>
			<p>{loadError} Ask the player to contact the league if you need a new link.</p>
		</div>
	{:else if !view}
		<div class="form-panel glass"><div class="skeleton" style="height: 8rem"></div></div>
	{:else}
		<form class="form-panel glass" onsubmit={sign} novalidate>
			<h1>Consent for {view.player_name}</h1>
			<p>{view.player_name} (born {view.date_of_birth}) signed up for {view.program_name} and listed you, {view.guardian_name}, as their parent or guardian. Please read and sign each form.</p>
			{#each view.documents as d (d.id)}
				<details class="doc">
					<summary>{d.title} (version {d.version})</summary>
<!-- The text box scrolls, so it must take keyboard focus for keyboard users to scroll it (WCAG 2.1.1). -->
					<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
					<div class="doc-text" tabindex="0" role="region" aria-label={d.title}>{d.body_text}</div>
				</details>
			{/each}
			<label class="check">
				<input type="checkbox" bind:checked={consent} />
				<span>I am {view.player_name}’s parent or legal guardian, and I consent to them taking part.</span>
			</label>
			{#if error?.field('consent')}<span class="field-error">{error.field('consent')}</span>{/if}
			<label class="check">
				<input type="checkbox" bind:checked={esign} />
				<span>I agree to sign electronically, and that typing my name below counts as my signature.</span>
			</label>
			{#if error?.field('signature.consent_to_esign')}<span class="field-error">{error.field('signature.consent_to_esign')}</span>{/if}
			<Field label="Type your full name to sign" name="signature.typed_name" bind:value={typedName} maxlength={80} error={error?.field('signature.typed_name') ?? error?.field('signature.document_ids')} />
			{#if error && !error.fields.length}<p class="notice bad" role="alert">{error.message}</p>{/if}
			<div class="form-actions">
				<button class="btn btn-action" disabled={busy}>{busy ? 'Signing…' : 'Consent and sign'}</button>
			</div>
		</form>
	{/if}
</section>

<style>
	.doc summary {
		cursor: pointer;
		font-weight: 700;
		min-height: 44px;
		align-content: center;
	}
</style>

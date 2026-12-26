<script lang="ts">
	// Season sign-up (design §6, §6a, §6b). Adults sign the forms here; players
	// aged 13 to 17 list a parent or guardian, who gets an email to consent and sign.
	import Field from '#lib/Field.svelte';
	import { api, ApiError, botToken, dollars, newKey } from '#lib/http.ts';
	import { onMount } from 'svelte';

	type Program = { id: string; name: string; starts_on: string; fee_cents: number; spots_left: number | null; registration_closes_at: string };
	type Doc = { id: string; title: string; body_text: string; version: number };

	let programs = $state<Program[]>([]);
	let programId = $state('');
	let docs = $state<Doc[]>([]);
	let loading = $state(true);
	let loadError = $state('');

	let p = $state({ full_name: '', email: '', phone: '', date_of_birth: '' });
	let em = $state({ full_name: '', phone: '' });
	let g = $state({ full_name: '', email: '', phone: '', relationship: 'parent' });
	let typedName = $state('');
	let esign = $state(false);

	let busy = $state(false);
	let done = $state('');
	let error = $state<ApiError | null>(null);
	let key = newKey(); // the same key for every retry of this sign-up

	onMount(async () => {
		try {
			const r = await api<{ programs: Program[] }>('GET', '/api/v1/programs');
			programs = r.programs;
			// The Events page links here as /signup?program=<id> to pick that event.
			const wanted = new URLSearchParams(location.search).get('program');
			if (wanted && programs.some((x) => x.id === wanted)) programId = wanted;
			else if (programs.length === 1) programId = programs[0].id;
		} catch (e) {
			loadError = (e as ApiError).message;
		} finally {
			loading = false;
		}
	});

	$effect(() => {
		const id = programId;
		docs = [];
		if (!id) return;
		api<{ documents: Doc[] }>('GET', `/api/v1/programs/${id}/documents`)
			.then((r) => (docs = r.documents))
			.catch(() => (docs = []));
	});

	/** Age today from a yyyy-mm-dd date. */
	let age = $derived.by(() => {
		const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(p.date_of_birth);
		if (!m) return null;
		const now = new Date();
		let a = now.getFullYear() - Number(m[1]);
		if (now.getMonth() + 1 < Number(m[2]) || (now.getMonth() + 1 === Number(m[2]) && now.getDate() < Number(m[3]))) a--;
		return a;
	});
	let group = $derived(age === null ? null : age >= 18 ? 'adult' : age >= 13 ? 'minor' : 'too_young');
	let program = $derived(programs.find((x) => x.id === programId));

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			const body = {
				program_id: programId,
				player: p,
				emergency_contact: em,
				guardian: group === 'minor' ? g : null,
				signature: group === 'adult' ? { typed_name: typedName, consent_to_esign: esign, document_ids: docs.map((d) => d.id) } : null,
				turnstile_token: botToken()
			};
			const r = await api<{ message: string }>('POST', '/api/v1/registrations', body, { idempotencyKey: key });
			done = r.message;
			key = newKey();
		} catch (err) {
			error = err as ApiError;
			if (error.status === 422 || error.status === 409) key = newKey();
			queueMicrotask(() => document.querySelector<HTMLElement>('[aria-invalid="true"], .notice.bad')?.focus());
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>Register | LBA</title>
	<meta name="description" content="Sign up for a Liberty Basketball Association season." />
</svelte:head>

<section class="form-page wide">
	{#if done}
		<div class="form-panel glass" role="status">
			<h1>Almost done</h1>
			<p>{done} {group === 'minor' ? 'After that, we’ll email your parent or guardian to consent and sign the forms.' : ''}</p>
			<p>The link works for 24 hours. Check your spam folder if it doesn’t arrive in a few minutes.</p>
		</div>
	{:else}
		<form class="form-panel glass" onsubmit={submit} novalidate>
			<h1>Register</h1>
			{#if loading}
				<div class="skeleton" style="height: 3rem"></div>
			{:else if loadError}
				<p class="notice bad" role="alert">{loadError}</p>
			{:else if !programs.length}
				<p class="notice">No sign-ups are open right now. Check back soon.</p>
			{:else}
				<div class="field">
					<label for="f-program">Season or program</label>
					<select id="f-program" bind:value={programId} required aria-invalid={error?.field('program_id') ? 'true' : undefined}>
						<option value="" disabled>Choose one</option>
						{#each programs as x (x.id)}
							<option value={x.id}>{x.name}{x.fee_cents ? `, ${dollars(x.fee_cents)}` : ', free'}{x.spots_left !== null ? ` (${x.spots_left} spots left)` : ''}</option>
						{/each}
					</select>
				</div>

				<h2>Player</h2>
				<Field label="Full name" name="player.full_name" bind:value={p.full_name} autocomplete="name" maxlength={80} error={error?.field('player.full_name')} />
				<Field label="Email" name="player.email" type="email" bind:value={p.email} autocomplete="email" error={error?.field('player.email')} hint="We’ll send a link here to confirm your sign-up." />
				<Field label="Mobile phone" name="player.phone" type="tel" bind:value={p.phone} autocomplete="tel-national" inputmode="tel" error={error?.field('player.phone')} hint="A US number, like 586-555-0123." />
				<Field label="Date of birth" name="player.date_of_birth" type="date" bind:value={p.date_of_birth} autocomplete="bday" error={error?.field('player.date_of_birth')} />

				<h2>Emergency contact</h2>
				<Field label="Their full name" name="emergency_contact.full_name" bind:value={em.full_name} maxlength={80} error={error?.field('emergency_contact.full_name')} />
				<Field label="Their phone" name="emergency_contact.phone" type="tel" bind:value={em.phone} inputmode="tel" error={error?.field('emergency_contact.phone')} />

				{#if group === 'too_young'}
					<p class="notice bad" role="alert">Players must be at least 13. Younger players can join a youth league instead.</p>
				{:else if group === 'minor'}
					<h2>Parent or guardian</h2>
					<p>Players under 18 need a parent or guardian to consent and sign the forms. We’ll email them a link after you confirm.</p>
					<Field label="Their full name" name="guardian.full_name" bind:value={g.full_name} maxlength={80} error={error?.field('guardian.full_name')} />
					<Field label="Their email" name="guardian.email" type="email" bind:value={g.email} error={error?.field('guardian.email')} />
					<Field label="Their phone" name="guardian.phone" type="tel" bind:value={g.phone} inputmode="tel" error={error?.field('guardian.phone')} />
					<div class="field">
						<label for="f-relationship">They are the player’s</label>
						<select id="f-relationship" bind:value={g.relationship}>
							<option value="parent">Parent</option>
							<option value="legal_guardian">Legal guardian</option>
						</select>
					</div>
				{:else if group === 'adult'}
					<h2>Forms to sign</h2>
					{#each docs as d (d.id)}
						<details class="doc" open={docs.length === 1}>
							<summary>{d.title} <span class="hint">(version {d.version})</span></summary>
<!-- The text box scrolls, so it must take keyboard focus for keyboard users to scroll it (WCAG 2.1.1). -->
							<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
							<div class="doc-text" tabindex="0" role="region" aria-label={d.title}>{d.body_text}</div>
						</details>
					{:else}
						<div class="skeleton" style="height: 3rem"></div>
					{/each}
					<label class="check">
						<input type="checkbox" bind:checked={esign} aria-invalid={error?.field('signature.consent_to_esign') ? 'true' : undefined} />
						<span>I agree to sign these forms electronically, and that typing my name below counts as my signature.</span>
					</label>
					{#if error?.field('signature.consent_to_esign')}<span class="field-error">{error.field('signature.consent_to_esign')}</span>{/if}
					<Field label="Type your full name to sign" name="signature.typed_name" bind:value={typedName} maxlength={80} error={error?.field('signature.typed_name') ?? error?.field('signature.document_ids')} />
				{/if}

				{#if error && (!error.fields.length || error.field('body') || error.field('signature') || error.field('program_id'))}
					<p class="notice bad" role="alert" tabindex="-1">{error.field('signature') ?? error.field('program_id') ?? error.message}</p>
				{:else if error}
					<p class="notice bad" role="alert" tabindex="-1">Please fix the highlighted fields.</p>
				{/if}
				<div class="form-actions">
					<button class="btn btn-action" disabled={busy || group === 'too_young' || !programId}>{busy ? 'Sending…' : 'Register'}</button>
					{#if program}<span class="hint">Sign-ups close {new Date(program.registration_closes_at).toLocaleDateString('en-US', { month: 'long', day: 'numeric' })}.</span>{/if}
				</div>
			{/if}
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
	.hint {
		color: var(--muted);
		font-weight: 400;
		font-size: var(--step--1);
	}
</style>

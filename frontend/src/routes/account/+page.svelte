<script lang="ts">
	import { api, loadMe, type Me } from '#lib/http.ts';
	import { goto } from '$app/navigation';
	import { onMount } from 'svelte';

	let me = $state<Me | null>(null);
	let loading = $state(true);

	onMount(async () => {
		me = await loadMe().catch(() => null);
		loading = false;
		if (!me) await goto('/login');
		else if (me.two_step_needed) await goto('/login');
	});

	async function logOut() {
		await api('POST', '/api/v1/session/end').catch(() => undefined);
		await goto('/');
	}
</script>

<svelte:head>
	<title>Your account | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="form-page">
	<div class="form-panel glass">
		<h1>Your account</h1>
		{#if loading || !me}
			<div class="skeleton" style="height: 6rem"></div>
		{:else}
			<p>Logged in as <strong>{me.email}</strong>.</p>
			{#if me.two_step_enabled}
				<p class="notice good">Two-step login is on. You have {me.recovery_codes_left} recovery codes left.</p>
			{:else if me.is_admin}
				<p class="notice bad">Admins must turn on two-step login before using the admin area.</p>
			{/if}
			<div class="form-actions">
				{#if me.is_admin && me.two_step_enabled}<a class="btn btn-action" href="/admin">Open the admin area</a>{/if}
				<a class="btn btn-quiet" href="/account/two-step">{me.two_step_enabled ? 'Two-step login' : 'Turn on two-step login'}</a>
				<button class="btn btn-quiet" onclick={logOut}>Log out</button>
			</div>
		{/if}
	</div>
</section>

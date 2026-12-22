<script lang="ts">
	// One labelled form field with its hint and error, wired for screen readers.
	import type { HTMLInputAttributes } from 'svelte/elements';

	type Props = {
		label: string;
		name: string;
		value: string;
		type?: HTMLInputAttributes['type'];
		error?: string;
		hint?: string;
		autocomplete?: HTMLInputAttributes['autocomplete'];
		inputmode?: HTMLInputAttributes['inputmode'];
		maxlength?: number;
		required?: boolean;
		multiline?: boolean;
	};
	let {
		label,
		name,
		value = $bindable(),
		type = 'text',
		error,
		hint,
		autocomplete,
		inputmode,
		maxlength,
		required = true,
		multiline = false
	}: Props = $props();
	let id = $derived(`f-${name.replaceAll('.', '-')}`);
	let describedBy = $derived([hint && `${id}-hint`, error && `${id}-err`].filter(Boolean).join(' ') || undefined);
</script>

<div class="field">
	<label for={id}>{label}</label>
	{#if hint}<span class="hint" id="{id}-hint">{hint}</span>{/if}
	{#if multiline}
		<textarea {id} {name} bind:value {maxlength} {required} aria-invalid={error ? 'true' : undefined} aria-describedby={describedBy}></textarea>
	{:else}
		<input
			{id}
			{name}
			{type}
			bind:value
			{autocomplete}
			{inputmode}
			{maxlength}
			{required}
			aria-invalid={error ? 'true' : undefined}
			aria-describedby={describedBy}
		/>
	{/if}
	{#if error}<span class="field-error" id="{id}-err">{error}</span>{/if}
</div>

<script lang="ts">
	// Shop items (league admins). Checkout with Stripe arrives in Phase 4.
	import { api, dollars, type ApiError } from '#lib/http.ts';
	import { explain, fromCents, toCents } from './shared.svelte.ts';
	import { onMount } from 'svelte';

	type Product = { id: string; slug: string; name: string; description: string; price_cents: number; active: boolean; stock: number | null };
	type Form = { slug: string; name: string; description: string; price: string; active: boolean; stock: string };
	let products = $state<Product[]>([]);
	let editing = $state<string | null>(null);
	let form = $state<Form>({ slug: '', name: '', description: '', price: '', active: false, stock: '' });
	let message = $state('');
	let error = $state<ApiError | null>(null);

	async function load() {
		try {
			products = (await api<{ products: Product[] }>('GET', '/api/v1/admin/products')).products;
		} catch (e) {
			error = explain(e);
		}
	}
	onMount(load);

	function edit(p: Product | null) {
		editing = p?.id ?? 'new';
		error = null;
		message = '';
		form = p
			? { slug: p.slug, name: p.name, description: p.description, price: fromCents(p.price_cents), active: p.active, stock: p.stock?.toString() ?? '' }
			: { slug: '', name: '', description: '', price: '', active: false, stock: '' };
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		const body = {
			slug: editing === 'new' ? form.slug : null,
			name: form.name,
			description: form.description,
			price_cents: toCents(form.price || '0'),
			active: form.active,
			stock: form.stock.trim() ? Number(form.stock) : null
		};
		try {
			if (editing === 'new') await api('POST', '/api/v1/admin/products', body);
			else await api('PUT', `/api/v1/admin/products/${editing}`, body);
			message = `${form.name} saved.`;
			editing = null;
			await load();
		} catch (err) {
			error = explain(err);
		}
	}
</script>

<h2>Shop</h2>
<p class="sub">Products show in the shop once it opens in Phase 4.</p>
{#if message}<p class="notice good" role="status">{message}</p>{/if}
<ul class="rows">
	{#each products as p (p.id)}
		<li class="row">
			<div>
				<strong>{p.name}</strong>
				<span class="sub">{dollars(p.price_cents)}, {p.active ? 'for sale' : 'hidden'}{p.stock !== null ? `, ${p.stock} in stock` : ''}</span>
			</div>
			<button class="btn btn-quiet small" onclick={() => edit(p)}>Edit</button>
		</li>
	{:else}
		<li>No products yet.</li>
	{/each}
</ul>
{#if editing}
	<form class="add" onsubmit={save}>
		<h3>{editing === 'new' ? 'New product' : `Edit ${form.name}`}</h3>
		{#if error}<p class="notice bad" role="alert">{error.fields.map((f) => f.message).join(' ') || error.message}</p>{/if}
		<div class="grid">
			<label class="field">Name <input bind:value={form.name} maxlength="80" required /></label>
			{#if editing === 'new'}<label class="field">Web address name <input bind:value={form.slug} placeholder="home-jersey" maxlength="60" required /></label>{/if}
			<label class="field">Price ($) <input inputmode="decimal" bind:value={form.price} required /></label>
			<label class="field">Stock (empty = no limit) <input inputmode="numeric" bind:value={form.stock} /></label>
		</div>
		<label class="field">Description <textarea bind:value={form.description} maxlength="1000"></textarea></label>
		<label class="check"><input type="checkbox" bind:checked={form.active} /> For sale</label>
		<div class="form-actions">
			<button class="btn btn-action small">Save</button>
			<button type="button" class="btn btn-quiet small" onclick={() => (editing = null)}>Cancel</button>
		</div>
	</form>
{:else}
	<div class="form-actions"><button class="btn btn-action small" onclick={() => edit(null)}>New product</button></div>
{/if}

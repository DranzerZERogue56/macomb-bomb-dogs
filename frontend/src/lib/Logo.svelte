<!--
	League logo. Shows the image from brand.ts when set, otherwise the
	"LBA" lettering. Any logo shape fits: it scales to the box height
	and never stretches.
	size: 'hero' (home page scoreboard) or 'mark' (top bar).
	decorative: true when the full league name is already written next to it,
	so screen readers don't read the name twice.
-->
<script lang="ts">
	import { brand } from '#lib/brand.ts';

	// Blurred placeholder for the logo (~450 bytes, inlined) shown until the real file loads.
	const blurPreview = 'data:image/webp;base64,UklGRr4BAABXRUJQVlA4WAoAAAAQAAAAFQAAFwAAQUxQSLUAAAABgFpt2/LmCanYnChUDIoTx9TW9XSFqnYEZmZmWcs4QroBK2bGn7/3HyEiJgCMLR1QUdfy999hIPnXOY7jdoMsWlNq9omTfZlLmbQy9ZVLjvnyqEEywpEnJb20UUkrbQgIRZdpa9HQC6fq67tKf+p8lzqOaRe9NUA/bQ4AGmlNEu8n5S8mwSplXStjOWW7ckI++cDyVoRy/lHpow6smRu5l1qwR48ll3lQHYccVwmCblzeMEMZAFZQOCDiAAAAUAUAnQEqFgAYAD7tbK5SKaWkIqgIATAdiWwAeBo8gW/ga9MNp3ldV2M+GslvhvA2LJ0IAP6DiHYNS1x1nzmRoQflTvfb0qSh7Hx/hv95EinoTykVvvU7hh/qmldqmh3qsFYz7lAuuDT1wL2+QLo4P2DfHntX8NywiXfisr1C6bjjyxT9FEBtFfFSmN/REp5bpDgI4Dh7RX8l0uYsIRZ5ba641jbkMeS0qSVw1bSB34Dp4OuE3MBhffxNAhV8nV4F6AkZ1z5m3n5s+GXdQRQinj8y6+Fd69JHMlThANz7ijAAAA==';
	let loaded = $state(false);
	function watchLoad(img: HTMLImageElement) {
		if (img.complete && img.naturalWidth) loaded = true; // already cached / loaded before the page woke up
		// Added here, not as onload= on the tag: that puts a script in the built page.
		const done = () => (loaded = true);
		img.addEventListener('load', done);
		return () => img.removeEventListener('load', done);
	}

	let { size = 'mark', decorative = false }: { size?: 'hero' | 'mark'; decorative?: boolean } =
		$props();
</script>

{#if brand.logo}
	<img
		{@attach watchLoad}
		style:--blur-preview={size === 'hero' ? `url(${blurPreview})` : undefined}
		class={['logo', size, { loaded }]}
		src={size === 'mark' ? (brand.logoSmall ?? brand.logo) : brand.logo}
		alt={decorative ? '' : brand.name}
		fetchpriority={size === 'hero' ? 'high' : 'auto'}
	/>
{:else}
	<span class="lettering {size}" aria-hidden={decorative}>{brand.short}</span>
{/if}

<style>
	.logo {
		display: block;
		width: auto;
		max-width: 100%;
		object-fit: contain;
		margin-inline: auto;
	}
	.logo.hero:not(.loaded) {
		background: var(--blur-preview) center / contain no-repeat;
	}
	.logo.hero {
		aspect-ratio: 640 / 708; /* space reserved before it loads: no jump */
		height: clamp(13rem, 62vw, 19rem);
		filter: drop-shadow(0 0 26px rgb(220 160 78 / 0.35)) drop-shadow(0 10px 24px rgb(0 0 0 / 0.6));
	}
	.logo.mark {
		height: 2.75rem;
	}
	.lettering {
		display: block;
		color: var(--gold);
		font-weight: 900;
		font-stretch: 125%;
		letter-spacing: 0.04em;
	}
	.lettering.hero {
		font-size: clamp(4.5rem, 22vw, 9rem);
		line-height: 0.9;
		letter-spacing: 0.02em;
		text-shadow: 0 0 28px rgb(220 160 78 / 0.45);
	}
	.lettering.mark {
		font-size: 1.375rem;
	}
</style>

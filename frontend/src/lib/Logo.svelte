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

	let { size = 'mark', decorative = false }: { size?: 'hero' | 'mark'; decorative?: boolean } =
		$props();
</script>

{#if brand.logo}
	<img
		class="logo {size}"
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
	.logo.hero {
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

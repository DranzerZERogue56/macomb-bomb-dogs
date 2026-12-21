<!--
	Shadowy court background. Drawn in code for now; swap in the made
	court photo later via the `image` prop. Purely decorative.
-->
<script lang="ts">
	let { image }: { image?: string } = $props();
</script>

<div class="court" aria-hidden="true" style:--court-image={image ? `url(${image})` : 'none'}>
	{#if !image}
		<svg class="lines" viewBox="0 0 1600 900" preserveAspectRatio="xMidYMid slice">
			<g fill="none" stroke="currentColor" stroke-width="3">
				<line x1="800" y1="0" x2="800" y2="900" />
				<circle cx="800" cy="450" r="110" />
				<circle cx="800" cy="450" r="34" />
				<rect x="-20" y="300" width="300" height="300" />
				<path d="M280 360a90 90 0 0 1 0 180" />
				<path d="M-20 90 A 520 520 0 0 1 -20 810" transform="translate(40 0)" />
				<rect x="1320" y="300" width="300" height="300" />
				<path d="M1320 360a90 90 0 0 0 0 180" />
				<path d="M1620 90 A 520 520 0 0 0 1620 810" transform="translate(-40 0)" />
			</g>
		</svg>
	{/if}
	<div class="spotlight"></div>
	<div class="shade"></div>
</div>

<style>
	.court {
		position: fixed;
		inset: 0;
		z-index: -1;
		background:
			var(--court-image) center 60% / cover no-repeat,
			repeating-linear-gradient(
				90deg,
				#2a1d12 0 46px,
				#24180f 46px 47px,
				#2e2014 47px 93px,
				#24180f 93px 94px
			);
	}
	.lines {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		color: rgb(242 236 225 / 0.16);
		transform: perspective(900px) rotateX(48deg) scale(1.5) translateY(14%);
		transform-origin: 50% 60%;
	}
	/* Light from above, falling on centre court */
	.spotlight {
		position: absolute;
		inset: 0;
		background: radial-gradient(
			ellipse 55% 48% at 50% 62%,
			rgb(255 214 140 / 0.2),
			transparent 70%
		);
		animation: lights-on 1600ms ease-out both;
	}
	/* Deep shadow everywhere else, keeps text readable */
	.shade {
		position: absolute;
		inset: 0;
		background:
			radial-gradient(ellipse 80% 70% at 50% 62%, transparent 0%, rgb(8 6 4 / 0.78) 75%),
			linear-gradient(to bottom, rgb(8 6 4 / 0.82), rgb(8 6 4 / 0.35) 45%, rgb(8 6 4 / 0.9));
	}
	@keyframes lights-on {
		from {
			opacity: 0;
		}
		35% {
			opacity: 0.4;
		}
		45% {
			opacity: 0.15;
		}
		to {
			opacity: 1;
		}
	}
</style>

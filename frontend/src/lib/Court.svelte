<!--
	Shadowy court background (made image). Purely decorative.
	Two layers:
	1. Floor (behind): a top-down view of the court that stays still while the page
	   scrolls. It's "sticky" inside a full-page wrapper rather than background-attachment:
	   fixed, so it doesn't stutter or leave gaps on iPhones.
	2. Arena (front): the court seen from courtside. It sits at the top of the page,
	   scrolls away with it, and fades out at the bottom, revealing the floor.
	Phones get a smaller copy. The image fades up once, like the gym lights
	coming on; this is skipped when "reduce motion" is on.
-->
<div class="floor-wrap" aria-hidden="true">
	<div class="floor"></div>
</div>
<div class="court" aria-hidden="true">
	<div class="blur-preview"></div>
	<div class="photo"></div>
	<div class="shade"></div>
</div>

<style>
	.floor-wrap {
		position: absolute;
		inset: 0;
		z-index: -2;
		pointer-events: none;
	}
	.floor {
		position: sticky;
		top: 0;
		height: 100lvh;
		background:
			radial-gradient(ellipse 90% 70% at 50% 50%, rgb(10 10 10 / 0.1), rgb(10 10 10 / 0.55)),
			url('/floor-tall.webp') center / cover no-repeat,
			var(--floor);
	}
	/* Wide screens: turn the court sideways so it runs across the screen */
	@media (min-aspect-ratio: 1/1) {
		.floor {
			background:
				radial-gradient(ellipse 90% 70% at 50% 50%, rgb(10 10 10 / 0.1), rgb(10 10 10 / 0.55)),
				url('/floor-wide.webp') center / cover no-repeat,
				var(--floor);
		}
	}
	.court {
		position: absolute;
		top: 0;
		left: 0;
		width: 100%;
		/* a bit taller than the first screen, so the fade happens as you scroll */
		height: calc(100lvh + 12rem);
		z-index: -1;
		overflow: hidden;
		pointer-events: none;
		/* soft fade into whatever is below (black now, floor image later) */
		-webkit-mask-image: linear-gradient(to bottom, #000 0%, #000 55%, transparent 100%);
		mask-image: linear-gradient(to bottom, #000 0%, #000 55%, transparent 100%);
	}
	/* Blurred placeholder: a tiny copy of the court (~100 bytes; phone and wide versions) inlined in the page,
	   stretched and blurred, so the court's colours show instantly while the real photo loads. */
	.blur-preview {
		position: absolute;
		inset: -40px;
		background: url('data:image/webp;base64,UklGRlIAAABXRUJQVlA4IEYAAACQAwCdASoOABgAPu1orU2ppqSiMAgBMB2JQAALfVX4/JhZwRMQAP70G3qtubM/2iMdfALaorIEWU78yoPqUwy2sFONAAAA') center / cover;
		filter: blur(24px);
	}
	.photo {
		position: absolute;
		inset: 0;
		/* Zoomed so the ceiling lights sit above the logo panel and the floor shows below it */
		background: url('/court-phone.webp') center 68% / auto 150% no-repeat, var(--floor);
		animation: lights-on 1400ms ease-out both;
	}
	@media (min-width: 48rem) {
		.blur-preview {
			background: url('data:image/webp;base64,UklGRpAAAABXRUJQVlA4IIQAAAAwBACdASoYAA4APu1iqU2ppaOiMAgBMB2JYwDImB6XMKJsy2axoNyPuAAA/vGaqzbIz05OIguutIZXloOK9Cp1HlhWexMSbZQiNxLQxcZMpsJv8j5qxvxKUMw/fBItM+LNeiXuxBhseChDa0BfF6uoHBICbXFUeGUeVD54wN8tA7k6AAA=') center 40% / cover no-repeat;
		}
		.photo {
			background: url('/court-wide.webp') center 40% / cover no-repeat;
		}
	}
	/* Darkens the edges and keeps the middle readable behind the panels */
	.shade {
		position: absolute;
		inset: 0;
		background:
			radial-gradient(ellipse 75% 65% at 50% 45%, rgb(8 6 4 / 0.08), rgb(8 6 4 / 0.6) 85%),
			linear-gradient(to bottom, rgb(8 6 4 / 0.25), rgb(8 6 4 / 0.05) 40%, rgb(8 6 4 / 0.45));
	}
	@keyframes lights-on {
		from {
			opacity: 0;
		}
		30% {
			opacity: 0.5;
		}
		40% {
			opacity: 0.2;
		}
		to {
			opacity: 1;
		}
	}
</style>

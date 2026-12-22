<!--
	Shadowy court background (made image). Purely decorative.
	Phones get a smaller copy. The image fades up once, like the gym lights
	coming on; this is skipped when "reduce motion" is on.
-->
<div class="court" aria-hidden="true">
	<div class="blur-preview"></div>
	<div class="photo"></div>
	<div class="shade"></div>
</div>

<style>
	.court {
		position: fixed;
		inset: 0;
		z-index: -1;
		background: var(--floor);
	}
	/* Blurred placeholder: a 24px copy of the court (~150 bytes) inlined in the page,
	   stretched and blurred, so the court's colours show instantly while the real photo loads. */
	.blur-preview {
		position: absolute;
		inset: -40px;
		background: url('data:image/webp;base64,UklGRpAAAABXRUJQVlA4IIQAAAAwBACdASoYAA4APu1iqU2ppaOiMAgBMB2JYwDImB6XMKJsy2axoNyPuAAA/vGaqzbIz05OIguutIZXloOK9Cp1HlhWexMSbZQiNxLQxcZMpsJv8j5qxvxKUMw/fBItM+LNeiXuxBhseChDa0BfF6uoHBICbXFUeGUeVD54wN8tA7k6AAA=') center 40% / cover no-repeat;
		filter: blur(24px);
	}
	.photo {
		position: absolute;
		inset: 0;
		background: url('/court-phone.webp') center 40% / cover no-repeat;
		animation: lights-on 1400ms ease-out both;
	}
	@media (min-width: 48rem) {
		.photo {
			background-image: url('/court-wide.webp');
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

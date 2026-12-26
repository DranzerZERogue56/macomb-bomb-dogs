<script lang="ts">
	// A YouTube video that shows only its thumbnail until tapped, then plays
	// from youtube-nocookie.com (design §13m). The ID was checked by the server
	// (11 letters, numbers, _ or -), and we check it again before building URLs.
	let { id, title }: { id: string; title: string } = $props();
	let playing = $state(false);
	const safe = $derived(/^[A-Za-z0-9_-]{11}$/.test(id) ? id : '');
</script>

{#if safe}
	<div class="yt">
		{#if playing}
			<iframe
				src="https://www.youtube-nocookie.com/embed/{safe}?autoplay=1&rel=0"
				{title}
				allow="autoplay; encrypted-media; picture-in-picture; fullscreen"
				allowfullscreen
				referrerpolicy="strict-origin-when-cross-origin"
			></iframe>
		{:else}
			<button type="button" onclick={() => (playing = true)} aria-label="Play video: {title}">
				<img src="https://i.ytimg.com/vi/{safe}/hqdefault.jpg" alt="" loading="lazy" width="480" height="360" />
				<span class="play" aria-hidden="true">
					<svg viewBox="0 0 24 24" width="28" height="28"><path d="M8 5v14l11-7z" fill="currentColor" /></svg>
				</span>
			</button>
		{/if}
	</div>
{/if}

<style>
	.yt {
		position: relative;
		aspect-ratio: 16 / 9;
		border-radius: 12px;
		overflow: hidden;
		background: #000;
	}
	iframe,
	button {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		border: 0;
	}
	button {
		padding: 0;
		cursor: pointer;
		background: #000;
	}
	img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		opacity: 0.85;
		transition: opacity 160ms ease;
	}
	button:hover img,
	button:focus-visible img {
		opacity: 1;
	}
	.play {
		position: absolute;
		inset: 50% auto auto 50%;
		translate: -50% -50%;
		display: grid;
		place-items: center;
		width: 64px;
		height: 44px;
		border-radius: 12px;
		background: var(--red, #c20a0b);
		color: #fff;
		box-shadow: 0 4px 16px rgb(0 0 0 / 0.5);
	}
	button:focus-visible {
		outline: 3px solid var(--gold);
		outline-offset: -3px;
	}
</style>
